//! Rebuild policy:
//! - Replaced: `@context`, `id`, `issuer`, `validFrom`, and the subject `id`
//!   when the holder is known.
//! - Dropped: `proof`, `credentialStatus` and `refreshService`. They bind the
//!   credential to its original issuer. The achievement criteria `type` is
//!   dropped too: `ecdsa-sd-2023` cannot sign it (see [`SubmittedOpenBadge::reissue`]).
//! - Added, when [`ReissueOptions::source`] is set: `credentialSubject.source`,
//!   the original issuer. An existing `source` is kept.
//! - Preserved: everything else. `expirationDate` becomes `validUntil`.
//!
//! The first two lists are not options. A signed credential that kept any of
//! those members would carry a proof that fails, a false issuer, or another
//! issuer's revocation list.

use serde_json::{Map, Value, json};
use ssi::dids::DID;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
	OpenBadgeError, SubmittedOpenBadge, VcdmCredential,
	context::{CONTEXT_URL, CONTEXT_URL_PREFIX},
};

const VCDM_V1_CONTEXT_URL: &str = "https://www.w3.org/2018/credentials/v1";
const VCDM_V2_CONTEXT_URL: &str = "https://www.w3.org/ns/credentials/v2";

/// Members bound to the original issuer: its proof, status list entry and
/// refresh service.
const DROPPED_MEMBERS: [&str; 3] = ["proof", "credentialStatus", "refreshService"];

/// Contexts only the dropped members use: proof suites and status lists.
const DROPPED_CONTEXT_URLS: [&str; 5] = [
	"https://w3id.org/security/suites/ed25519-2020/v1",
	"https://w3id.org/security/data-integrity/v1",
	"https://w3id.org/security/data-integrity/v2",
	"https://w3id.org/vc/status-list/2021/v1",
	"https://www.w3.org/ns/credentials/status/v1",
];

/// The issuer of the reissued credential.
#[derive(Debug, Clone, Copy)]
pub struct ReissuanceIssuer<'a> {
	/// Issuer DID. The signing key must be one of its verification methods.
	pub id: &'a DID,

	/// Issuer display name.
	pub name: &'a str,
}

#[derive(Debug, Default)]
pub struct ReissueOptions {
	/// Record the original issuer as `credentialSubject.source`. Only a
	/// [`TrustedOpenBadge`](crate::TrustedOpenBadge) provides one.
	pub source: Option<Source>,
}

/// The original issuer as an Open Badges `Profile`, proven by
/// [`SubmittedOpenBadge::verify`].
///
/// The private field is the guarantee: no code outside this crate can build a
/// `Source`, so an unverified issuer cannot reach `credentialSubject.source`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source(Value);

impl Source {
	/// Wraps a credential `issuer` value, a URL or a `Profile` object, as a
	/// `Profile`.
	pub(crate) fn from_issuer(issuer: &Value) -> Option<Self> {
		let mut profile = match issuer {
			Value::String(id) => Map::from_iter([("id".to_owned(), Value::String(id.clone()))]),
			Value::Object(profile) => profile.clone(),
			_ => return None,
		};

		add_type(&mut profile, "Profile");
		Some(Self(Value::Object(profile)))
	}
}

