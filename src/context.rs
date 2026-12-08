//! Open Badges 3.0 JSON-LD contexts, embedded for offline canonicalization.
//!
//! The documents are copied without modification from 1EdTech and are not
//! under this crate's license. See `NOTICE`.

use std::collections::HashMap;

use ssi::json_ld::ContextLoader;

/// The context revision reissued credentials reference.
pub const CONTEXT_URL: &str = "https://purl.imsglobal.org/spec/ob/v3p0/context-3.0.3.json";

/// Prefix shared by every revision of the context URL.
pub(crate) const CONTEXT_URL_PREFIX: &str = "https://purl.imsglobal.org/spec/ob/v3p0/context";

/// Every revision a submitted badge may reference. Verification expands the
/// badge with the exact revision its issuer signed over.
const CONTEXTS: [(&str, &str); 3] = [
	(
		"https://purl.imsglobal.org/spec/ob/v3p0/context-3.0.1.json",
		include_str!("contexts/ob_v3p0_context_3_0_1.json"),
	),
	(
		"https://purl.imsglobal.org/spec/ob/v3p0/context-3.0.2.json",
		include_str!("contexts/ob_v3p0_context_3_0_2.json"),
	),
	(
		CONTEXT_URL,
		include_str!("contexts/ob_v3p0_context_3_0_3.json"),
	),
];

/// Offline JSON-LD context loader: the contexts `ssi` bundles (W3C, proof
/// suites, status lists) plus the embedded Open Badges revisions. Any other
/// context fails to load.
#[must_use]
pub fn loader() -> ContextLoader {
	let contexts =
		HashMap::from(CONTEXTS.map(|(url, document)| (url.to_owned(), document.to_owned())));

	ContextLoader::default()
		.with_context_map_from(contexts)
		.expect("the embedded contexts are valid JSON at valid IRIs")
}
