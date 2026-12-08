//! Verification of a submitted badge.
//!
//! Order, cheapest and safest first:
//! 1. Issuer binding: every proof's verification method belongs to the
//!    `issuer` DID.
//! 2. Trust: the consumer's predicate accepts the issuer DID. This runs before
//!    DID resolution, so an untrusted `did:web` is never fetched.
//! 3. Proof: the signatures verify.
//! 4. Status: Bitstring Status List validation (W3C Bitstring Status List
//!    v1.0, §3.2). The list URL comes from the badge.

use serde_json::{Map, Value};
use ssi::{
	claims::{
		Invalid, ProofValidationError, VerificationParameters,
		data_integrity::{AnySuite, DataIntegrity, DecodeError, Proofs},
		vc::AnyJsonCredential,
	},
	dids::{DID, DIDBuf, DIDResolver, DIDURL, VerificationMethodDIDResolver},
	json_ld::ContextLoader,
	status::bitstring_status_list::{
		BitstringStatusListCredential, BitstringStatusListEntry, StatusList, StatusPurpose,
		TimeToLive,
	},
	verification_methods::AnyMethod,
};

use crate::{SubmittedOpenBadge, context, reissue::Source};

/// Lower bound on status list entries (Bitstring Status List v1.0, §3.2). A
/// shorter list identifies its holders by position.
const MINIMUM_STATUS_LIST_ENTRIES: usize = 131_072;

/// Fetches a status list credential. The URL comes from a verified badge of a
/// trusted issuer, but the network policy (timeouts, redirects, size limits,
/// host allowlist) stays with the consumer.
pub trait StatusListFetcher {
	type Error: std::fmt::Display;

	#[allow(async_fn_in_trait)]
	async fn fetch(&self, url: &str) -> Result<Vec<u8>, Self::Error>;
}

/// A status check that did not run. The badge is still trusted: the consumer
/// decides whether to accept it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusWarning {
	/// The badge declares no status entry.
	NoStatus,

	/// A status entry of a type this crate does not check, such as
	/// `StatusList2021Entry`.
	UnsupportedEntryType(String),

	/// The status list is not a JSON credential, for example a JWT.
	UnsupportedListFormat { url: String },

	/// The fetcher failed.
	///
	/// The reissued credential carries no status of its own. A revocation of
	/// the original after reissuance never reaches it, so accepting this
	/// warning is permanent.
	Unreachable { url: String, reason: String },
}

