# Server and app

`server/` is a complete reissuer built on the [library](library.md), and `app/` is its web app. A tester pastes a badge in the app, the reissuer verifies it, and the app shows a QR code. The tester scans the code with a wallet, and the wallet receives the badge reissued under the server's key, bound to the wallet's key.

## Architecture

```text
browser ──▶ app :4000 ──▶ reissuer :3001   offer API: create an offer, read its state
wallet  ──▶ HTTPS ──────▶ reissuer :3000   OpenID4VCI: metadata, token, nonce, credential
```

The reissuer has two listeners:

- Port 3000 is public. It serves only OpenID4VCI and `GET /health`.
- Port 3001 serves the offer API to the app: `GET /config`, `POST /offers`, `GET /offers/{id}` and `GET /health`. **The offer API has no authentication. Do not expose port 3001.**

The app is a SvelteKit server. The browser calls only the app, and the app calls the offer API from its server routes. The app serves `GET /healthz`.

A wallet on a phone must reach port 3000 over HTTPS. For local runs, `docker-compose.yaml` starts a [cloudflared quick tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/do-more-with-tunnels/trycloudflare/), and the reissuer reads the tunnel hostname from the tunnel's metrics endpoint. For a deployment, see [Deployment](deployment.md).

## Configuration

### Reissuer

| Variable | Default | Purpose |
|---|---|---|
| `PUBLIC_URL` | see below | The HTTPS URL that wallets reach, with no trailing path. It is the OpenID4VCI Credential Issuer Identifier, so it must not change while offers are open. |
| `TRUSTED_ISSUERS` | none | Comma-separated issuer DIDs to accept. When it is set, the app cannot change the list. See [Trust policy](#trust-policy). |
| `ISSUER_NAME` | `Open Badges Reissuer` | The `issuer.name` of reissued badges. |
| `KEY_FILE` | `issuer-key.json`; `/data/issuer-key.json` in the Docker image | The issuer key, a P-256 private JWK. The server creates it on the first start, and refuses to start with any other key type. |
| `STORE_URL` | in memory | A `redis://` URL of Valkey or Redis 6.2+. See [Storage](#storage). |
| `PORT` | `3000` | The OpenID4VCI listener. |
| `INTERNAL_PORT` | `3001` | The offer API listener. |
| `TUNNEL_METRICS_URL` | none | The metrics URL of a cloudflared quick tunnel. Used only when `PUBLIC_URL` is not set. |
| `RUST_LOG` | `info` | The log filter, for example `debug` or `info,oid4vci=debug`. |

The public URL comes from the first of these that is set:

1. `PUBLIC_URL`.
2. The hostname that the tunnel at `TUNNEL_METRICS_URL` reports. The server waits up to 30 seconds for it, then stops with an error.
3. `http://localhost:$PORT`. A wallet on another device cannot reach this URL, and the server logs a warning.

An empty variable counts as not set.

### App

| Variable | Default | Purpose |
|---|---|---|
| `REISSUER_URL` | none, required | The URL of the offer API, for example `http://reissuer:3001`. The app does not start without it. |
| `PORT` | `4000` in the Docker image | The app listener. |
| `ORIGIN` | none | The public URL of the app, for example `https://reissuer.example.org`. Set it when the app runs behind a proxy. |
| `BODY_SIZE_LIMIT` | `512K` | The largest request body. A badge larger than this limit fails with HTTP 413. |

`PORT`, `ORIGIN` and `BODY_SIZE_LIMIT` come from [`@sveltejs/adapter-node`](https://svelte.dev/docs/kit/adapter-node#Environment-variables), which documents the other variables it reads.

## Trust policy

The reissuer accepts a badge only from a trusted issuer. The trusted issuers come from one of two places:

1. The operator sets `TRUSTED_ISSUERS`. This list applies to all submissions, and the app shows it as read-only.
2. Without `TRUSTED_ISSUERS`, the tester sets the list in the app. The browser keeps the list and sends it with each badge.

An empty list accepts a badge from any issuer. The reissuer still verifies the proof and the issuer key, and the app shows a warning. Anyone can create a DID and sign a badge with it, so this mode is for tests only.

> [!CAUTION]
> With an empty list, the reissuer resolves the issuer DID of any badge before it verifies the proof. A `did:web` DID makes the reissuer send an HTTPS request to a host that the submitter chooses. On a public instance, set `TRUSTED_ISSUERS`.

The issuer DID is the `did:key` of `KEY_FILE`. The key is kept in the `data` volume. If you remove the volume, the issuer DID changes.

## Protocol

OpenID4VCI 1.0, pre-authorized code flow, through [`oid4vci-rs`](https://github.com/spruceid/oid4vci-rs):

```text
app     ── POST /offers ───────▶ verify the badge; store it under a pre-authorized code
                                 ◀── offer id and credential offer URI, shown as a QR code
app     ── GET  /offers/{id} ──▶ offered → scanned → issued | failed | expired   (every 2 s)
wallet  ── GET  /.well-known/openid-credential-issuer
wallet  ── POST /token ────────▶ code → access token        (the code works once)
wallet  ── POST /nonce ────────▶ c_nonce                    (the nonce works once)
wallet  ── POST /credential ───▶ JWT proof (holder key, c_nonce, optional iss) + access token
                                 verify the badge again, reissue to the holder's did:jwk, sign
```

Token access is anonymous: the server does not identify or bind a client. It accepts any `iss` in the proof, or none. The server verifies the proof signature, `aud` and `c_nonce`.

The credential is `ldp_vc` with `ecdsa-rdfc-2019` + `ecdsa-sd-2023` proofs. The server verifies the badge again at claim time, because its status can change between the scan and the claim. If the server cannot fetch the status list, at submission or at claim, it still reissues the badge. The app shows the reason to the tester, and the server logs it. See [What no configuration can fix](deployment.md#what-no-configuration-can-fix). Holder `kid` values resolve only for `did:key` and `did:jwk`, with no network requests.

## Storage

Codes, access tokens and nonces are short-lived and single-use. The store has three operations: `put` with a TTL, `get`, and `take` (an atomic get-and-delete). `/credential` reads the access token with `get` before it checks the proof, and consumes it with `take` after the nonce check. A wallet that gets `invalid_nonce` can then retry with the same token. The in-memory store is the default and serves one process. To keep offers across restarts or to run more than one replica, use Valkey:

```sh
STORE_URL=redis://valkey:6379 docker compose --profile valkey up
```

The app shows the progress of an offer from a `state:` key. Each state has the TTL of the code or token it describes, so a missing key means the offer expired. The state is not a secret: the offer id that reads it is a separate random value, not the pre-authorized code.

To add another backend, implement the `Store` trait in `server/src/store.rs`. `take` must be atomic. Otherwise two concurrent requests can both use one code.
