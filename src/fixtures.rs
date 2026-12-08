//! Test fixtures.

/// A VCDM 1.1 badge in the shape the DCC stack exports. Its proof is a
/// placeholder: it parses, it does not verify.
pub(crate) fn sample_vcdm_v1_badge() -> String {
	serde_json::json!({
		"@context": [
			"https://www.w3.org/2018/credentials/v1",
			"https://purl.imsglobal.org/spec/ob/v3p0/context-3.0.1.json",
			"https://w3id.org/security/suites/ed25519-2020/v1"
		],
		"id": "urn:uuid:cccccccc-0000-0000-0000-000000000000",
		"type": ["VerifiableCredential", "OpenBadgeCredential"],
		"name": "Data Structures 101",
		"issuer": {
			"id": "did:key:z6MkoriginalIssuer",
			"type": "Profile",
			"name": "DCC Demo University"
		},
		"issuanceDate": "2025-06-01T00:00:00Z",
		"expirationDate": "2030-06-01T00:00:00Z",
		"credentialStatus": {
			"id": "https://original.example/status/1#4",
			"type": "BitstringStatusListEntry",
			"statusPurpose": "revocation",
			"statusListIndex": "4",
			"statusListCredential": "https://original.example/status/1"
		},
		"credentialSubject": {
			"id": "did:key:z6MkoriginalHolder",
			"type": ["AchievementSubject"],
			"name": "Jane Student",
			"achievement": {
				"id": "urn:uuid:aaaaaaaa-0000-0000-0000-000000000000",
				"type": ["Achievement"],
				"name": "Data Structures 101",
				"description": "Completed the course.",
				"criteria": { "type": "Criteria", "narrative": "Passed all assignments." }
			}
		},
		"proof": {
			"type": "Ed25519Signature2020",
			"created": "2025-06-01T00:00:00Z",
			"verificationMethod": "did:key:z6MkoriginalIssuer#z6MkoriginalIssuer",
			"proofPurpose": "assertionMethod",
			"proofValue": "z58xkoG"
		}
	})
	.to_string()
}
