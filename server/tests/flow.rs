//! The binary, end to end, with this test as the wallet.

use std::{
	process::{Child, Command},
	time::Duration,
};

use iref::UriBuf;
use oid4vci::proof::jwt::{JwkProofSigner, create_jwt_proof};
use open_badges_reissuer::{
	context,
	ssi::{
		JWK,
		claims::{
			SignatureEnvironment,
			data_integrity::{AnyInputOptions, AnySignatureOptions, AnySuite, CryptographicSuite},
			jws::JwsSigner,
			vc::AnyJsonCredential,
		},
		dids::{DIDJWK, DIDKey, DIDResolver},
		verification_methods::{AnyMethod, ReferenceOrOwned, SingleSecretSigner},
	},
};
use serde_json::{Value, json};

const PRE_AUTHORIZED_GRANT: &str = "urn:ietf:params:oauth:grant-type:pre-authorized_code";

/// The server process, stopped on drop.
struct Reissuer {
	child: Child,
	/// OpenID4VCI, for the wallet.
	url: String,
	/// The offer API, for the app.
	internal: String,
	http: reqwest::Client,
	_dir: tempfile::TempDir,
}

impl Drop for Reissuer {
	fn drop(&mut self) {
		self.child.kill().ok();
	}
}

impl Reissuer {
	async fn start(trusted: &str) -> Self {
		let port = free_port();
		let internal_port = free_port();

		let dir = tempfile::tempdir().unwrap();
		let url = format!("http://127.0.0.1:{port}");
		let child = Command::new(env!("CARGO_BIN_EXE_reissuer"))
			.env("PORT", port.to_string())
			.env("INTERNAL_PORT", internal_port.to_string())
			.env("PUBLIC_URL", &url)
			.env("TRUSTED_ISSUERS", trusted)
			.env("KEY_FILE", dir.path().join("key.json"))
			.env_remove("STORE_URL")
			.spawn()
			.unwrap();

		let server = Self {
			child,
			url,
			internal: format!("http://127.0.0.1:{internal_port}"),
			http: reqwest::Client::new(),
			_dir: dir,
		};
		for _ in 0..100 {
			let health = |url: &str| server.http.get(format!("{url}/health")).send();
			if health(&server.url).await.is_ok() && health(&server.internal).await.is_ok() {
				return server;
			}
			tokio::time::sleep(Duration::from_millis(50)).await;
		}
		panic!("the server did not start");
	}

	/// Submits a trusted badge and returns the pre-authorized code and the
	/// id of its offer.
	async fn offer(&self, badge: &str) -> (String, String) {
		let response = self.submit(badge, &[]).await;
		assert_eq!(response.status(), 201);
		let offer: Value = response.json().await.unwrap();
		(
			pre_authorized_code(offer["offer_uri"].as_str().unwrap()),
			offer["id"].as_str().unwrap().to_owned(),
		)
	}

	/// The offer state that the app polls.
	async fn state(&self, id: &str) -> String {
		let response: Value = self
			.http
			.get(format!("{}/offers/{id}", self.internal))
			.send()
			.await
			.unwrap()
			.json()
			.await
			.unwrap();
		response["state"].as_str().unwrap().to_owned()
	}

	fn at(&self, path: &str) -> String {
		format!("{}{path}", self.url)
	}

	/// `trusted` is the app's list. Empty sends none.
	async fn submit(&self, badge: &str, trusted: &[&str]) -> reqwest::Response {
		self.http
			.post(format!("{}/offers", self.internal))
			.json(&json!({ "badge": badge, "trusted_issuers": trusted }))
			.send()
			.await
			.unwrap()
	}

	async fn token(&self, code: &str) -> reqwest::Response {
		self.http
			.post(self.at("/token"))
			.form(&[
				("grant_type", PRE_AUTHORIZED_GRANT),
				("pre-authorized_code", code),
			])
			.send()
			.await
			.unwrap()
	}

	async fn nonce(&self) -> String {
		let response: Value = self
			.http
			.post(self.at("/nonce"))
			.send()
			.await
			.unwrap()
			.json()
			.await
			.unwrap();
		response["c_nonce"].as_str().unwrap().to_owned()
	}

	/// `iss` is optional: token access is anonymous.
	async fn credential(
		&self,
		token: &str,
		iss: Option<&str>,
		holder: impl JwsSigner,
		nonce: String,
	) -> reqwest::Response {
		let proof = create_jwt_proof(
			iss.map(ToOwned::to_owned),
			UriBuf::new(self.url.clone().into_bytes()).unwrap(),
			None,
			Some(nonce),
			holder,
		)
		.await
		.unwrap();
		self.http
			.post(self.at("/credential"))
			.bearer_auth(token)
			.json(&json!({
				"credential_configuration_id": "OpenBadgeCredential",
				"proofs": { "jwt": [proof.as_str()] }
			}))
			.send()
			.await
			.unwrap()
	}
}

