//! The internal API that the app calls: create an offer, read its state.
//!
//! It is served on `INTERNAL_PORT`, which only the app can reach. The
//! wallet-facing OpenID4VCI endpoints are on `PORT`.

use std::sync::Arc;

use axum::{
	Json,
	extract::{Path, State},
	http::StatusCode,
	response::{IntoResponse, Response},
};
use open_badges_reissuer::{StatusWarning, ssi::dids::DIDBuf};
use serde_json::json;

use crate::{Error, Server, Trust, issuance::OFFER_TTL, store::Store};

/// `GET /config`: the operator's trusted issuers. When the list is not
/// empty, the app cannot change it.
pub async fn config<S: Store>(State(server): State<Arc<Server<S>>>) -> Json<serde_json::Value> {
	Json(json!({
		"trusted_issuers": server.trusted,
		"locked": !server.trusted.is_empty(),
	}))
}

#[derive(serde::Deserialize)]
pub struct Submission {
	/// The badge JSON, as the submitter pasted it.
	badge: String,
	/// Ignored when the operator sets `TRUSTED_ISSUERS`. Empty accepts any
	/// issuer.
	#[serde(default)]
	trusted_issuers: Vec<DIDBuf>,
}

/// `POST /offers`.
///
/// 201 with the offer, or 422 with the reason the badge was rejected.
pub async fn create<S: Store>(
	State(server): State<Arc<Server<S>>>,
	Json(Submission {
		badge,
		trusted_issuers,
	}): Json<Submission>,
) -> Response {
	let trust = server.trust(trusted_issuers);
	let trusted = match server.verify(&badge, &trust).await {
		Ok(trusted) => trusted,
		Err(error) => {
			tracing::warn!("badge rejected: {error}");
			return (
				StatusCode::UNPROCESSABLE_ENTITY,
				Json(json!({ "error": error.to_string() })),
			)
				.into_response();
		}
	};
	let issuer_checked = matches!(trust, Trust::Only(_));
	let (id, offer_uri) = match server.offer(&badge, trust).await {
		Ok(offer) => offer,
		Err(error) => return internal(error),
	};

	tracing::info!(
		issuer = %trusted.issuer(),
		issuer_checked,
		status_warnings = ?trusted.status_warnings(),
		"badge verified, offer created"
	);
	let status_warnings: Vec<String> = trusted.status_warnings().iter().map(describe).collect();
	(
		StatusCode::CREATED,
		Json(json!({
			"id": id,
			"offer_uri": offer_uri,
			"issuer": trusted.issuer().as_str(),
			"issuer_checked": issuer_checked,
			"expires_in": OFFER_TTL.as_secs(),
			"status_warnings": status_warnings,
		})),
	)
		.into_response()
}

/// `GET /offers/{id}`: `{"state": …}` with `offered`, `scanned`, `issued`,
/// `failed` plus a `reason`, or `expired` for an unknown or expired offer.
pub async fn state<S: Store>(
	State(server): State<Arc<Server<S>>>,
	Path(id): Path<String>,
) -> Response {
	match server.state(&id).await {
		Ok(Some(state)) => Json(state).into_response(),
		Ok(None) => Json(json!({ "state": "expired" })).into_response(),
		Err(error) => internal(error),
	}
}

fn internal(error: Error) -> Response {
	tracing::error!("{error}");
	(
		StatusCode::INTERNAL_SERVER_ERROR,
		Json(json!({ "error": "internal error" })),
	)
		.into_response()
}

fn describe(warning: &StatusWarning) -> String {
	match warning {
		StatusWarning::NoStatus => "The badge declares no status.".to_owned(),
		StatusWarning::UnsupportedEntryType(kind) => {
			format!("The status type {kind} is not supported.")
		}
		StatusWarning::UnsupportedListFormat { url } => {
			format!("The status list at {url} is not a JSON credential.")
		}
		StatusWarning::Unreachable { url, .. } => {
			format!("The status list at {url} could not be fetched.")
		}
	}
}
