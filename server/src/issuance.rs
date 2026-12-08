//! OpenID4VCI 1.0, pre-authorized code flow only.
//!
//! ```text
//! POST /offers       badge verified, stored under a pre-authorized code
//! POST /token        code → access token (single use)
//! POST /nonce        c_nonce (single use)
//! POST /credential   proof (holder key, c_nonce) + access token
//!                    → badge verified again, reissued to the holder, signed
//! ```

use std::{borrow::Cow, fmt, time::Duration};

use axum::{http::StatusCode, response::IntoResponse};
use indexmap::IndexMap;
use iref::{UriBuf, uri::Path};
use oid4vci::{
	CredentialOffer, Oid4vciCredential, StandardProfile,
	authorization::server::{Oid4VciAuthorizationServerParams, Oid4vciAuthorizationServerMetadata},
	client::Oid4vciTokenParams,
	credential::CredentialOrConfigurationId,
	endpoints::credential::{CredentialResponse, ImmediateCredentialResponse},
	issuer::{
		CredentialIssuerMetadata,
		metadata::{
			CredentialConfiguration, CredentialIssuerDisplay, CryptographicBindingMethod,
			KeyProofTypesSupported,
		},
	},
	offer::{CredentialOfferGrants, CredentialOfferParameters, PreAuthorizedCodeGrant},
	profile::{
		ProfileCredentialIssuerMetadata, ProfileCredentialRequest, ProfileCredentialResponse,
		StandardCredentialFormatMetadata,
		w3c_vc::{W3cVcDefinitionMetadata, W3cVcFormat, W3cVcFormatMetadata},
	},
	proof::{
		Proofs,
		jwt::{JwtProofBody, JwtProofVerifier},
	},
	server::{CredentialErrorCode, Oid4vciServer, Oid4vciServerError},
};
use open_auth2::{
	AccessTokenBuf, ClientIdBuf, Stateful,
	endpoints::token::TokenResponse,
	grant::pre_authorized_code::PreAuthorizedCodeTokenRequest,
	http::HeaderMap,
	server::{
		OAuth2Server, OAuth2ServerError,
		metadata::{GrantType, TokenEndpointAuthMethod},
	},
};
use open_badges_reissuer::{
	CREDENTIAL_TYPE, context,
	ssi::{
		JWK,
		claims::jws::JwsBuf,
		dids::{DIDBuf, DIDJWK, DIDKey, DIDURLBuf, VerificationMethodDIDResolver},
		jwk::Algorithm,
		verification_methods::AnyMethod,
	},
};
use uuid::Uuid;

use crate::{Server, Trust, store::Store};

pub const CONFIGURATION_ID: &str = "OpenBadgeCredential";

/// From the submission to the wallet scan. The submitter is on the app page.
pub const OFFER_TTL: Duration = Duration::from_secs(10 * 60);
const TOKEN_TTL: Duration = Duration::from_secs(5 * 60);
const NONCE_TTL: Duration = Duration::from_secs(5 * 60);
/// How long the page can still read the final state.
const RESULT_TTL: Duration = Duration::from_secs(10 * 60);

/// What a pre-authorized code and its access token grant.
#[derive(serde::Serialize, serde::Deserialize)]
struct Offer {
	/// The status key that the page polls. Not a secret.
	id: String,
	badge: String,
	/// The policy the badge was verified with. The claim verifies it again
	/// with the same policy.
	trust: Trust,
}

/// The progress of an offer, as the page shows it. Each state lives as long
/// as the code or token it describes, so a missing state means expired.
///
/// Serialized as `{"state": "failed", "reason": "…"}`, the body that
/// `GET /offers/{id}` returns.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum OfferState {
	Offered,
	Scanned,
	Issued,
	/// The badge failed verification at claim time. The reason is the
	/// verification error, for the submitter to diagnose.
	Failed {
		reason: String,
	},
}

fn code_key(code: &str) -> String {
	format!("code:{code}")
}

fn token_key(token: &str) -> String {
	format!("token:{token}")
}

fn nonce_key(nonce: &str) -> String {
	format!("nonce:{nonce}")
}

fn state_key(id: &str) -> String {
	format!("state:{id}")
}

/// 122 random bits.
fn random_token() -> String {
	Uuid::new_v4().simple().to_string()
}