#[derive(Debug, thiserror::Error)]
#[must_use]
pub enum VerifyError {
	#[error("the credential is not a Data Integrity secured credential: {0}")]
	Decode(#[from] DecodeError),

	#[error("the credential has no proof")]
	Unsigned,

	#[error("the credential issuer is not a DID")]
	IssuerNotDid,

	#[error("the issuer is {issuer}, but a proof is signed by {signer}")]
	IssuerMismatch { issuer: DIDBuf, signer: String },

	#[error("the issuer {0} is not trusted")]
	Untrusted(DIDBuf),

	#[error("the proof cannot be verified: {0}")]
	Proof(#[from] ProofValidationError),

	#[error("the credential is invalid: {0}")]
	Invalid(#[from] Invalid),

	#[error("invalid status entry: {0}")]
	InvalidStatusEntry(serde_json::Error),

	#[error("the status list at {url} is rejected: {error}")]
	StatusList {
		url: String,
		error: Box<VerifyError>,
	},

	#[error("the status list at {url} does not declare the {purpose} purpose")]
	StatusPurposeMismatch { url: String, purpose: &'static str },

	#[error("the status list at {url} cannot be decoded")]
	StatusListEncoding { url: String },

	#[error("the status list at {url} has fewer than 131,072 entries")]
	StatusListTooShort { url: String },

	#[error("the status index is outside the status list at {url}")]
	StatusIndexOutOfRange { url: String },

	#[error("the credential status is {purpose}")]
	Revoked { purpose: &'static str },
}

/// A badge whose proof verifies, whose issuer passed the consumer's trust
/// check, and which is not revoked or suspended.
#[derive(Debug)]
#[must_use]
pub struct TrustedOpenBadge {
	badge: SubmittedOpenBadge,
	issuer: DIDBuf,
	source: Source,
	status_warnings: Vec<StatusWarning>,
}

impl TrustedOpenBadge {
	/// The verified issuer DID.
	#[must_use]
	pub fn issuer(&self) -> &DID {
		&self.issuer
	}

	/// Status checks that did not run.
	#[must_use]
	pub fn status_warnings(&self) -> &[StatusWarning] {
		&self.status_warnings
	}

	/// The badge to reissue, and the original issuer to record as its
	/// `source` through [`ReissueOptions`](crate::ReissueOptions).
	#[must_use]
	pub fn into_parts(self) -> (SubmittedOpenBadge, Source) {
		(self.badge, self.source)
	}
}

impl SubmittedOpenBadge {
	/// Verifies the badge. See the module documentation for the order.
	///
	/// `trusted` decides which issuer DIDs are accepted, for the badge and for
	/// its status lists.
	pub async fn verify<D, F>(
		self,
		resolver: D,
		trusted: impl Fn(&DID) -> bool,
		fetcher: &F,
	) -> Result<TrustedOpenBadge, VerifyError>
	where
		D: DIDResolver,
		F: StatusListFetcher,
	{
		let params = VerificationParameters::from_resolver(VerificationMethodDIDResolver::<
			_,
			AnyMethod,
		>::new(resolver))
		.with_json_ld_loader(context::loader());

		let document = serde_json::to_vec(&self.credential).expect("a JSON map always serializes");
		let badge: DataIntegrity<AnyJsonCredential, AnySuite> =
			ssi::claims::data_integrity::from_json_slice(&document)?;

		let issuer = trusted_signer(&badge.proofs, self.credential.get("issuer"), &trusted)?;
		badge.verify(&params).await??;

		let status_warnings = check_status(&self.credential, &params, &trusted, fetcher).await?;

		let source = Source::from_issuer(&self.credential["issuer"]).expect(
			"`trusted_signer` accepted the issuer, so it is a string or an object with an `id`",
		);

		Ok(TrustedOpenBadge {
			badge: self,
			issuer,
			source,
			status_warnings,
		})
	}
}

type Params<R> = VerificationParameters<R, ContextLoader>;

/// Steps 1 and 2: the issuer DID, when every proof is signed by one of its
/// verification methods and `trusted` accepts it.
fn trusted_signer(
	proofs: &Proofs<AnySuite>,
	issuer: Option<&Value>,
	trusted: &impl Fn(&DID) -> bool,
) -> Result<DIDBuf, VerifyError> {
	let issuer = match issuer {
		Some(Value::String(id)) => Some(id.as_str()),
		Some(Value::Object(profile)) => profile.get("id").and_then(Value::as_str),
		_ => None,
	};
	let issuer = issuer
		.and_then(|id| DID::new(id).ok())
		.ok_or(VerifyError::IssuerNotDid)?;

	if proofs.is_empty() {
		return Err(VerifyError::Unsigned);
	}

	for proof in proofs.iter() {
		let method = proof.verification_method.id();
		let signer = DIDURL::new(method.as_bytes()).ok().map(DIDURL::did);
		if signer != Some(issuer) {
			return Err(VerifyError::IssuerMismatch {
				issuer: issuer.to_owned(),
				signer: method.to_string(),
			});
		}
	}

	if !trusted(issuer) {
		return Err(VerifyError::Untrusted(issuer.to_owned()));
	}

	Ok(issuer.to_owned())
}

/// Step 4, for every status entry of the badge.
async fn check_status<R>(
	credential: &Map<String, Value>,
	params: &Params<R>,
	trusted: &impl Fn(&DID) -> bool,
	fetcher: &impl StatusListFetcher,
) -> Result<Vec<StatusWarning>, VerifyError>
where
	R: ssi::verification_methods::VerificationMethodResolver<Method = AnyMethod>,
{
	let entries = match credential.get("credentialStatus") {
		None => return Ok(vec![StatusWarning::NoStatus]),
		Some(Value::Array(entries)) => entries.iter().collect(),
		Some(entry) => vec![entry],
	};

	let mut warnings = Vec::new();
	for entry in entries {
		let entry_type = entry
			.get("type")
			.and_then(Value::as_str)
			.unwrap_or_default();
		if entry_type != "BitstringStatusListEntry" {
			warnings.push(StatusWarning::UnsupportedEntryType(entry_type.to_owned()));
			continue;
		}

		let entry: BitstringStatusListEntry =
			serde_json::from_value(entry.clone()).map_err(VerifyError::InvalidStatusEntry)?;

		// A `message` entry carries information, not validity.
		if matches!(
			entry.status_purpose,
			StatusPurpose::Revocation | StatusPurpose::Suspension
		) && let Some(warning) = check_entry(&entry, params, trusted, fetcher).await?
		{
			warnings.push(warning);
		}
	}

	Ok(warnings)
}

/// Bitstring Status List v1.0, §3.2, for one entry.
async fn check_entry<R>(
	entry: &BitstringStatusListEntry,
	params: &Params<R>,
	trusted: &impl Fn(&DID) -> bool,
	fetcher: &impl StatusListFetcher,
) -> Result<Option<StatusWarning>, VerifyError>
where
	R: ssi::verification_methods::VerificationMethodResolver<Method = AnyMethod>,
{
	let url = entry.status_list_credential.as_str();

	let body = match fetcher.fetch(url).await {
		Ok(body) => body,
		Err(e) => {
			return Ok(Some(StatusWarning::Unreachable {
				url: url.to_owned(),
				reason: e.to_string(),
			}));
		}
	};

	if serde_json::from_slice::<Map<String, Value>>(&body).is_err() {
		return Ok(Some(StatusWarning::UnsupportedListFormat {
			url: url.to_owned(),
		}));
	}

	let list_error = |error: VerifyError| VerifyError::StatusList {
		url: url.to_owned(),
		error: Box::new(error),
	};

	let list: DataIntegrity<BitstringStatusListCredential, AnySuite> =
		ssi::claims::data_integrity::from_json_slice(&body).map_err(|e| list_error(e.into()))?;

	trusted_signer(
		&list.proofs,
		list.claims.other_properties.get("issuer"),
		trusted,
	)
	.map_err(list_error)?;

	list.verify(params)
		.await
		.map_err(|e| list_error(e.into()))?
		.map_err(|e| list_error(e.into()))?;

	let subject = &list.claims.credential_subject;
	let purpose = entry.status_purpose.name();
	if subject.status_purpose != entry.status_purpose {
		return Err(VerifyError::StatusPurposeMismatch {
			url: url.to_owned(),
			purpose,
		});
	}

	let bytes = subject
		.encoded_list
		.decode(None)
		.map_err(|_| VerifyError::StatusListEncoding {
			url: url.to_owned(),
		})?;

	let entry_count = bytes.len() * 8 / usize::from(u8::from(entry.status_size));
	if entry_count < MINIMUM_STATUS_LIST_ENTRIES {
		return Err(VerifyError::StatusListTooShort {
			url: url.to_owned(),
		});
	}

	let status = StatusList::from_bytes(bytes, TimeToLive::default())
		.get(entry.status_size, entry.status_list_index)
		.ok_or_else(|| VerifyError::StatusIndexOutOfRange {
			url: url.to_owned(),
		})?;

	if status != 0 {
		return Err(VerifyError::Revoked { purpose });
	}

	Ok(None)
}
