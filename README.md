# viiiv editor

| Path | Contents |
| --- | --- |
| [`apps/desktop/`](apps/desktop/) | Tauri and React client |
| [`apps/mobile/`](apps/mobile/) | Expo client |
| [`packages/ui-tree/`](packages/ui-tree/) | UI tree and slots shared by the clients |
| [`packages/client/`](packages/client/) | Row and selection stores shared by the clients |
| [`packages/remote/`](packages/remote/) | Encrypted connection of the mobile client to the Host |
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

`cargo run -p viiiv-remote --example host -- ws://127.0.0.1:8787 <data-dir> 50000` is a Host without a window. `pnpm --filter @viiiv/relay test:e2e` tests the Host, the Relay and the mobile client together.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