fn free_port() -> u16 {
	let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
	listener.local_addr().unwrap().port()
}

/// The pre-authorized code inside an offer URI.
fn pre_authorized_code(offer_uri: &str) -> String {
	let query = offer_uri
		.strip_prefix("openid-credential-offer://?")
		.unwrap();
	let (_, offer) = url::form_urlencoded::parse(query.as_bytes())
		.find(|(name, _)| name == "credential_offer")
		.unwrap();
	let offer: Value = serde_json::from_str(&offer).unwrap();
	offer["grants"][PRE_AUTHORIZED_GRANT]["pre-authorized_code"]
		.as_str()
		.unwrap()
		.to_owned()
}

/// A badge signed by a new `did:key`, as the original platform does.
async fn original_badge() -> (String, String) {
	let key = JWK::generate_p256();
	let did = DIDKey::generate(&key).unwrap();
	let badge: AnyJsonCredential = serde_json::from_value(json!({
		"@context": ["https://www.w3.org/ns/credentials/v2", context::CONTEXT_URL],
		"id": "urn:uuid:cccccccc-0000-0000-0000-000000000000",
		"type": ["VerifiableCredential", "OpenBadgeCredential"],
		"name": "Data Structures 101",
		"issuer": { "id": did.as_str(), "type": ["Profile"], "name": "Original University" },
		"validFrom": "2025-06-01T00:00:00Z",
		"credentialSubject": {
			"type": ["AchievementSubject"],
			"achievement": {
				"id": "urn:uuid:aaaaaaaa-0000-0000-0000-000000000000",
				"type": ["Achievement"],
				"name": "Data Structures 101",
				"criteria": { "narrative": "Passed all assignments." }
			}
		}
	}))
	.unwrap();
	let signed = AnySuite::EcdsaRdfc2019
		.sign_with(
			SignatureEnvironment {
				json_ld_loader: context::loader(),
				eip712_loader: (),
			},
			badge,
			DIDKey.into_vm_resolver::<AnyMethod>(),
			SingleSecretSigner::new(key.clone()).into_local(),
			AnyInputOptions {
				verification_method: Some(ReferenceOrOwned::Reference(
					DIDKey::generate_url(&key).unwrap().into_iri(),
				)),
				..Default::default()
			},
			AnySignatureOptions::default(),
		)
		.await
		.unwrap();
	(serde_json::to_string(&signed).unwrap(), did.to_string())
}

#[tokio::test]
async fn a_wallet_claims_a_reissued_badge_once() {
	let (badge, original) = original_badge().await;
	let server = Reissuer::start(&original).await;

	// The wallet names itself in `iss` with its holder DID.
	let holder = JWK::generate_p256();
	let client = DIDJWK::generate(&holder).to_string();

	let (code, id) = server.offer(&badge).await;
	assert_eq!(server.state(&id).await, "offered");
	let token: Value = server.token(&code).await.json().await.unwrap();
	let token = token["access_token"].as_str().unwrap();
	assert_eq!(server.state(&id).await, "scanned");
	assert_eq!(
		server.token(&code).await.status(),
		400,
		"a pre-authorized code works once"
	);

	let nonce = server.nonce().await;
	let response = server
		.credential(token, Some(&client), JwkProofSigner(&holder), nonce.clone())
		.await;
	assert!(
		response.status().is_success(),
		"{}",
		response.text().await.unwrap()
	);
	let response: Value = response.json().await.unwrap();
	let credential = &response["credentials"][0]["credential"];

	assert_eq!(
		credential["credentialSubject"]["id"],
		DIDJWK::generate(&holder).as_str()
	);
	assert_eq!(credential["credentialSubject"]["source"]["id"], original);
	assert_ne!(credential["issuer"]["id"], original);
	assert_eq!(credential["proof"].as_array().unwrap().len(), 2);
	assert_eq!(server.state(&id).await, "issued");
	assert_eq!(server.state("unknown").await, "expired");

	assert_eq!(
		server
			.credential(
				token,
				Some(&client),
				JwkProofSigner(&holder),
				server.nonce().await
			)
			.await
			.status(),
		401,
		"an access token works once"
	);

	// A captured proof, sent with the access token of a second offer.
	let (code, _) = server.offer(&badge).await;
	let token: Value = server.token(&code).await.json().await.unwrap();
	let token = token["access_token"].as_str().unwrap();
	let replay = server
		.credential(token, Some(&client), JwkProofSigner(&holder), nonce)
		.await;
	assert_eq!(replay.status(), 400, "a nonce works once");
	let replay: Value = replay.json().await.unwrap();
	assert_eq!(replay["error"], "invalid_nonce");
}

#[tokio::test]
async fn a_wallet_without_iss_claims_a_reissued_badge() {
	let (badge, original) = original_badge().await;
	let server = Reissuer::start(&original).await;

	let (code, _) = server.offer(&badge).await;
	let token: Value = server.token(&code).await.json().await.unwrap();
	let token = token["access_token"].as_str().unwrap();

	let holder = JWK::generate_p256();
	let response = server
		.credential(token, None, JwkProofSigner(&holder), server.nonce().await)
		.await;
	assert!(
		response.status().is_success(),
		"{}",
		response.text().await.unwrap()
	);
}