impl SubmittedOpenBadge {
	/// Rebuilds the badge as an unsigned VCDM 2.0 credential issued by `issuer`,
	/// per the module's rebuild policy. `holder`, when given, becomes the
	/// subject `id`.
	pub fn reissue(
		self,
		issuer: ReissuanceIssuer<'_>,
		holder: Option<&DID>,
		options: ReissueOptions,
	) -> Result<VcdmCredential, OpenBadgeError> {
		let mut credential = self.credential;

		for member in DROPPED_MEMBERS {
			credential.remove(member);
		}

		let context = credential.remove("@context").unwrap_or(Value::Null);
		credential.insert("@context".to_owned(), rebuild_context(context)?);

		credential.insert(
			"id".to_owned(),
			Value::String(format!("urn:uuid:{}", Uuid::new_v4())),
		);

		credential.insert(
			"issuer".to_owned(),
			json!({
				"id": issuer.id.as_str(),
				"type": "Profile",
				"name": issuer.name,
			}),
		);

		let now = OffsetDateTime::now_utc()
			.format(&Rfc3339)
			.expect("the current UTC time always formats as RFC 3339");
		credential.remove("issuanceDate");
		credential.insert("validFrom".to_owned(), Value::String(now));

		if let Some(expiration) = credential.remove("expirationDate") {
			credential.entry("validUntil").or_insert(expiration);
		}

		if let Some(Value::Object(subject)) = credential.get_mut("credentialSubject") {
			if let Some(holder) = holder {
				subject.insert("id".to_owned(), Value::String(holder.to_string()));
			}

			// `source` is a term scoped to `AchievementSubject`. Under any
			// other type it expands to nothing, and no proof covers it.
			if let Some(Source(source)) = options.source {
				add_type(subject, "AchievementSubject");
				subject.entry("source").or_insert(source);
			}
		}

		// The Open Badges context gives the `criteria` property and the
		// `Criteria` class one IRI. ssi's `ecdsa-sd-2023` grouping compacts the
		// type to the property term, which expands to nothing inside the
		// criteria node, so the base proof never signs it. A presentation that
		// discloses criteria then carries a statement no signature covers.
		if let Some(Value::Object(criteria)) = credential
			.get_mut("credentialSubject")
			.and_then(|subject| subject.get_mut("achievement"))
			.and_then(|achievement| achievement.get_mut("criteria"))
		{
			criteria.remove("type");
		}

		serde_json::from_value(Value::Object(credential)).map_err(OpenBadgeError::Rebuild)
	}
}

/// Adds `name` to the node's `type`, a string or an array.
fn add_type(node: &mut Map<String, Value>, name: &str) {
	let name = Value::String(name.to_owned());
	match node.get_mut("type") {
		Some(Value::Array(types)) if !types.contains(&name) => types.push(name),
		Some(Value::Array(_)) => {}
		Some(current) if *current != name => *current = Value::Array(vec![current.take(), name]),
		Some(_) => {}
		None => {
			node.insert("type".to_owned(), Value::Array(vec![name]));
		}
	}
}

