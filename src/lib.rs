//! Verify an Open Badges 3.0 credential and reissue it as a W3C VCDM 2.0
//! credential signed by your own issuer key.
//!
//! ```text
//! SubmittedOpenBadge::parse      structure only: badge type, achievement subject
//!         │
//!         ├── verify (optional)  proof, issuer binding, trust, status
//!         │         └─▶ TrustedOpenBadge ──into_parts──▶ (SubmittedOpenBadge, Source)
//!         ▼
//! SubmittedOpenBadge::reissue    unsigned VCDM 2.0 credential under the new issuer
//!         ▼
//! sign                           `ecdsa-rdfc-2019` + `ecdsa-sd-2023` proof set
//! ```
//!
//! `ssi` types appear in the public API. Use the re-exported [`ssi`] to get
//! the same version.

#![warn(clippy::unwrap_used)]
pub use ssi;

mod badge;
pub mod context;
mod reissue;
mod sign;
mod verify;

pub use badge::{CREDENTIAL_TYPE, CREDENTIAL_TYPES, OpenBadgeError, SubmittedOpenBadge};
pub use reissue::{ReissuanceIssuer, ReissueOptions, Source};
pub use sign::sign;
pub use verify::{StatusListFetcher, StatusWarning, TrustedOpenBadge, VerifyError};

/// The reissued credential, before and after signing.
pub use ssi::claims::vc::v2::JsonCredential as VcdmCredential;

#[cfg(test)]
mod fixtures;
