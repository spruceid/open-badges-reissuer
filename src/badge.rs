use serde_json::{Map, Value};

/// Primary type name of an Open Badges 3.0 credential.
pub const CREDENTIAL_TYPE: &str = "OpenBadgeCredential";

/// Type names identifying an Open Badges 3.0 credential. `AchievementCredential`
/// is the specification's alias for `OpenBadgeCredential`.
pub const CREDENTIAL_TYPES: [&str; 2] = [CREDENTIAL_TYPE, "AchievementCredential"];

/// Members known envelopes nest credentials under: presentations and
/// VerifierPlus share records.
const ENVELOPE_MEMBERS: [&str; 2] = ["verifiableCredential", "credential"];

#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum OpenBadgeError {
	#[error("the submitted document is not valid JSON")]
	Json(#[from] serde_json::Error),

	#[error("the submitted document holds more than one credential")]
	MultipleCredentials,

	#[error("the submitted document is not an Open Badges 3.0 credential")]
	NotAnOpenBadge,

	#[error("the credential has no achievement subject")]
	MissingAchievementSubject,

	#[error("the credential references an unsupported context: {0}")]
	UnsupportedContext(String),

	#[error("the credential cannot be rebuilt as a VCDM 2.0 credential: {0}")]
	Rebuild(serde_json::Error),
}

/// A structurally valid Open Badges 3.0 credential. Nothing about it is
/// verified: see [`Self::verify`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmittedOpenBadge {
	pub(crate) credential: Map<String, Value>,
}

impl SubmittedOpenBadge {
	/// Parses a document holding exactly one credential, bare or under a known
	/// envelope member (`verifiableCredential` or `credential`).
	pub fn parse(source: &str) -> Result<Self, OpenBadgeError> {
		let document: Value = serde_json::from_str(source)?;
		let mut entries = extract_credentials(document)?;

		match entries.len() {
			1 => Self::validate(entries.remove(0)),
			_ => Err(OpenBadgeError::MultipleCredentials),
		}
	}

	/// Parses every badge in a document. Same shapes as [`Self::parse`], any
	/// count. Enveloped credentials that are not badges are skipped. No badge
	/// at all is an error.
	pub fn parse_all(source: &str) -> Result<Vec<Self>, OpenBadgeError> {
		let document: Value = serde_json::from_str(source)?;

		let badges: Vec<Self> = extract_credentials(document)?
			.into_iter()
			.filter_map(|credential| Self::validate(credential).ok())
			.collect();

		if badges.is_empty() {
			return Err(OpenBadgeError::NotAnOpenBadge);
		}

		Ok(badges)
	}

	fn validate(credential: Map<String, Value>) -> Result<Self, OpenBadgeError> {
		if !has_badge_type(&credential) {
			return Err(OpenBadgeError::NotAnOpenBadge);
		}

		if !has_achievement_subject(&credential) {
			return Err(OpenBadgeError::MissingAchievementSubject);
		}

		Ok(Self { credential })
	}

	/// The badge name, when the source declares one.
	#[must_use]
	pub fn name(&self) -> Option<&str> {
		self.credential.get("name")?.as_str()
	}

	/// The badge as a standalone JSON document, the form to store it in.
	#[must_use]
	pub fn to_source(&self) -> String {
		serde_json::to_string(&self.credential).expect("a JSON map always serializes")
	}
}

/// Whether the credential declares an Open Badges type, as a string or an
/// array.
fn has_badge_type(credential: &Map<String, Value>) -> bool {
	match credential.get("type") {
		Some(Value::Array(entries)) => entries
			.iter()
			.filter_map(Value::as_str)
			.any(|name| CREDENTIAL_TYPES.contains(&name)),
		Some(Value::String(name)) => CREDENTIAL_TYPES.contains(&name.as_str()),
		_ => false,
	}
}

/// Whether the credential carries an achievement subject.
fn has_achievement_subject(credential: &Map<String, Value>) -> bool {
	matches!(
		credential.get("credentialSubject"),
		Some(Value::Object(subject)) if subject.contains_key("achievement")
	)
}

