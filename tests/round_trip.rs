//! Verify → reissue → sign, through the public API only.

use std::collections::HashMap;

use open_badges_reissuer::{
	ReissuanceIssuer, ReissueOptions, StatusListFetcher, StatusWarning, SubmittedOpenBadge,
	VerifyError, context, sign,
	ssi::{
		JWK,
		claims::{
			SignatureEnvironment, VerificationParameters,
			data_integrity::{AnyInputOptions, AnySignatureOptions, AnySuite, CryptographicSuite},
			vc::AnyJsonCredential,
		},
		dids::{DID, DIDBuf, DIDKey, DIDResolver, DIDURLBuf},
		status::bitstring_status_list::{SizedBitString, StatusSize},
		verification_methods::{AnyMethod, ReferenceOrOwned, SingleSecretSigner},
	},
};
use serde_json::{Value, json};

const STATUS_URL: &str = "https://status.example/1";
const REVOKED_INDEX: usize = 4;
const ACTIVE_INDEX: usize = 5;

struct Key {
	jwk: JWK,
	did: DIDBuf,
	method: DIDURLBuf,
}

impl Key {
	fn p256() -> Self {
		Self::new(JWK::generate_p256())
	}

	fn ed25519() -> Self {
		Self::new(JWK::generate_ed25519().unwrap())
	}

	fn new(jwk: JWK) -> Self {
		Self {
			did: DIDKey::generate(&jwk).unwrap(),
			method: DIDKey::generate_url(&jwk).unwrap(),
			jwk,
		}
	}

	/// Signs a credential with one proof, as the original platform does.
	async fn sign_as_original(&self, suite: AnySuite, credential: Value) -> String {
		let credential: AnyJsonCredential = serde_json::from_value(credential).unwrap();
		let signed = suite
			.sign_with(
				SignatureEnvironment {
					json_ld_loader: context::loader(),
					eip712_loader: (),
				},
				credential,
				DIDKey.into_vm_resolver::<AnyMethod>(),
				SingleSecretSigner::new(self.jwk.clone()).into_local(),
				AnyInputOptions {
					verification_method: Some(ReferenceOrOwned::Reference(
						self.method.clone().into_iri(),
					)),
					..Default::default()
				},
				AnySignatureOptions::default(),
			)
			.await
			.unwrap();
		serde_json::to_string(&signed).unwrap()
	}

	/// A VCDM 2.0 badge, the shape OB 3.0 recommends.
	async fn badge(&self, issuer: &DID, status_index: Option<usize>) -> String {
		let mut badge = json!({
			"@context": ["https://www.w3.org/ns/credentials/v2", context::CONTEXT_URL],
			"id": "urn:uuid:cccccccc-0000-0000-0000-000000000000",
			"type": ["VerifiableCredential", "OpenBadgeCredential"],
			"name": "Data Structures 101",
			"issuer": {
				"id": issuer.as_str(),
				"type": ["Profile"],
				"name": "Original University"
			},
			"validFrom": "2025-06-01T00:00:00Z",
			"credentialSubject": {
				"id": "did:example:holder",
				"type": ["AchievementSubject"],
				"achievement": {
					"id": "urn:uuid:aaaaaaaa-0000-0000-0000-000000000000",
					"type": ["Achievement"],
					"name": "Data Structures 101",
					"description": "Completed the course.",
					"criteria": { "narrative": "Passed all assignments." }
				}
			}
		});
		if let Some(index) = status_index {
			badge["credentialStatus"] = status_entry(index);
		}
		self.sign_as_original(AnySuite::EcdsaRdfc2019, badge).await
	}

	/// A revocation list of the minimum length, with [`REVOKED_INDEX`] set.
	async fn status_list(&self) -> String {
		let mut bits = SizedBitString::new_zeroed(StatusSize::default(), 131_072);
		bits.set(REVOKED_INDEX, 1).unwrap();

		let list = json!({
			"@context": ["https://www.w3.org/ns/credentials/v2"],
			"id": STATUS_URL,
			"type": ["VerifiableCredential", "BitstringStatusListCredential"],
			"issuer": self.did.as_str(),
			"validFrom": "2025-01-01T00:00:00Z",
			"credentialSubject": {
				"id": format!("{STATUS_URL}#list"),
				"type": "BitstringStatusList",
				"statusPurpose": "revocation",
				"encodedList": bits.encode()
			}
		});
		self.sign_as_original(AnySuite::EcdsaRdfc2019, list).await
	}
}

