//! `ldp_vc` proof set for a reissued credential:
//! - `ecdsa-rdfc-2019`, a full-document proof any verifier can check;
//! - `ecdsa-sd-2023`, a base proof holders derive selective presentations
//!   from. [`MANDATORY_POINTERS`] lists what every derivation keeps.

use ssi::{
	JsonPointerBuf,
	claims::{
		SignatureEnvironment, SignatureError,
		data_integrity::{
			AnyInputOptions, AnyProtocol, AnySignatureOptions, AnySuite, CryptographicSuite,
			DataIntegrity,
		},
	},
	crypto::Algorithm,
	dids::DIDURL,
	verification_methods::{
		AnyMethod, MessageSigner, ReferenceOrOwned, Signer, VerificationMethodResolver,
		protocol::WithProtocol,
	},
};

use crate::{VcdmCredential, context};

/// The algorithm type `AnySuite` signs with.
type AnyAlgorithm = WithProtocol<Algorithm, AnyProtocol>;

/// Credential members every derived presentation keeps. `/validUntil` and
/// `/credentialStatus` join the set when the credential carries them.
///
/// The same floor SD-JWT VC forbids concealing (`iss`, `nbf`/`exp`, `cnf`,
/// `status`): issuer, validity, holder binding and revocation. Root `id` and
/// `type` need no pointer, selection always keeps them. No subject claim is
/// mandatory.
const MANDATORY_POINTERS: [&str; 3] = ["/issuer", "/validFrom", "/credentialSubject/id"];

/// Signs a reissued credential with the module's proof set. Both proofs
/// reference `method`, a verification method of the credential's issuer DID:
/// [`SubmittedOpenBadge::verify`](crate::SubmittedOpenBadge::verify) rejects
/// any other binding. `resolver` must resolve `method`, and `signer` must hold
/// its private key.
pub async fn sign<R, S>(
	credential: VcdmCredential,
	method: &DIDURL,
	resolver: &R,
	signer: &S,
) -> Result<DataIntegrity<VcdmCredential, AnySuite>, SignatureError>
where
	R: VerificationMethodResolver<Method = AnyMethod>,
	S: Signer<AnyMethod>,
	S::MessageSigner: MessageSigner<AnyAlgorithm>,
{
	let mut sd_options = AnySignatureOptions::default();
	sd_options.mandatory_pointers = mandatory_pointers(&credential);

	let mut signed = sign_proof(
		AnySuite::EcdsaRdfc2019,
		credential.clone(),
		method,
		AnySignatureOptions::default(),
		resolver,
		signer,
	)
	.await?;

	let sd = sign_proof(
		AnySuite::EcdsaSd2023,
		credential,
		method,
		sd_options,
		resolver,
		signer,
	)
	.await?;

	signed.proofs.extend(sd.proofs);
	Ok(signed)
}

fn mandatory_pointers(credential: &VcdmCredential) -> Vec<JsonPointerBuf> {
	let conditional = [
		("/validUntil", credential.valid_until.is_some()),
		(
			"/credentialStatus",
			!credential.credential_status.is_empty(),
		),
	];

	MANDATORY_POINTERS
		.into_iter()
		.chain(
			conditional
				.into_iter()
				.filter_map(|(pointer, present)| present.then_some(pointer)),
		)
		.map(|p| p.parse().expect("the module's pointers are well-formed"))
		.collect()
}

async fn sign_proof<R, S>(
	suite: AnySuite,
	credential: VcdmCredential,
	method: &DIDURL,
	signature_options: AnySignatureOptions,
	resolver: &R,
	signer: &S,
) -> Result<DataIntegrity<VcdmCredential, AnySuite>, SignatureError>
where
	R: VerificationMethodResolver<Method = AnyMethod>,
	S: Signer<AnyMethod>,
	S::MessageSigner: MessageSigner<AnyAlgorithm>,
{
	let proof_options = AnyInputOptions {
		verification_method: Some(ReferenceOrOwned::Reference(method.to_owned().into_iri())),
		..Default::default()
	};

	suite
		.sign_with(
			SignatureEnvironment {
				json_ld_loader: context::loader(),
				eip712_loader: (),
			},
			credential,
			resolver,
			signer,
			proof_options,
			signature_options,
		)
		.await
}