impl<S: Store> Server<S> {
	fn endpoint(&self, name: &str) -> UriBuf {
		UriBuf::new(format!("{}/{name}", self.public_url).into_bytes())
			.expect("`public_url` is a URI and `name` is a path segment")
	}

	/// Stores a verified badge. Returns the offer id, for
	/// [`Self::state`], and the `openid-credential-offer://` URI.
	pub async fn offer(&self, badge: &str, trust: Trust) -> Result<(String, String), crate::Error> {
		let id = random_token();
		let code = random_token();
		let offer = Offer {
			id: id.clone(),
			badge: badge.to_owned(),
			trust,
		};
		let offer = serde_json::to_vec(&offer).expect("strings and DIDs serialize to JSON");
		self.store.put(&code_key(&code), offer, OFFER_TTL).await?;
		self.set_state(&id, OfferState::Offered, OFFER_TTL).await;

		let offer = CredentialOffer::Value(CredentialOfferParameters {
			credential_issuer: self.public_url.clone(),
			credential_configuration_ids: vec![CONFIGURATION_ID.to_owned()],
			grants: CredentialOfferGrants {
				pre_authorized_code: Some(PreAuthorizedCodeGrant::new(code)),
				..Default::default()
			},
		});
		Ok((id, offer.to_uri().into_string()))
	}

	/// `None` when the offer is unknown or expired.
	pub async fn state(&self, id: &str) -> Result<Option<OfferState>, crate::Error> {
		let state = self.store.get(&state_key(id)).await?;
		Ok(state.and_then(|state| serde_json::from_slice(&state).ok()))
	}

	/// Best effort: the page shows progress, and a store error here must not
	/// stop an issuance.
	async fn set_state(&self, id: &str, state: OfferState, ttl: Duration) {
		let value = serde_json::to_vec(&state).expect("a tag and a string serialize to JSON");
		if let Err(error) = self.store.put(&state_key(id), value, ttl).await {
			tracing::warn!(?state, "offer state not saved: {error}");
		}
	}
}

impl<S: Store> OAuth2Server for Server<S> {
	type Metadata = Oid4VciAuthorizationServerParams;
	/// The authorization code flow is not supported.
	type AuthorizationRequest = serde_json::Value;
	type TokenRequest = PreAuthorizedCodeTokenRequest;
	type TokenResponse = TokenResponse<TokenType, Oid4vciTokenParams>;

	async fn metadata(
		&self,
		_path: Option<&Path>,
	) -> Result<Cow<'_, Oid4vciAuthorizationServerMetadata>, OAuth2ServerError> {
		let mut metadata = Oid4vciAuthorizationServerMetadata::new(self.public_url.clone())
			.with_token_endpoint(self.endpoint("token"));
		metadata.grant_types_supported = vec![GrantType::PreAuthorizedCode];
		metadata.token_endpoint_auth_methods_supported = vec![TokenEndpointAuthMethod::None];
		metadata
			.extra
			.pre_authorized_grant_anonymous_access_supported = true;
		Ok(Cow::Owned(metadata))
	}

	async fn authorize(&self, _request: Stateful<serde_json::Value>) -> impl IntoResponse {
		StatusCode::NOT_FOUND
	}

	async fn token(
		&self,
		_headers: HeaderMap,
		request: PreAuthorizedCodeTokenRequest,
	) -> Result<Self::TokenResponse, OAuth2ServerError> {
		let offer = self
			.store
			.take(&code_key(&request.pre_authorized_code))
			.await
			.map_err(OAuth2ServerError::internal)?
			.ok_or_else(|| {
				tracing::warn!(
					"token rejected: the pre-authorized code is unknown, expired or used"
				);
				OAuth2ServerError::InvalidGrant
			})?;

		let id = serde_json::from_slice::<Offer>(&offer)
			.map_err(OAuth2ServerError::internal)?
			.id;
		let token = random_token();
		self.store
			.put(&token_key(&token), offer, TOKEN_TTL)
			.await
			.map_err(OAuth2ServerError::internal)?;
		self.set_state(&id, OfferState::Scanned, TOKEN_TTL).await;

		tracing::info!("access token issued");
		Ok(TokenResponse::new(
			AccessTokenBuf::new(token).expect("a random token has hexadecimal characters only"),
			TokenType::Bearer,
			Oid4vciTokenParams {
				authorization_details: vec![],
			},
		))
	}
}

