# Library

The `open-badges-reissuer` crate verifies an Open Badges 3.0 credential and reissues it as a W3C VCDM 2.0 credential signed by your issuer key. The crate does no I/O: you supply DID resolution, the trust list, the status list fetcher and the signer.

## Pipeline

```text
SubmittedOpenBadge::parse      structure only: badge type, achievement subject
        │
        ├── verify (optional)  issuer binding → trust → proof → status
        │         └─▶ TrustedOpenBadge ──into_parts──▶ (SubmittedOpenBadge, Source)
        ▼
SubmittedOpenBadge::reissue    unsigned VCDM 2.0 credential under the new issuer
        ▼
sign                           ecdsa-rdfc-2019 + ecdsa-sd-2023
```

```rust
let trusted = SubmittedOpenBadge::parse(&pasted)?
    .verify(did_resolver, |did| trust_list.contains(did), &status_fetcher)
    .await?;

for warning in trusted.status_warnings() {
    // Decide: accept, log, or reject. See "Status".
}

let (badge, source) = trusted.into_parts();
let credential = badge.reissue(
    ReissuanceIssuer { id: &issuer_did, name: "Example University" },
    Some(&holder_did),
    ReissueOptions { source: Some(source) },
)?;
let signed = sign(credential, &verification_method, &vm_resolver, &signer).await?;
```

`ssi` types appear in the public API. Use the re-exported `open_badges_reissuer::ssi` to get the same version.

For a complete program that runs with no network and no configuration:

```sh
cargo run --example reissue
```

The `ecdsa-sd-2023` proof in the output is a base proof. A base proof is for the holder, who derives a disclosure proof from it. A verifier cannot verify a base proof. To verify the output, remove the `ecdsa-sd-2023` proof from the proof set first.

## Integration

The crate does no I/O. You supply four parts:

| Part | Type | Typical choice |
|---|---|---|
| DID resolution | `impl ssi::dids::DIDResolver` | `ssi::dids::DIDKey` when your trusted issuers use `did:key`. This resolver makes no network requests. `ssi::dids::AnyDidMethod::default()` also resolves `did:web`, `did:ion`, `did:tz` and others, and these make network requests. |
| Trust list | `impl Fn(&DID) -> bool` | A set of issuer DIDs from your configuration. |
| Status lists | `impl StatusListFetcher` | Your HTTP client. See below. |
| Signing key | `impl ssi::verification_methods::Signer<AnyMethod>` | A KMS or HSM signer. `SingleSecretSigner` for a local JWK. |

### Status list fetcher

The status list URL comes from the badge. `verify` fetches it only after the badge proof and the issuer trust check pass. Your fetcher still sets the network policy:

```rust,ignore
struct HttpFetcher(reqwest::Client);

impl StatusListFetcher for HttpFetcher {
    type Error = reqwest::Error;

    async fn fetch(&self, url: &str) -> Result<Vec<u8>, Self::Error> {
        let response = self.0.get(url).send().await?.error_for_status()?;
        // Read the body with a size limit before you collect it.
        Ok(response.bytes().await?.to_vec())
    }
}

let client = reqwest::Client::builder()
    .https_only(true)
    .redirect(reqwest::redirect::Policy::none())
    .timeout(Duration::from_secs(10))
    .build()?;
```

A fetcher error becomes `StatusWarning::Unreachable`. It does not become a `verify` error. Read the caution in [Status](#status) before you accept that warning.

### Signing key

The verification method you give to `sign` must belong to the DID you give as `ReissuanceIssuer::id`. `verify` rejects any other binding, so a credential signed with a key of another DID fails when it is verified later.

### JSON-LD contexts

`open_badges_reissuer::context::loader()` loads every context offline: the W3C and proof-suite contexts that `ssi` bundles, plus Open Badges 3.0.1, 3.0.2 and 3.0.3. A badge that references any other context fails. Give the same loader to the verifiers of your reissued credentials.

## What the reissue changes

| Member | Result |
|---|---|
| `@context` | VCDM 2.0 + Open Badges `context-3.0.3.json` |
| `id` | new `urn:uuid` |
| `issuer` | your issuer `Profile` |
| `validFrom` | the reissue time |
| `validUntil` | the original value, or `expirationDate`, or absent |
| `credentialSubject.id` | the holder DID, when you give one |
| `credentialSubject.source` | the original issuer, when you give a `Source`. An existing `source` is kept. |
| `proof`, `credentialStatus`, `refreshService` | removed |
| `achievement.criteria.type` | removed. `ecdsa-sd-2023` in `ssi` does not sign it. |
| everything else | unchanged |

The removals and replacements are not options. A signed credential that kept them would carry a proof that fails, a false issuer, or the revocation list of another issuer.

## Security model

`verify` is optional. Without it, the crate signs whatever the submitter sends, under your key. The reissued credential then states your trust in content that nobody checked.

| Threat | Defense |
|---|---|
| A badge signed by any key names a trusted issuer DID | `verify` requires every proof to come from a verification method of the `issuer` DID. `ssi` does not check this. |
| A valid badge from an unknown issuer | The `trusted` predicate. A valid signature proves only that someone controls the DID. |
| A forged original issuer in `source` | Only `TrustedOpenBadge` creates a `Source`. Its field is private, so no other code can build one. |
| A revoked original | Bitstring Status List validation (W3C Bitstring Status List v1.0, §3.2), when the list can be fetched. See [Status](#status). |
| A compromised status host serves a list in which nothing is revoked | The list issuer must pass the same `trusted` predicate. |
| SSRF through the status list URL or a `did:web` DID | The trust check runs before DID resolution and before the status fetch. Your `DIDResolver` and `StatusListFetcher` still own the network policy. |

Limits:

- If the issuer uses `did:web` on the same host as its status list, a compromise of that host gives the attacker both. No check in this crate stops that.
- The issuer `name` in `source` is self-asserted. The proof binds the DID, not the name. Your trust list maps DIDs to names.
- The reissued credential has no binding to the person who submits the badge.

## Status

`verify` returns an error for a revoked or suspended badge. A check that cannot run gives a `StatusWarning`, and the badge is still trusted:

| Warning | Cause |
|---|---|
| `NoStatus` | The badge declares no status. |
| `UnsupportedEntryType` | For example `StatusList2021Entry`. |
| `UnsupportedListFormat` | The list is not a JSON credential, for example a JWT. |
| `Unreachable` | Your fetcher returned an error. |

**Caution:** the reissued credential carries no status of its own, so a revocation of the original after reissuance has no effect on it. If you accept `Unreachable`, you can also reissue an original that is already revoked.

## Dependencies

`ssi` is a git dependency pinned to `d7593b9` (spruceid/ssi#709, fixes for RDF canonicalization and for proof sets). That fix is not released, so this crate is not on crates.io. A workspace that also depends on `ssi` from crates.io must patch it to the same revision:

```toml
[patch.crates-io]
ssi = { git = "https://github.com/spruceid/ssi", rev = "d7593b9" }
```
