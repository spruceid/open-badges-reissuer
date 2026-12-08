# Contributing

## Requirements

- To run the stack: Docker with Compose 2.22 or later.
- To work on the Rust code: a stable Rust toolchain that supports edition 2024 (Rust 1.85 or later). The Docker image uses Rust 1.99.
- To work on the app: Node.js 24 with Corepack. Corepack installs the Yarn version that `app/package.json` declares.

## Run locally

### With Docker

```sh
docker compose up
```

Open <http://localhost:4000>. Compose also starts a cloudflared quick tunnel, so a wallet on a phone can reach the reissuer. See the [quick start](README.md#quick-start).

To edit the app with hot reload:

```sh
docker compose -f docker-compose.yaml -f docker-compose.dev.yaml up --watch
```

Edits under `app/src` and `app/static` reach the browser without a reload. A change to `package.json`, `yarn.lock`, `vite.config.ts` or `svelte.config.js` rebuilds the app image.

To set the variables in [Configuration](docs/server.md#configuration), copy `.env.example` to `.env`. Compose reads `.env` automatically.

### Without Docker

Terminal 1, the reissuer:

```sh
cargo run -p open-badges-reissuer-server
```

The server creates `issuer-key.json` in the current directory on the first start. Git ignores this file. Without `PUBLIC_URL`, the issuer URL is `http://localhost:3000`, which a wallet on a phone cannot reach.

Terminal 2, the app:

```sh
cd app
corepack enable
yarn install
REISSUER_URL=http://localhost:3001 yarn dev
```

Vite prints the app URL, by default <http://localhost:5173>.

To use a wallet on a phone, the reissuer needs a public HTTPS URL. [Install cloudflared](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/), then, in terminal 3:

```sh
cloudflared tunnel --url http://localhost:3000
```

cloudflared prints a `https://<name>.trycloudflare.com` URL. Restart the reissuer with it:

```sh
PUBLIC_URL=https://<name>.trycloudflare.com cargo run -p open-badges-reissuer-server
```

The URL changes each time cloudflared starts.

## Checks

Run these before you open a pull request. All must pass.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

```sh
cd app
yarn format:check
yarn check
yarn build
```

The tests need no network. `server/tests/flow.rs` runs the full OpenID4VCI claim flow in process.

## Pull requests

Describe the problem and the solution. Link the issue when there is one. For a change to the app, add a screenshot.