impl<S: Store> Oid4vciServer for Server<S> {
	type Profile = StandardProfile;

	async fn metadata(
		&self,
		_path: Option<&Path>,
	) -> Result<Cow<'_, ProfileCredentialIssuerMetadata<StandardProfile>>, Oid4vciServerError> {
		Ok(Cow::Owned(CredentialIssuerMetadata {
			credential_issuer: self.public_url.clone(),
			credential_endpoint: self.endpoint("credential"),
			deferred_credential_endpoint: None,
			nonce_endpoint: Some(self.endpoint("nonce")),
			notification_endpoint: None,
			credential_request_encryption: None,
			credential_response_encryption: None,
			batch_credential_issuance: None,
			authorization_servers: vec![],
			display: vec![CredentialIssuerDisplay::new(&self.issuer_name)],
			credential_configurations_supported: IndexMap::from([(
				CONFIGURATION_ID.to_owned(),
				configuration(),
			)]),
		}))
	}

	async fn nonce(&self) -> Result<String, Oid4vciServerError> {
		let nonce = random_token();
		self.store
			.put(&nonce_key(&nonce), Vec::new(), NONCE_TTL)
			.await
			.map_err(internal)?;
		Ok(nonce)
	}

	async fn credential(
		&self,
		_headers: HeaderMap,
		access_token: AccessTokenBuf,
		request: ProfileCredentialRequest<StandardProfile>,
	) -> Result<ProfileCredentialResponse<StandardProfile>, Oid4vciServerError> {
		match &request.credential {
			CredentialOrConfigurationId::Configuration(id) if id == CONFIGURATION_ID => {}
			other => {
				return Err(rejection(
					CredentialErrorCode::UnknownCredentialConfiguration,
					format!("unknown credential: {other:?}"),
				));
			}
		}
		let Some(Proofs::Jwt(jwts)) = &request.proofs else {
			return Err(rejection(CredentialErrorCode::InvalidProof, "no jwt proof"));
		};
		let [jwt] = jwts.as_slice() else {
			return Err(rejection(
				CredentialErrorCode::InvalidProof,
				format!("{} jwt proofs, expected one", jwts.len()),
			));
		};

		// Read the offer without consuming the token: the token must survive
		// an `invalid_nonce` retry. `take` below consumes it.
		let offer = self
			.store
			.get(&token_key(&access_token))
			.await
			.map_err(internal)?
			.ok_or_else(unknown_token)?;
		let Offer { id, badge, trust } = serde_json::from_slice(&offer).map_err(internal)?;

		// `did:key` and `did:jwk` resolve offline, so a proof `kid` makes no
		// network request.
		let resolver = VerificationMethodDIDResolver::<_, AnyMethod>::new((DIDKey, DIDJWK));
		let proof = JwtProofVerifier::new(&self.public_url, &resolver)
			.verify(proof_issuer(jwt).as_deref(), jwt)
			.await
			.map_err(|error| {
				rejection(
					CredentialErrorCode::InvalidProof,
					format!("the proof is invalid: {error}"),
				)
			})?;

		// The nonce before the access token: a wallet that gets
		// `invalid_nonce` asks for a new nonce and retries with the same
		// token.
		let nonce = proof.nonce.ok_or_else(|| {
			rejection(CredentialErrorCode::InvalidNonce, "the proof has no nonce")
		})?;
		self.store
			.take(&nonce_key(&nonce))
			.await
			.map_err(internal)?
			.ok_or_else(|| {
				rejection(
					CredentialErrorCode::InvalidNonce,
					"the nonce is unknown, expired or used",
				)
			})?;

		// A concurrent request with the same token can win the race here.
		self.store
			.take(&token_key(&access_token))
			.await
			.map_err(internal)?
			.ok_or_else(unknown_token)?;

		let holder = proof_holder(jwt, &proof.key);
		let signed = match self.issue(&badge, &trust, &holder).await {
			Ok(signed) => signed,
			Err(error) => {
				tracing::warn!(%holder, "credential rejected at claim time: {error}");
				let reason = error.to_string();
				self.set_state(&id, OfferState::Failed { reason }, RESULT_TTL)
					.await;
				return Err(Oid4vciServerError::other(error));
			}
		};
		let credential = serde_json::to_value(signed).map_err(internal)?;
		self.set_state(&id, OfferState::Issued, RESULT_TTL).await;
		tracing::info!(%holder, "credential issued");

		Ok(CredentialResponse::Immediate(
			ImmediateCredentialResponse::new(vec![Oid4vciCredential::new(credential)]),
		))
	}
}

