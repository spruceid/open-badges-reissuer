//! Verifies an Open Badges 3.0 credential, offers it to a wallet, and issues
//! it reissued under this server's key.
//!
//! Two listeners: `PORT` serves OpenID4VCI to wallets and must be public.
//! `INTERNAL_PORT` serves the offer API to the app and must not be public.
//!
//! Configuration (environment):
//!
//! | Variable | Default | |
//! |---|---|---|
//! | `TRUSTED_ISSUERS` | none | Comma-separated issuer DIDs to accept. When set, the app cannot change it. When empty, see [`Trust`]. |
//! | `PUBLIC_URL` | see below | HTTPS URL that wallets reach. |
//! | `TUNNEL_METRICS_URL` | unset | cloudflared metrics URL: the public URL is the quick tunnel hostname. |
//! | `ISSUER_NAME` | `Open Badges Reissuer` | |
//! | `KEY_FILE` | `issuer-key.json` | P-256 JWK. Created when missing. |
//! | `STORE_URL` | unset (memory) | `redis://` URL of Valkey or Redis 6.2+. |
//! | `PORT` | `3000` | OpenID4VCI, for wallets. |
//! | `INTERNAL_PORT` | `3001` | The offer API, for the app. |

// The `ssi` signing futures nest deeply, and the two listeners add more
// nesting. The default limit (128) is too small for the layout of the
// `/credential` handler future.
#![recursion_limit = "256"]
#![warn(clippy::unwrap_used)]

use std::{
	env, fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, sync::Arc, time::Duration,
};

use axum::routing::{get, post};
use iref::UriBuf;
use oid4vci::server::Oid4vciRouter;
use open_auth2::server::OAuth2Router;
use open_badges_reissuer::{
	OpenBadgeError, ReissuanceIssuer, ReissueOptions, StatusListFetcher, SubmittedOpenBadge,
	TrustedOpenBadge, VcdmCredential, VerifyError, sign,
	ssi::{
		JWK,
		claims::{
			SignatureError,
			data_integrity::{AnySuite, DataIntegrity},
		},
		dids::{AnyDidMethod, DID, DIDBuf, DIDKey, DIDResolver, DIDURLBuf},
		jwk::Params,
		verification_methods::{AnyMethod, SingleSecretSigner},
	},
};
use store::{Memory, Store, StoreError, Valkey};
use tokio::signal::unix::{SignalKind, signal};
use tower_http::trace::{DefaultMakeSpan, DefaultOnResponse, TraceLayer};
use tracing::Level;
use tracing_subscriber::EnvFilter;

mod issuance;
mod offers;
mod store;

pub struct Server<S> {
	public_url: UriBuf,
	issuer_name: String,
	key: JWK,
	issuer: DIDBuf,
	method: DIDURLBuf,
	/// Set by the operator. When it is not empty, it overrides the app.
	trusted: Vec<DIDBuf>,
	fetcher: Http,
	store: S,
}

/// The issuers that a badge may come from. An offer stores the policy it was
/// created with, and the claim uses the same policy.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
	/// Any issuer. The proof, the issuer binding and the status are still
	/// verified, but nobody vouches for the issuer. The trust check also no
	/// longer runs before DID resolution, so any `did:web` host is fetched.
	Any,
	Only(Vec<DIDBuf>),
}

