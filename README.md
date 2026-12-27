# viiiv editor

| Path | Contents |
| --- | --- |
| [`apps/desktop/`](apps/desktop/) | Tauri and React client |
| [`apps/mobile/`](apps/mobile/) | Expo client |
| [`packages/ui-tree/`](packages/ui-tree/) | UI tree and slots shared by the clients |
| [`packages/client/`](packages/client/) | Row and selection stores shared by the clients |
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

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
