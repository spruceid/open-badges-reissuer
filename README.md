# Open Badges Reissuer

> **About this repository**
>
> This repository is a deliverable from SpruceID's work with the Workforce Transformation Lab at Northeastern University on the Digital Credential Pilot Program. It contains a translation layer that reissues Open Badges credentials as Open Badges 3.0 (OB3) Verifiable Credentials. It is a reference implementation for that engagement, not a maintained product. SpruceID does not plan further development, and the repository is archived, so we cannot accept issues or pull requests. For questions about this work, [contact SpruceID](https://spruceid.com/contact-us). You can fork the code and adapt it under the terms of the license.
>
> **Disclaimer.** This software is a demonstration. It is not hardened for production use. It is provided "as is", without warranty of any kind, as stated in the Apache-2.0 license. Do not use it to issue or verify real credentials without your own security review and a trust policy that you configure.

Verify an Open Badges 3.0 credential from any platform, and issue it again under your own issuer key, bound to the holder's wallet.

The input is an Open Badges 3.0 credential, VCDM 1.1 or 2.0, bare or inside a presentation. The output is a VCDM 2.0 credential signed by your issuer key with an `ecdsa-rdfc-2019` + `ecdsa-sd-2023` proof set. The achievement data is preserved.

| Part | Path | What it is |
|---|---|---|
| Library | `src/` | A Rust crate that verifies and reissues a badge. It does no I/O. |
| Server | `server/` | A reissuer that gives the badge to a wallet over OpenID4VCI 1.0. |
| App | `app/` | A SvelteKit web app: paste a badge, then claim it with a wallet. |

## Quick start

Requirements: Docker with Compose 2.22 or later.

```sh
git clone https://github.com/spruceid/open-badges-reissuer
cd open-badges-reissuer
docker compose up
```

1. Open <http://localhost:4000>.
2. Paste a signed Open Badges 3.0 credential, or upload a file. To try the flow without one, use [`examples/badge.json`](examples/badge.json).
3. Scan the QR code with an OpenID4VCI-compatible wallet. On a phone, open the offer link instead.

A phone wallet must reach the reissuer over HTTPS, so `docker compose up` also starts a [cloudflared quick tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/do-more-with-tunnels/trycloudflare/). It needs no account.

- The reissuer uses the tunnel URL as its public URL. To see it: `docker compose logs reissuer | grep listening`.
- The URL changes on each start. Offers from an earlier start stop working.
- While the tunnel runs, anyone with the URL can reach port 3000.
- To run without the tunnel, for a wallet on the same computer: `PUBLIC_URL=http://localhost:3000 docker compose up app reissuer`.

> [!CAUTION]
> With no configuration, the reissuer accepts badges from any issuer. This is for tests only. Before other people use an instance, read [Deployment](docs/deployment.md).

### Demo video

https://github.com/user-attachments/assets/d82221da-87d3-4162-8c16-c69c3c6fb229



## Use the library

```rust
let trusted = SubmittedOpenBadge::parse(&pasted)?
    .verify(did_resolver, |did| trust_list.contains(did), &status_fetcher)
    .await?;

let (badge, source) = trusted.into_parts();
let credential = badge.reissue(
    ReissuanceIssuer { id: &issuer_did, name: "Example University" },
    Some(&holder_did),
    ReissueOptions { source: Some(source) },
)?;
let signed = sign(credential, &verification_method, &vm_resolver, &signer).await?;
```

To run a complete example with no network and no configuration:

```sh
cargo run --example reissue
```

## Documentation

- [Library](docs/library.md): the pipeline, integration, what the reissue changes, the security model and revocation status.
- [Server and app](docs/server.md): the architecture, configuration, trust policy, protocol, storage and limits.
- [Deployment](docs/deployment.md): what a deployment must supply, best practices and an example. This repository is a demonstration, not a hardened product.
- [Contributing](CONTRIBUTING.md): run locally with or without Docker, hot reload and checks.

## License

Apache-2.0. Some files have other licenses: the Open Badges context files in `src/contexts/` belong to 1EdTech, and the icons in `app/src/lib/icons/` belong to Google. See [NOTICE](NOTICE).