/// A wallet that names its key with a `did:key` URL in `kid` presents as that
/// `did:key`, so the badge must be bound to it and not to a `did:jwk`.
#[tokio::test]
async fn a_did_key_wallet_holds_the_badge_under_its_did_key() {
	let (badge, original) = original_badge().await;
	let server = Reissuer::start(&original).await;

	let (code, _) = server.offer(&badge).await;
	let token: Value = server.token(&code).await.json().await.unwrap();
	let token = token["access_token"].as_str().unwrap();

	let mut holder = JWK::generate_p256();
	holder.key_id = Some(DIDKey::generate_url(&holder).unwrap().to_string());
	let response = server
		.credential(token, None, &holder, server.nonce().await)
		.await;
	assert!(
		response.status().is_success(),
		"{}",
		response.text().await.unwrap()
	);
	let response: Value = response.json().await.unwrap();
	assert_eq!(
		response["credentials"][0]["credential"]["credentialSubject"]["id"],
		DIDKey::generate(&holder).unwrap().as_str()
	);
}

#[tokio::test]
async fn advertises_only_what_it_supports() {
	let server = Reissuer::start("").await;
	let get = |path: &'static str| {
		let request = server.http.get(server.at(path));
		async move { request.send().await.unwrap().json::<Value>().await.unwrap() }
	};

	let issuer = get("/.well-known/openid-credential-issuer").await;
	let configuration = &issuer["credential_configurations_supported"]["OpenBadgeCredential"];
	assert_eq!(configuration["format"], "ldp_vc");
	assert_eq!(
		configuration["credential_definition"]["type"],
		json!(["VerifiableCredential", "OpenBadgeCredential"])
	);

	let authorization = get("/.well-known/oauth-authorization-server").await;
	assert_eq!(
		authorization["grant_types_supported"],
		json!([PRE_AUTHORIZED_GRANT])
	);
	assert_eq!(
		authorization["token_endpoint_auth_methods_supported"],
		json!(["none"])
	);
	assert_eq!(
		authorization["pre-authorized_grant_anonymous_access_supported"],
		true
	);
}

#[tokio::test]
async fn rejects_a_badge_from_an_untrusted_issuer() {
	let (badge, _) = original_badge().await;
	let server = Reissuer::start("did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK").await;

	let response = server.submit(&badge, &[]).await;
	assert_eq!(response.status(), 422);
	let response: Value = response.json().await.unwrap();
	assert!(
		response["error"]
			.as_str()
			.unwrap()
			.contains("is not trusted"),
		"{response}"
	);
}

#[tokio::test]
async fn the_operator_list_overrides_the_app() {
	let (badge, original) = original_badge().await;
	let server = Reissuer::start(&original).await;

	let config: Value = server
		.http
		.get(format!("{}/config", server.internal))
		.send()
		.await
		.unwrap()
		.json()
		.await
		.unwrap();
	assert_eq!(
		config,
		json!({ "trusted_issuers": [original], "locked": true })
	);

	let response = server.submit(&badge, &["did:example:other"]).await;
	assert_eq!(response.status(), 201, "the app list is ignored");
}

#[tokio::test]
async fn without_an_operator_list_the_app_decides() {
	let (badge, original) = original_badge().await;
	let server = Reissuer::start("").await;

	let response = server.submit(&badge, &["did:example:other"]).await;
	assert_eq!(response.status(), 422, "the issuer is not in the app list");

	let response = server.submit(&badge, &[&original]).await;
	assert_eq!(response.status(), 201);
	let offer: Value = response.json().await.unwrap();
	assert_eq!(offer["issuer_checked"], true);

	// No list: any issuer, with a flag for the warning. The claim verifies
	// the badge again with the same policy.
	let response = server.submit(&badge, &[]).await;
	assert_eq!(response.status(), 201);
	let offer: Value = response.json().await.unwrap();
	assert_eq!(offer["issuer_checked"], false);
	let code = pre_authorized_code(offer["offer_uri"].as_str().unwrap());
	let token: Value = server.token(&code).await.json().await.unwrap();
	let response = server
		.credential(
			token["access_token"].as_str().unwrap(),
			None,
			JwkProofSigner(&JWK::generate_p256()),
			server.nonce().await,
		)
		.await;
	assert!(
		response.status().is_success(),
		"{}",
		response.text().await.unwrap()
	);
}

#[tokio::test]
async fn the_public_port_does_not_serve_the_offer_api() {
	let server = Reissuer::start("").await;
	for response in [
		server.http.post(server.at("/offers")).body("{}").send(),
		server.http.get(server.at("/offers/any")).send(),
	] {
		assert_eq!(response.await.unwrap().status(), 404);
	}
}