impl Trust {
	fn accepts(&self, did: &DID) -> bool {
		match self {
			Self::Any => true,
			Self::Only(trusted) => trusted.iter().any(|trusted| **trusted == *did),
		}
	}
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error(transparent)]
	Badge(#[from] OpenBadgeError),
	#[error(transparent)]
	Verify(#[from] VerifyError),
	#[error("signing failed: {0}")]
	Sign(#[from] SignatureError),
	#[error(transparent)]
	Store(#[from] StoreError),
	#[error("the verification took more than {} seconds", VERIFY_TIMEOUT.as_secs())]
	Timeout,
}

/// Bounds a verification. The `did:web` resolver in `ssi` has no timeout of
/// its own, and each status list fetch can take up to 10 seconds.
const VERIFY_TIMEOUT: Duration = Duration::from_secs(30);

impl<S: Store> Server<S> {
	/// The operator list, or else the list that the app sends, or else any
	/// issuer.
	fn trust(&self, requested: Vec<DIDBuf>) -> Trust {
		if !self.trusted.is_empty() {
			Trust::Only(self.trusted.clone())
		} else if !requested.is_empty() {
			Trust::Only(requested)
		} else {
			Trust::Any
		}
	}

	async fn verify(&self, badge: &str, trust: &Trust) -> Result<TrustedOpenBadge, Error> {
		let verify = SubmittedOpenBadge::parse(badge)?.verify(
			AnyDidMethod::default(),
			|did| trust.accepts(did),
			&self.fetcher,
		);
		Ok(tokio::time::timeout(VERIFY_TIMEOUT, verify)
			.await
			.map_err(|_| Error::Timeout)??)
	}

	/// Verifies the badge again (its status can change after submission),
	/// then reissues it to the holder and signs it.
	async fn issue(
		&self,
		badge: &str,
		trust: &Trust,
		holder: &DID,
	) -> Result<DataIntegrity<VcdmCredential, AnySuite>, Error> {
		let (badge, source) = self.verify(badge, trust).await?.into_parts();
		let credential = badge.reissue(
			ReissuanceIssuer {
				id: &self.issuer,
				name: &self.issuer_name,
			},
			Some(holder),
			ReissueOptions {
				source: Some(source),
			},
		)?;
		Ok(sign(
			credential,
			&self.method,
			&DIDKey.into_vm_resolver::<AnyMethod>(),
			&SingleSecretSigner::new(self.key.clone()).into_local(),
		)
		.await?)
	}
}

/// Status list fetches: HTTPS only, no redirects, bounded time and size.
struct Http(reqwest::Client);

/// Status lists are a few kilobytes. Stop a host that sends more.
const MAX_LIST_BYTES: usize = 1 << 20;

impl StatusListFetcher for Http {
	type Error = String;

	async fn fetch(&self, url: &str) -> Result<Vec<u8>, Self::Error> {
		let mut response = self
			.0
			.get(url)
			.send()
			.await
			.and_then(reqwest::Response::error_for_status)
			.map_err(|error| error.to_string())?;
		let mut body = Vec::new();
		while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
			body.extend_from_slice(&chunk);
			if body.len() > MAX_LIST_BYTES {
				return Err(format!("the list is larger than {MAX_LIST_BYTES} bytes"));
			}
		}
		Ok(body)
	}
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() {
	// `RUST_LOG` overrides the level, for example `RUST_LOG=debug`.
	tracing_subscriber::fmt()
		.with_env_filter(
			EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
		)
		.init();

	let result = match var("STORE_URL") {
		Some(url) => match Valkey::connect(&url).await {
			Ok(store) => run(store).await,
			Err(error) => Err(error.into()),
		},
		None => run(Memory::default()).await,
	};
	if let Err(error) = result {
		let mut message = error.to_string();
		let mut source = error.source();
		while let Some(cause) = source {
			message = format!("{message}: {cause}");
			source = cause.source();
		}
		tracing::error!("{message}");
		std::process::exit(1);
	}
}

async fn run<S: Store>(store: S) -> Result<(), BoxError> {
	let port: u16 = var("PORT").map_or(Ok(3000), |port| port.parse())?;
	let internal_port: u16 = var("INTERNAL_PORT").map_or(Ok(3001), |port| port.parse())?;
	let key = load_key(&var("KEY_FILE").unwrap_or_else(|| "issuer-key.json".to_owned()))?;
	let trusted = var("TRUSTED_ISSUERS")
		.unwrap_or_default()
		.split(',')
		.map(str::trim)
		.filter(|did| !did.is_empty())
		.map(|did| DIDBuf::from_string(did.to_owned()))
		.collect::<Result<Vec<_>, _>>()?;
	if trusted.is_empty() {
		tracing::warn!(
			"TRUSTED_ISSUERS is empty: the app chooses the trusted issuers, and no choice accepts any issuer"
		);
	}
	let public_url = public_url(port).await?;

	let server = Server {
		issuer: DIDKey::generate(&key)?,
		method: DIDKey::generate_url(&key)?,
		key,
		public_url: UriBuf::new(public_url.into_bytes()).map_err(|_| "PUBLIC_URL is not a URI")?,
		issuer_name: var("ISSUER_NAME").unwrap_or_else(|| "Open Badges Reissuer".to_owned()),
		trusted,
		fetcher: Http(
			reqwest::Client::builder()
				.https_only(true)
				.redirect(reqwest::redirect::Policy::none())
				.timeout(Duration::from_secs(10))
				.build()?,
		),
		store,
	};

	tracing::info!(issuer = %server.issuer, trusted = server.trusted.len(), "issuer ready");
	tracing::info!(public = %server.public_url, internal_port, "listening");

	let server = Arc::new(server);
	let trace = TraceLayer::new_for_http()
		.make_span_with(DefaultMakeSpan::new().level(Level::INFO))
		.on_response(DefaultOnResponse::new().level(Level::INFO));
	let public = axum::Router::new()
		.route("/health", get(|| async {}))
		.oauth2_routes()
		.oid4vci_routes()
		.layer(trace.clone())
		.with_state(server.clone());
	let internal = axum::Router::new()
		.route("/health", get(|| async {}))
		.route("/config", get(offers::config::<S>))
		.route("/offers", post(offers::create::<S>))
		.route("/offers/{id}", get(offers::state::<S>))
		.layer(trace)
		.with_state(server);

	tokio::try_join!(serve(port, public), serve(internal_port, internal))?;
	Ok(())
}

async fn serve(port: u16, router: axum::Router) -> Result<(), BoxError> {
	let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
	axum::serve(listener, router)
		.with_graceful_shutdown(shutdown())
		.await?;
	Ok(())
}

/// SIGINT (Ctrl-C) or SIGTERM (`docker stop`, Kubernetes). As PID 1 in a
/// container, the process ignores a SIGTERM that it does not handle.
async fn shutdown() {
	let mut terminate = signal(SignalKind::terminate())
		.expect("fails only outside a Tokio runtime with signal support");
	tokio::select! {
		_ = tokio::signal::ctrl_c() => {}
		_ = terminate.recv() => {}
	}
}

/// An environment variable. Empty is unset: compose passes `${X:-}` as "".
fn var(name: &str) -> Option<String> {
	env::var(name).ok().filter(|value| !value.is_empty())
}

/// Loads the issuer key, or creates it on the first start.
///
/// The proofs are `ecdsa-rdfc-2019` and `ecdsa-sd-2023` on P-256, so the key
/// must be a P-256 private key. A wrong key fails here and not at the first
/// claim.
fn load_key(path: &str) -> Result<JWK, BoxError> {
	match std::fs::read_to_string(path) {
		Ok(json) => {
			let key: JWK = serde_json::from_str(&json)?;
			match &key.params {
				Params::EC(ec)
					if ec.curve.as_deref() == Some("P-256") && ec.ecc_private_key.is_some() =>
				{
					Ok(key)
				}
				_ => Err(format!("the key in {path} is not a P-256 private key").into()),
			}
		}
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
			let key = JWK::generate_p256();
			// Owner only, because the file holds the private key. `create_new`
			// fails when another process created the file first.
			OpenOptions::new()
				.write(true)
				.create_new(true)
				.mode(0o600)
				.open(path)?
				.write_all(serde_json::to_string(&key)?.as_bytes())?;
			tracing::info!("created a new issuer key in {path}");
			Ok(key)
		}
		Err(error) => Err(error.into()),
	}
}

/// `PUBLIC_URL`, or the hostname that a cloudflared quick tunnel reports on
/// its metrics endpoint, or `localhost` (a phone cannot reach it).
async fn public_url(port: u16) -> Result<String, BoxError> {
	if let Some(url) = var("PUBLIC_URL") {
		return Ok(url.trim_end_matches('/').to_owned());
	}
	let Some(metrics) = var("TUNNEL_METRICS_URL") else {
		tracing::warn!("no PUBLIC_URL, so a wallet on another device cannot reach this server");
		return Ok(format!("http://localhost:{port}"));
	};

	#[derive(serde::Deserialize)]
	struct QuickTunnel {
		hostname: String,
	}
	let client = reqwest::Client::new();
	for _ in 0..30 {
		let tunnel = match client.get(format!("{metrics}/quicktunnel")).send().await {
			Ok(response) => response.bytes().await.ok(),
			Err(_) => None,
		}
		.and_then(|body| serde_json::from_slice::<QuickTunnel>(&body).ok());
		if let Some(QuickTunnel { hostname }) = tunnel.filter(|t| !t.hostname.is_empty()) {
			return Ok(format!("https://{hostname}"));
		}
		tokio::time::sleep(Duration::from_secs(1)).await;
	}
	Err(format!("the tunnel at {metrics} reported no hostname").into())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn load(key: &JWK) -> Result<JWK, BoxError> {
		let file = tempfile::NamedTempFile::new().unwrap();
		std::fs::write(file.path(), serde_json::to_string(key).unwrap()).unwrap();
		load_key(file.path().to_str().unwrap())
	}

	/// A wrong key must stop the start, not the first claim.
	#[test]
	fn loads_only_a_p256_private_key() {
		let key = JWK::generate_p256();
		assert!(load(&key).is_ok());
		assert!(load(&key.to_public()).is_err(), "a public key cannot sign");
		assert!(load(&JWK::generate_ed25519().unwrap()).is_err());
	}
}