fn status_entry(index: usize) -> Value {
	json!({
		"id": format!("{STATUS_URL}#{index}"),
		"type": "BitstringStatusListEntry",
		"statusPurpose": "revocation",
		"statusListIndex": index.to_string(),
		"statusListCredential": STATUS_URL
	})
}

/// Status lists by URL. A missing URL is unreachable.
struct Lists(HashMap<&'static str, String>);

impl StatusListFetcher for Lists {
	type Error = &'static str;

	async fn fetch(&self, url: &str) -> Result<Vec<u8>, Self::Error> {
		self.0
			.get(url)
			.map(|list| list.clone().into_bytes())
			.ok_or("connection refused")
	}
}

impl Lists {
	fn none() -> Self {
		Self(HashMap::new())
	}

	async fn signed_by(key: &Key) -> Self {
		Self(HashMap::from([(STATUS_URL, key.status_list().await)]))
	}
}

fn only(did: &DID) -> impl Fn(&DID) -> bool + '_ {
	move |candidate| candidate == did
}

async fn verify(
	badge: &str,
	trusted: impl Fn(&DID) -> bool,
	lists: &Lists,
) -> Result<open_badges_reissuer::TrustedOpenBadge, VerifyError> {
	SubmittedOpenBadge::parse(badge)
		.unwrap()
		.verify(DIDKey, trusted, lists)
		.await
}

#[tokio::test]
async fn verifies_reissues_and_signs_a_trusted_badge() {
	let original = Key::p256();
	let tenant = Key::p256();
	let badge = original.badge(&original.did, Some(ACTIVE_INDEX)).await;

	let trusted = verify(
		&badge,
		only(&original.did),
		&Lists::signed_by(&original).await,
	)
	.await
	.unwrap();
	assert_eq!(trusted.issuer(), &*original.did);
	assert_eq!(trusted.status_warnings(), []);

	let (badge, source) = trusted.into_parts();
	let credential = badge
		.reissue(
			ReissuanceIssuer {
				id: &tenant.did,
				name: "Tenant University",
			},
			None,
			ReissueOptions {
				source: Some(source),
			},
		)
		.unwrap();

	let resolver = DIDKey.into_vm_resolver::<AnyMethod>();
	let signer = SingleSecretSigner::new(tenant.jwk.clone()).into_local();
	let signed = sign(credential, &tenant.method, &resolver, &signer)
		.await
		.unwrap();

	let value = serde_json::to_value(&signed).unwrap();
	assert_eq!(value["issuer"]["id"], tenant.did.as_str());
	assert_eq!(
		value["credentialSubject"]["source"],
		json!({
			"id": original.did.as_str(),
			"type": ["Profile"],
			"name": "Original University"
		})
	);
	let suites: Vec<&str> = value["proof"]
		.as_array()
		.unwrap()
		.iter()
		.map(|proof| proof["cryptosuite"].as_str().unwrap())
		.collect();
	assert_eq!(suites, ["ecdsa-rdfc-2019", "ecdsa-sd-2023"]);

	// The full-document proof verifies, `source` included.
	let mut rdfc_only = signed;
	rdfc_only.proofs.truncate(1);
	let params =
		VerificationParameters::from_resolver(resolver).with_json_ld_loader(context::loader());
	rdfc_only.verify(&params).await.unwrap().unwrap();
}