/// Normalizes the context to what the offline loader resolves: VCDM 2.0, the
/// embedded Open Badges revision, then any inline context objects. VCDM 1.1
/// and [`DROPPED_CONTEXT_URLS`] are removed. Any other URL is rejected.
fn rebuild_context(context: Value) -> Result<Value, OpenBadgeError> {
	let entries = match context {
		Value::Array(entries) => entries,
		Value::Null => Vec::new(),
		other => vec![other],
	};

	let mut result = vec![
		Value::String(VCDM_V2_CONTEXT_URL.to_owned()),
		Value::String(CONTEXT_URL.to_owned()),
	];

	for entry in entries {
		match entry {
			Value::String(url) => {
				if url != VCDM_V1_CONTEXT_URL
					&& url != VCDM_V2_CONTEXT_URL
					&& !url.starts_with(CONTEXT_URL_PREFIX)
					&& !DROPPED_CONTEXT_URLS.contains(&url.as_str())
				{
					return Err(OpenBadgeError::UnsupportedContext(url));
				}
			}
			entry => {
				if !result.contains(&entry) {
					result.push(entry);
				}
			}
		}
	}

	Ok(Value::Array(result))
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fixtures::sample_vcdm_v1_badge;

	fn issuer() -> ReissuanceIssuer<'static> {
		ReissuanceIssuer {
			id: DID::new("did:web:issuer.example").unwrap(),
			name: "Example University",
		}
	}

	fn reissue(badge: &str, holder: Option<&DID>, options: ReissueOptions) -> Value {
		let credential = SubmittedOpenBadge::parse(badge)
			.unwrap()
			.reissue(issuer(), holder, options)
			.unwrap();
		serde_json::to_value(&credential).unwrap()
	}

	#[test]
	fn reissues_under_the_new_issuer() {
		let holder = DID::new("did:jwk:eyJhbGciOiJFUzI1NiJ9").unwrap();
		let value = reissue(
			&sample_vcdm_v1_badge(),
			Some(holder),
			ReissueOptions::default(),
		);

		// Normalized context, minus the proof-suite context.
		assert_eq!(
			value["@context"],
			json!(["https://www.w3.org/ns/credentials/v2", CONTEXT_URL])
		);

		// Identity, issuer and validity are the new issuer's.
		let id = value["id"].as_str().unwrap();
		assert!(id.starts_with("urn:uuid:"));
		assert_ne!(id, "urn:uuid:cccccccc-0000-0000-0000-000000000000");
		assert_eq!(value["issuer"]["id"], "did:web:issuer.example");
		assert_eq!(value["issuer"]["name"], "Example University");
		assert!(value.get("issuanceDate").is_none());
		assert_eq!(value["validUntil"], "2030-06-01T00:00:00Z");

		// The original issuer's bindings are gone.
		assert!(value.get("proof").is_none());
		assert!(value.get("credentialStatus").is_none());

		// The subject is preserved, re-bound to the claiming wallet.
		assert_eq!(value["credentialSubject"]["id"], holder.as_str());
		assert_eq!(value["credentialSubject"]["name"], "Jane Student");
		assert_eq!(
			value["credentialSubject"]["achievement"]["name"],
			"Data Structures 101"
		);
		assert!(value["credentialSubject"].get("source").is_none());

		// The criteria keeps its content, without the type.
		assert_eq!(
			value["credentialSubject"]["achievement"]["criteria"],
			json!({ "narrative": "Passed all assignments." })
		);
	}

	#[test]
	fn preserves_the_subject_id_without_a_holder() {
		let value = reissue(&sample_vcdm_v1_badge(), None, ReissueOptions::default());
		assert_eq!(
			value["credentialSubject"]["id"],
			"did:key:z6MkoriginalHolder"
		);
	}

	#[test]
	fn adds_the_open_badges_context_when_missing() {
		let mut badge: Value = serde_json::from_str(&sample_vcdm_v1_badge()).unwrap();
		badge["@context"] = json!(["https://www.w3.org/2018/credentials/v1"]);

		let value = reissue(&badge.to_string(), None, ReissueOptions::default());
		assert_eq!(
			value["@context"],
			json!(["https://www.w3.org/ns/credentials/v2", CONTEXT_URL])
		);
	}

	#[test]
	fn rejects_contexts_the_signer_cannot_resolve() {
		let mut badge: Value = serde_json::from_str(&sample_vcdm_v1_badge()).unwrap();
		badge["@context"]
			.as_array_mut()
			.unwrap()
			.push(json!("https://example.org/custom/v1"));

		let badge = SubmittedOpenBadge::parse(&badge.to_string()).unwrap();
		assert!(matches!(
			badge.reissue(issuer(), None, ReissueOptions::default()),
			Err(OpenBadgeError::UnsupportedContext(url)) if url == "https://example.org/custom/v1"
		));
	}

	#[test]
	fn records_the_original_issuer_as_source() {
		let mut badge: Value = serde_json::from_str(&sample_vcdm_v1_badge()).unwrap();
		badge["credentialSubject"]
			.as_object_mut()
			.unwrap()
			.remove("type");
		let source = Source::from_issuer(&badge["issuer"]);

		let value = reissue(&badge.to_string(), None, ReissueOptions { source });
		let subject = &value["credentialSubject"];
		assert_eq!(
			subject["source"],
			json!({
				"id": "did:key:z6MkoriginalIssuer",
				"type": "Profile",
				"name": "DCC Demo University"
			})
		);
		// Required for `source` to expand.
		assert_eq!(subject["type"], json!(["AchievementSubject"]));
	}

	#[test]
	fn keeps_an_existing_source() {
		let mut badge: Value = serde_json::from_str(&sample_vcdm_v1_badge()).unwrap();
		let assessor = json!({ "id": "did:web:assessor.example", "type": ["Profile"] });
		badge["credentialSubject"]["source"] = assessor.clone();
		let source = Source::from_issuer(&badge["issuer"]);

		let value = reissue(&badge.to_string(), None, ReissueOptions { source });
		assert_eq!(value["credentialSubject"]["source"], assessor);
	}

	#[test]
	fn wraps_a_url_issuer_as_a_profile() {
		let source = Source::from_issuer(&json!("did:key:z6Mkissuer")).unwrap();
		assert_eq!(
			source.0,
			json!({ "id": "did:key:z6Mkissuer", "type": ["Profile"] })
		);
	}
}