/// A Credential Request error. The reason goes to the log and to the wallet
/// as `error_description`.
fn rejection(code: CredentialErrorCode, reason: impl Into<String>) -> Oid4vciServerError {
	let reason = reason.into();
	tracing::warn!("credential rejected: {reason}");
	Oid4vciServerError::CredentialRequest(code, Some(reason))
}

/// The `iss` of a proof, unverified.
///
/// Token access is anonymous, so there is no client to bind `iss` to. The
/// verifier compares `iss` with the expected `client_id`, so this gives it the
/// proof's own value. The signature, `aud` and `c_nonce` are still verified.
fn proof_issuer(jwt: &JwsBuf) -> Option<ClientIdBuf> {
	let body = jwt
		.decode()
		.ok()?
		.try_map(|bytes| serde_json::from_slice::<JwtProofBody>(&bytes))
		.ok()?;
	ClientIdBuf::new(body.signing_bytes.payload.iss?).ok()
}

/// The DID the wallet presents as: the DID of the proof's `kid` when the wallet
/// names its key with a DID URL, otherwise the `did:jwk` of the `jwk` header.
///
/// The verifier resolved `kid` to `key`, so both name the same key.
fn proof_holder(jwt: &JwsBuf, key: &JWK) -> DIDBuf {
	jwt.decode()
		.ok()
		.and_then(|jws| jws.header().key_id.clone())
		.and_then(|kid| DIDURLBuf::new(kid.into_bytes()).ok())
		.map(|url| url.did().to_owned())
		.unwrap_or_else(|| DIDJWK::generate(key))
}

fn unknown_token() -> Oid4vciServerError {
	tracing::warn!("credential rejected: the access token is unknown, expired or used");
	Oid4vciServerError::Unauthorized("unknown access token".into())
}

fn internal(error: impl std::fmt::Display) -> Oid4vciServerError {
	tracing::error!("{error}");
	Oid4vciServerError::other(error)
}

fn configuration() -> CredentialConfiguration {
	let mut configuration =
		CredentialConfiguration::new(StandardCredentialFormatMetadata::W3c(W3cVcFormatMetadata {
			id: W3cVcFormat::LdpVc,
			credential_definition: W3cVcDefinitionMetadata {
				context: Some(
					serde_json::from_value(serde_json::json!([
						"https://www.w3.org/ns/credentials/v2",
						context::CONTEXT_URL
					]))
					.expect("two IRIs are a JSON-LD context"),
				),
				r#type: vec![
					"VerifiableCredential".to_owned(),
					CREDENTIAL_TYPE.to_owned(),
				],
			},
		}));
	configuration.credential_signing_alg_values_supported =
		vec!["ecdsa-rdfc-2019".into(), "ecdsa-sd-2023".into()];
	configuration.cryptographic_binding_methods_supported = vec![
		CryptographicBindingMethod::Other("did:jwk".to_owned()),
		CryptographicBindingMethod::Other("did:key".to_owned()),
	];
	configuration.proof_types_supported = IndexMap::from([(
		"jwt".to_owned(),
		KeyProofTypesSupported {
			proof_signing_alg_values_supported: vec![Algorithm::ES256, Algorithm::EdDSA],
			key_attestations_required: None,
		},
	)]);
	configuration
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum TokenType {
	Bearer,
}

impl fmt::Display for TokenType {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.write_str("Bearer")
	}
}

impl open_auth2::endpoints::token::TokenType for TokenType {}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::OfferState;

	/// The app reads this shape from `GET /offers/{id}`.
	#[test]
	fn offer_state_wire_shape() {
		assert_eq!(
			serde_json::to_value(OfferState::Scanned).unwrap(),
			json!({ "state": "scanned" })
		);
		let failed = OfferState::Failed {
			reason: "revoked".to_owned(),
		};
		assert_eq!(
			serde_json::to_value(&failed).unwrap(),
			json!({ "state": "failed", "reason": "revoked" })
		);
	}
}
