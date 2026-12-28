# viiiv editor

| Path | Contents |
| --- | --- |
| [`apps/desktop/`](apps/desktop/) | Tauri and React client |
| [`apps/mobile/`](apps/mobile/) | Expo client |
| [`packages/ui-tree/`](packages/ui-tree/) | UI tree and slots shared by the clients |
| [`packages/client/`](packages/client/) | Row and selection stores shared by the clients |
| [`packages/remote/`](packages/remote/) | Encrypted connection of the mobile client, or of the desktop client on another PC, to the Host |
| [`relay/`](relay/) | Cloudflare Worker that passes encrypted frames |
| [`crates/`](crates/) | Rust workspace |
| [`wit/plugin.wit`](wit/plugin.wit) | Plugin contract |
| [`plugins/`](plugins/) | Built-in and official plugins |
| [`templates/plugin-rust/`](templates/plugin-rust/) | Starting point for a new plugin |
| [`spec/`](spec/README.md) | Quint models of storage and sync |
| [`docs/use-cases.md`](docs/use-cases.md) | Use cases that test the design |
| [`.agent/`](.agent/) | Design policy and glossary |

## Setup

```sh
mise install && pnpm install && lefthook install
```

## Run

```sh
pnpm --filter @viiiv/desktop tauri dev
pnpm --filter @viiiv/mobile start
cargo run -p viiiv-cli
```

To pair the mobile client on this PC, start the Relay and set `ws://127.0.0.1:8787` in the desktop client:

```sh
pnpm --filter @viiiv/relay dev
```

`cargo run -p viiiv-remote --example host -- ws://127.0.0.1:8787 <data-dir> 50000` is a Host without a window. `offer` on its input makes a pairing code, and `help` lists the rest. `pnpm --filter @viiiv/relay test:e2e` tests the Host, the Relay and the mobile client together.

## Relay

`pnpm --filter @viiiv/relay run deploy` puts the Relay on your Cloudflare account with [`cf`](https://developers.cloudflare.com/cf/). These variables are read when it is built. Without `AUTH_JWKS_URL` it is not deployed, unless `RELAY_OPEN=1` lets everybody who knows its address use it:

| Variable | Contents |
| --- | --- |
| `AUTH_JWKS_URL` | JWKS with the Ed25519 keys that sign the tokens. Lets in only Hosts with an account |
| `AUTH_ISSUER`, `AUTH_AUDIENCE` | Expected `iss` and `aud`. Required with `AUTH_JWKS_URL` |
| `RELAY_DOMAIN` | [Custom domain](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/) in a zone of your account. Turns `workers.dev` off. Optional |

`pnpm --filter @viiiv/relay run deploy --mode official` ignores them and deploys the official Relay, whose values are in [`cloudflare.config.ts`](relay/cloudflare.config.ts). A deployed Relay turns away an IP address (a /48 network of IPv6) that connects more than about 120 times in a minute.

A Host gets a token for the Relay from `POST /v1/auth/relay-token` of the cloud. It offers the token as the WebSocket subprotocol `viiiv.jwt.<token>` next to `viiiv.relay.v1`, and only to the official Relay. The address of another Relay is set in the desktop client and needs no account.

Debug builds of the desktop client read `VIIIV_API_URL` and `VIIIV_RELAY_URL` to try another cloud and official Relay.

## Releases

The app reads two assets of the latest release on GitHub. Without them, everything except the store and the updates works.

| Asset | Contents |
| --- | --- |
| `plugins.json` | Catalog: `{ "format": 1, "plugins": [{ "id", "version", "tier", "name", "description", "url", "sha256" }] }`. `url` is the packed `.wasm`, absolute or relative to the catalog |
| `latest.json` | [Manifest of the Tauri updater](https://v2.tauri.app/plugin/updater/#static-json-file) |

App updates stay off until `plugins.updater.pubkey` in [`tauri.conf.json`](apps/desktop/src-tauri/tauri.conf.json) is set. The private key never goes into this repository. A release with updates also needs `bundle.createUpdaterArtifacts`, which stays off until the key exists.

Debug builds of the desktop client read `VIIIV_CATALOG_URL`, `VIIIV_UPDATE_URL` and `VIIIV_UPDATE_PUBKEY` to try other sources, such as `http://127.0.0.1:8000/plugins.json`. Plugins are sideloaded from `http` on this PC only while the catalog is there too.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