/// The shape the DCC stack exports: VCDM 1.1, Open Badges context 3.0.1,
/// `Ed25519Signature2020`.
#[tokio::test]
async fn verifies_a_vcdm_v1_badge() {
	let original = Key::ed25519();
	let badge = json!({
		"@context": [
			"https://www.w3.org/2018/credentials/v1",
			"https://purl.imsglobal.org/spec/ob/v3p0/context-3.0.1.json",
			"https://w3id.org/security/suites/ed25519-2020/v1"
		],
		"id": "urn:uuid:cccccccc-0000-0000-0000-000000000000",
		"type": ["VerifiableCredential", "OpenBadgeCredential"],
		"name": "Data Structures 101",
		"issuer": { "id": original.did.as_str(), "type": "Profile", "name": "DCC Demo University" },
		"issuanceDate": "2025-06-01T00:00:00Z",
		"credentialSubject": {
			"id": "did:example:holder",
			"type": ["AchievementSubject"],
			"achievement": {
				"id": "urn:uuid:aaaaaaaa-0000-0000-0000-000000000000",
				"type": ["Achievement"],
				"name": "Data Structures 101",
				"criteria": { "narrative": "Passed all assignments." }
			}
		}
	});
	let badge = original
		.sign_as_original(AnySuite::Ed25519Signature2020, badge)
		.await;

	let trusted = verify(&badge, only(&original.did), &Lists::none())
		.await
		.unwrap();
	assert_eq!(trusted.status_warnings(), [StatusWarning::NoStatus]);
}

#[tokio::test]
async fn rejects_an_untrusted_issuer() {
	let original = Key::p256();
	let badge = original.badge(&original.did, None).await;

	let result = verify(&badge, |_| false, &Lists::none()).await;
	assert!(matches!(result, Err(VerifyError::Untrusted(did)) if did == original.did));
}

/// A valid signature by the wrong key: the attacker names a trusted issuer.
#[tokio::test]
async fn rejects_a_badge_signed_by_a_key_of_another_did() {
	let original = Key::p256();
	let attacker = Key::p256();
	let badge = attacker.badge(&original.did, None).await;

	let result = verify(&badge, only(&original.did), &Lists::none()).await;
	assert!(matches!(result, Err(VerifyError::IssuerMismatch { .. })));
}

#[tokio::test]
async fn rejects_a_tampered_badge() {
	let original = Key::p256();
	let mut badge: Value =
		serde_json::from_str(&original.badge(&original.did, None).await).unwrap();
	badge["credentialSubject"]["achievement"]["name"] = json!("Quantum Computing 901");

	let result = verify(&badge.to_string(), only(&original.did), &Lists::none()).await;
	assert!(matches!(
		result,
		Err(VerifyError::Invalid(_) | VerifyError::Proof(_))
	));
}

#[tokio::test]
async fn rejects_a_revoked_badge() {
	let original = Key::p256();
	let badge = original.badge(&original.did, Some(REVOKED_INDEX)).await;

	let result = verify(
		&badge,
		only(&original.did),
		&Lists::signed_by(&original).await,
	)
	.await;
	assert!(matches!(
		result,
		Err(VerifyError::Revoked {
			purpose: "revocation"
		})
	));
}

/// A compromised status host serves a list in which nothing is revoked,
/// signed by a key the issuer does not control.
#[tokio::test]
async fn rejects_a_status_list_of_an_untrusted_issuer() {
	let original = Key::p256();
	let attacker = Key::p256();
	let badge = original.badge(&original.did, Some(REVOKED_INDEX)).await;

	let result = verify(
		&badge,
		only(&original.did),
		&Lists::signed_by(&attacker).await,
	)
	.await;
	assert!(matches!(
		result,
		Err(VerifyError::StatusList { error, .. }) if matches!(*error, VerifyError::Untrusted(_))
	));
}

#[tokio::test]
async fn warns_when_the_status_list_is_unreachable() {
	let original = Key::p256();
	let badge = original.badge(&original.did, Some(ACTIVE_INDEX)).await;

	let trusted = verify(&badge, only(&original.did), &Lists::none())
		.await
		.unwrap();
	assert_eq!(
		trusted.status_warnings(),
		[StatusWarning::Unreachable {
			url: STATUS_URL.to_owned(),
			reason: "connection refused".to_owned()
		}]
	);
}