fn extract_credentials(document: Value) -> Result<Vec<Map<String, Value>>, OpenBadgeError> {
	let Value::Object(mut document) = document else {
		return Err(OpenBadgeError::NotAnOpenBadge);
	};

	let envelope = ENVELOPE_MEMBERS
		.into_iter()
		.find_map(|member| document.remove(member));

	let entries = match envelope {
		None => vec![Value::Object(document)],
		Some(Value::Array(credentials)) => credentials,
		Some(credential) => vec![credential],
	};

	entries
		.into_iter()
		.map(|entry| match entry {
			Value::Object(credential) => Ok(credential),
			_ => Err(OpenBadgeError::NotAnOpenBadge),
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::fixtures::sample_vcdm_v1_badge;

	#[test]
	fn accepts_a_bare_credential() {
		let badge = SubmittedOpenBadge::parse(&sample_vcdm_v1_badge()).unwrap();
		assert_eq!(badge.name(), Some("Data Structures 101"));
	}

	#[test]
	fn accepts_a_presentation_shaped_export() {
		let wrapped = format!(
			r#"{{"verifiableCredential": [{}]}}"#,
			sample_vcdm_v1_badge()
		);
		SubmittedOpenBadge::parse(&wrapped).unwrap();
	}

	#[test]
	fn accepts_a_verifierplus_share_record() {
		let wrapped = format!(
			r#"{{"_id": "x", "controller": "did:web:verifier.example", "credential": [{}]}}"#,
			sample_vcdm_v1_badge()
		);
		SubmittedOpenBadge::parse(&wrapped).unwrap();
	}

	#[test]
	fn parses_every_badge_in_a_shared_export() {
		let badge = sample_vcdm_v1_badge();
		let wrapped = format!(
			r#"{{"@context": ["https://www.w3.org/ns/credentials/v2"],
			     "type": ["VerifiablePresentation"],
			     "verifiableCredential": [{badge}, {badge}]}}"#
		);

		let badges = SubmittedOpenBadge::parse_all(&wrapped).unwrap();
		assert_eq!(badges.len(), 2);

		// Each badge round-trips as a standalone document.
		let reparsed = SubmittedOpenBadge::parse(&badges[0].to_source()).unwrap();
		assert_eq!(reparsed.name(), Some("Data Structures 101"));
	}

	#[test]
	fn skips_non_badge_credentials_in_a_shared_export() {
		let badge = sample_vcdm_v1_badge();
		let other =
			r#"{"type": ["VerifiableCredential"], "credentialSubject": {"id": "did:example:s"}}"#;
		let wrapped = format!(r#"{{"verifiableCredential": [{other}, {badge}]}}"#);

		let badges = SubmittedOpenBadge::parse_all(&wrapped).unwrap();
		assert_eq!(badges.len(), 1);

		let none = format!(r#"{{"verifiableCredential": [{other}]}}"#);
		assert!(matches!(
			SubmittedOpenBadge::parse_all(&none),
			Err(OpenBadgeError::NotAnOpenBadge)
		));
	}

	#[test]
	fn rejects_multi_credential_exports() {
		let badge = sample_vcdm_v1_badge();
		let wrapped = format!(r#"{{"verifiableCredential": [{badge}, {badge}]}}"#);
		assert!(matches!(
			SubmittedOpenBadge::parse(&wrapped),
			Err(OpenBadgeError::MultipleCredentials)
		));
	}

	#[test]
	fn rejects_documents_that_are_not_badges() {
		assert!(matches!(
			SubmittedOpenBadge::parse("not json"),
			Err(OpenBadgeError::Json(_))
		));
		assert!(matches!(
			SubmittedOpenBadge::parse(r#"{"type": ["VerifiableCredential"]}"#),
			Err(OpenBadgeError::NotAnOpenBadge)
		));
		assert!(matches!(
			SubmittedOpenBadge::parse(
				r#"{"type": ["VerifiableCredential", "OpenBadgeCredential"]}"#
			),
			Err(OpenBadgeError::MissingAchievementSubject)
		));
	}
}
