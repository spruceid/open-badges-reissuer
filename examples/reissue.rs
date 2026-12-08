//! End to end: verify a badge, reissue it, sign it.
//!
//! ```sh
//! cargo run --example reissue
//! ```
//!
//! Everything is local: `did:key` DIDs and an in-memory status list. In a real
//! deployment, the badge comes from a holder, `trusted` reads your trust list,
//! and the fetcher makes HTTP requests under your network policy.

use std::collections::HashMap;

use open_badges_reissuer::{
	ReissuanceIssuer, ReissueOptions, StatusListFetcher, SubmittedOpenBadge, context, sign,
	ssi::{
		JWK,
		claims::{
			SignatureEnvironment,
			data_integrity::{AnyInputOptions, AnySignatureOptions, AnySuite, CryptographicSuite},
			vc::AnyJsonCredential,
		},
		dids::{DIDKey, DIDResolver},
		status::bitstring_status_list::{SizedBitString, StatusSize},
		verification_methods::{AnyMethod, ReferenceOrOwned, SingleSecretSigner},
	},
};
use serde_json::{Value, json};

const STATUS_URL: &str = "https://status.example/1";

/// Serves status lists from memory. Implement this trait with your HTTP
/// client: see the README.
struct InMemory(HashMap<&'static str, String>);

impl StatusListFetcher for InMemory {
	type Error = &'static str;

	async fn fetch(&self, url: &str) -> Result<Vec<u8>, Self::Error> {
		self.0
			.get(url)
			.map(|list| list.clone().into_bytes())
			.ok_or("not found")
	}
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
	// 1. The other platform: its key, a badge and a status list it signed.
	let original_key = JWK::generate_p256();
	let original_did = DIDKey::generate(&original_key).unwrap();
	let badge = sign_as_original(&original_key, badge(original_did.as_str())).await;
	let lists = InMemory(HashMap::from([(
		STATUS_URL,
		sign_as_original(&original_key, status_list(original_did.as_str())).await,
	)]));

	// 2. Your issuer: its key and DID.
	let issuer_key = JWK::generate_p256();
	let issuer_did = DIDKey::generate(&issuer_key).unwrap();
	let issuer_method = DIDKey::generate_url(&issuer_key).unwrap();

	// 3. Parse and verify. `trusted` is your trust list.
	let trusted = SubmittedOpenBadge::parse(&badge)
		.expect("an Open Badges 3.0 credential")
		.verify(DIDKey, |did| *did == *original_did, &lists)
		.await
		.expect("a valid badge from a trusted issuer");

	for warning in trusted.status_warnings() {
		eprintln!("status not checked: {warning:?}");
	}

	// 4. Reissue under your issuer, with the original issuer as `source`.
	let (badge, source) = trusted.into_parts();
	let holder = DIDKey::generate(&JWK::generate_p256()).unwrap();
	let credential = badge
		.reissue(
			ReissuanceIssuer {
				id: &issuer_did,
				name: "Example University",
			},
			Some(&holder),
			ReissueOptions {
				source: Some(source),
			},
		)
		.unwrap();

	// 5. Sign with your key.
	let signed = sign(
		credential,
		&issuer_method,
		&DIDKey.into_vm_resolver::<AnyMethod>(),
		&SingleSecretSigner::new(issuer_key).into_local(),
	)
	.await
	.unwrap();

	println!("{}", serde_json::to_string_pretty(&signed).unwrap());
}

fn badge(issuer: &str) -> Value {
	json!({
		"@context": ["https://www.w3.org/ns/credentials/v2", context::CONTEXT_URL],
		"id": "urn:uuid:cccccccc-0000-0000-0000-000000000000",
		"type": ["VerifiableCredential", "OpenBadgeCredential"],
		"name": "Data Structures 101",
		"issuer": { "id": issuer, "type": ["Profile"], "name": "Original University" },
		"validFrom": "2025-06-01T00:00:00Z",
		"credentialSubject": {
			"type": ["AchievementSubject"],
			"achievement": {
				"id": "urn:uuid:aaaaaaaa-0000-0000-0000-000000000000",
				"type": ["Achievement"],
				"name": "Data Structures 101",
				"criteria": { "narrative": "Passed all assignments." }
			}
		},
		"credentialStatus": {
			"id": format!("{STATUS_URL}#5"),
			"type": "BitstringStatusListEntry",
			"statusPurpose": "revocation",
			"statusListIndex": "5",
			"statusListCredential": STATUS_URL
		}
	})
}

fn status_list(issuer: &str) -> Value {
	json!({
		"@context": ["https://www.w3.org/ns/credentials/v2"],
		"id": STATUS_URL,
		"type": ["VerifiableCredential", "BitstringStatusListCredential"],
		"issuer": issuer,
		"validFrom": "2025-01-01T00:00:00Z",
		"credentialSubject": {
			"id": format!("{STATUS_URL}#list"),
			"type": "BitstringStatusList",
			"statusPurpose": "revocation",
			"encodedList": SizedBitString::new_zeroed(StatusSize::default(), 131_072).encode()
		}
	})
}

/// What the other platform does: sign with one `ecdsa-rdfc-2019` proof.
async fn sign_as_original(key: &JWK, credential: Value) -> String {
	let credential: AnyJsonCredential = serde_json::from_value(credential).unwrap();
	let method = DIDKey::generate_url(key).unwrap();
	let signed = AnySuite::EcdsaRdfc2019
		.sign_with(
			SignatureEnvironment {
				json_ld_loader: context::loader(),
				eip712_loader: (),
			},
			credential,
			DIDKey.into_vm_resolver::<AnyMethod>(),
			SingleSecretSigner::new(key.clone()).into_local(),
			AnyInputOptions {
				verification_method: Some(ReferenceOrOwned::Reference(method.into_iri())),
				..Default::default()
			},
			AnySignatureOptions::default(),
		)
		.await
		.unwrap();
	serde_json::to_string(&signed).unwrap()
}
