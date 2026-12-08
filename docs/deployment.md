# Deployment

> [!WARNING]
> This repository is a demonstration. It gives you the pieces of a deployment: a library, a reissuer, a web app and their container images. It is not a hardened product. Access control, rate limits, key management, TLS and monitoring are not in its scope. Each deployment must supply them. This page lists what to supply and gives one example.

For a local run, see the [quick start](../README.md#quick-start).

## The pieces

| Service | Image | Listens on | Who reaches it |
|---|---|---|---|
| Reissuer | `Dockerfile` at the repository root | 3000 (OpenID4VCI) | Wallets, over HTTPS |
| | | 3001 (offer API) | **The app only** |
| App | `app/Dockerfile` | 4000 | Browsers, over HTTPS |
| Valkey (optional) | `valkey/valkey` | 6379 | The reissuer only |

Both images run as a non-root user. The health checks are `GET /health` on ports 3000 and 3001 of the reissuer, and `GET /healthz` on the app. All variables are in [Configuration](server.md#configuration).

## What no configuration can fix

Read these limits before you decide to deploy.

- **Anyone with a copy of a badge can reissue it.** The reissuer verifies the badge, not the person who submits it. If Alice sends her badge to Bob, Bob can claim it in his own wallet. See [Security model](library.md#security-model).
- **A reissued badge cannot be revoked.** It has no status list. If the issuer key leaks, an attacker can sign badges that verifiers cannot tell apart from real ones. The only recovery is a new key, and a message to every verifier that the old issuer DID is no longer trusted. See [If the issuer key leaks](#if-the-issuer-key-leaks).
- **A revoked badge can be reissued.** If the reissuer cannot fetch the status list of a badge, it reissues the badge anyway. The fetch fails when the host is down, slow, sends more than 1 MB, or answers with a redirect, which the reissuer does not follow. The app shows the warning only to the submitter. A revocation of the original badge never reaches the reissued badge.
- **The offer has no transaction code.** Anyone who sees the QR code within its 10 minutes can claim the badge.
- **A wallet cannot retry a step.** The token request consumes the pre-authorized code, and the credential request consumes the access token. If a response does not reach the wallet, or the badge fails to verify again for a temporary cause such as a `did:web` timeout, the submitter must submit the badge again.

## Best practices

Each deployment is responsible for these items. The repository does not do them for you.

### Network

- Expose port 3000 of the reissuer and port 4000 of the app only through a reverse proxy with TLS.
- Keep port 3001 on a private network. The offer API has no authentication. Do not route it through the proxy.
- Keep Valkey on a private network. Do not publish its port.

### Access to the app

The app has no login. Choose one of these, and enforce it at the reverse proxy:

- **Single sign-on.** For example, nginx [`auth_request`](https://nginx.org/en/docs/http/ngx_http_auth_request_module.html) with [oauth2-proxy](https://oauth2-proxy.github.io/oauth2-proxy/) in front of your identity provider. Use this when only known people may reissue badges.
- **IP allowlist.** nginx `allow` and `deny` rules. Use this for an instance inside an organization's network.
- **Basic authentication.** nginx `auth_basic`. Use this only for a short test with a few known people.
- **No access control.** The instance is open. Accept this only if the risk in [What no configuration can fix](#what-no-configuration-can-fix) is acceptable for your badges.

Do not put access control on port 3000. Wallets must reach it without a login.

### TLS and the reverse proxy

- Use TLS 1.2 or later, with certificates from a trusted CA. Wallets reject self-signed certificates.
- Send `Strict-Transport-Security` from the proxy. The app sends its other security headers itself.
- Limit the request rate. The reissuer and the app have no rate limits, and `/token` and `/nonce` need no authentication.
- Limit the request body size. A wallet request is a few kilobytes. A badge submission is at most 512 KB (the app's `BODY_SIZE_LIMIT`).

### The issuer key

The issuer key is the most important secret. Protect it as a signing key.

- Supply the key from a secret manager, mounted as a file at `KEY_FILE`. Do not put the key in an environment variable: environment variables show in `docker inspect`, in `/proc`, and in crash reports.
- The file must be readable only by the reissuer. A key that the reissuer creates gets mode `0600`.
- Keep an encrypted backup. Without the key, new badges get a new issuer DID.
- After each deploy, compare the issuer DID in the log line `issuer ready` with the expected DID. If the secret mount fails, the reissuer creates a **new** key and starts without an error.
- Give every replica the same key.

### The trust list

- Set `TRUSTED_ISSUERS`. Without it, the reissuer accepts badges from any issuer, and it resolves `did:web` hosts that the submitter chooses. A verification stops after 30 seconds, but a `did:web` response has no size limit.
- A `did:web` issuer is only as trustworthy as its web host and its DNS. Prefer issuers that you can confirm through a second channel.
- Decide who may change the list, and review it.

### The store

- For more than one replica, or to keep offers across a restart, set `STORE_URL` to a shared Valkey or Redis 6.2 or later.
- Turn on authentication: `requirepass` or an ACL user, and put the credentials in `STORE_URL`.
- Use `rediss://` (TLS) when Valkey is not on the same host.
- The store holds badges, codes and tokens for up to 10 minutes. Treat it as personal data.

### Outbound traffic

The reissuer fetches HTTPS URLs that come from badges: status lists and `did:web` documents. It does not fetch plain HTTP, so cloud metadata endpoints are out of reach. Internal HTTPS services are still reachable.

- Block outbound traffic from the reissuer to private address ranges (RFC 1918 and link-local) at the network level.

### Containers

- Run with a read-only root file system. The reissuer writes only to `/data`, and the app writes only to `/tmp`.
- Drop all Linux capabilities, and set `no-new-privileges`.
- Set a memory limit. The in-memory store has no size limit.
- Pin images by digest, and rebuild them for security updates. Check the dependencies with `cargo audit` and `yarn npm audit`.

### Logs and privacy

- The reissuer logs issuer DIDs, holder DIDs and rejection reasons. It does not log badge contents or tokens. `RUST_LOG=debug` logs more: do not use it in production.
- Holder DIDs identify a wallet. Set a retention period for the logs.

### Monitoring

- Watch the health checks.
- Watch for sudden increases of `badge rejected` and `credential rejected` in the logs.
- Watch for `Unreachable` in the `status_warnings` field of `badge verified, offer created`. Each one is a badge reissued without a status check.
- Alert when the issuer DID in `issuer ready` changes.

## Example: one host with Docker Compose and nginx

[`examples/deployment/`](../examples/deployment/) runs everything on one host:

| File | Content |
|---|---|
| [`docker-compose.yaml`](../examples/deployment/docker-compose.yaml) | The reissuer, the app, Valkey with a password, and nginx. Container hardening and memory limits. |
| [`nginx.conf`](../examples/deployment/nginx.conf) | TLS, HSTS, an HTTP to HTTPS redirect, a rate limit and a body size limit for each hostname. |
| [`.env.example`](../examples/deployment/.env.example) | `VALKEY_PASSWORD`. |

It shows the network layout, the rate limits, Valkey authentication and the container settings. It does not supply certificates, access control or a secret manager: supply them for your environment.

nginx routes two hostnames:

- `issuer.example.org` for wallets, to the reissuer on port 3000. This is `PUBLIC_URL`.
- `app.example.org` for browsers, to the app on port 4000. This is `ORIGIN`.

Only nginx publishes ports. Port 3001 is not in `nginx.conf`, so it stays on the Compose network.

To use it:

1. Replace the `example.org` hostnames in `docker-compose.yaml` and `nginx.conf`, and set `TRUSTED_ISSUERS`.
2. Copy `.env.example` to `.env`, set `VALKEY_PASSWORD`, and run `chmod 600 .env`.
3. Put the certificates from your CA in `certs/<hostname>/fullchain.pem` and `certs/<hostname>/privkey.pem`. Git ignores this directory. Renewal is not part of the example.
4. Point the DNS records of both hostnames to the host, and open ports 80 and 443.
5. In `examples/deployment`, run `docker compose up -d`.

Notes on the settings:

- The rate limits are per client IP. Behind another load balancer, set `real_ip_header` in `nginx.conf`, or every request counts as the same client.
- `--save ""` turns off Valkey snapshots. Codes and tokens live for minutes, so a restart loses only open offers.
- `--requirepass` on the command line shows in `docker inspect`. With a secret manager, use a Valkey ACL file instead.

`docker compose config` and `nginx -t` accept these files, and both images start with these container settings. The complete example was not tested on a public host.

## After the deploy

Check each of these:

1. `https://issuer.example.org/.well-known/openid-credential-issuer` returns the issuer metadata, and its `credential_issuer` is `PUBLIC_URL`.
2. `https://issuer.example.org/offers/x` does **not** answer from the offer API.
3. The issuer DID in the log line `issuer ready` is the expected DID.
4. Many quick `POST` requests to `https://issuer.example.org/nonce` get HTTP 429.
5. The app asks for the access control that you chose.

## If the issuer key leaks

Reissued badges cannot be revoked, so act quickly:

1. Stop the reissuer.
2. Tell the verifiers that accept your issuer DID to stop trusting it.
3. Supply a new key at `KEY_FILE`, and start the reissuer. Record the new issuer DID.
4. Give the new issuer DID to the verifiers.
5. Ask holders to reissue their badges with the new instance.

Badges signed with the old key still verify cryptographically, because a `did:key` DID contains its public key. Only the verifiers' trust decision can exclude them.
