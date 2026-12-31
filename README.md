# viiiv editor

| Path | Contents |
| --- | --- |
| [`apps/desktop/`](apps/desktop/) | Tauri and React client |
| [`apps/mobile/`](apps/mobile/) | Expo client |
| [`packages/ui-tree/`](packages/ui-tree/) | UI tree and slots shared by the clients |
| [`packages/i18n/`](packages/i18n/) | Texts of the clients in every language |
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
cargo run -p viiiv-cli -- help
```

To pair the mobile client on this PC, start the Relay and set `ws://127.0.0.1:8787` in the desktop client:

```sh
pnpm --filter @viiiv/relay dev
```

`cargo run -p viiiv-remote --example host -- ws://127.0.0.1:8787 <data-dir> 50000` is a Host without a window. `offer` on its input makes a pairing code, and `help` lists the rest. `pnpm --filter @viiiv/relay test:e2e` tests the Host, the Relay and the mobile client together.

## Script files

`scripts/<name>/script.jsonl` holds the rows in their order, and `<namespace>.jsonl` next to it holds what a plugin knows about them. Other programs may change both, also while the app has the Script open. Read the file just before you write it, and replace it as a whole:

- Keep the first line as it is. `ver` tells which version you have changed, and the app merges by it
- Give a new row the `nextId` of the first line, and the next numbers to those after it. The app may change them if they are taken
- Leave `journal.jsonl`, `lock` and `*.pack.*` alone

```json
{"format":1,"ver":3,"nextId":3,"sum":"0123456789abcdef"}
{"id":1,"kind":"section","text":"Opening"}
{"id":2,"kind":"line","text":"Hello","time":{"startMs":0,"endMs":900}}
```

Edits reach the files about 30 seconds after the last one. If both have changed the same value, the one in the app stays, and your file is kept in `conflicts/` of the Script.

## Script text

"Edit as text" in the app and `viiiv text` show a whole Script as one text. Change it and apply it: either all of it becomes the Script, or nothing changes and every wrong line is told.

```text
# Opening
Speaker A: Hello
| and good morning
Nobody in particular says this

# The second scene
: 10:30 is the time
@speaker-3: Bye
```

| Line | Meaning |
| --- | --- |
| `# text` | A section. The space is needed |
| `name: text` | A line of the speaker with this name, in any language that the name has |
| `text` | A line without a speaker |
| `: text` | The same. It is needed if the text has a colon in its first line, begins with `#` or <code>&#124;</code>, or is empty |
| <code>&#124; text</code> | The next line of the text right above, without an empty line between them |
| `@id: text` | A line of the speaker with this ID, for names that several have or that have a colon. An unusual ID is a JSON string: `@"a:b": text` |

- The first colon ends the name, `:` or `：`. One space after a mark does not count, and everything after it does
- Empty lines mean nothing
- Speakers must be in the Script already
- Rows that are still there keep their ID, time, voice and whatever else plugins know, also if their text, speaker or place has changed. A row that is recognized by nothing is a new one, and so is a line that becomes a section or the other way round
- One undo takes all of it back
- It is refused if somebody has changed rows or speakers since the text was made. Other settings may change meanwhile, and stay
- A text has up to 16 MiB and 100,000 rows. From another device it has up to about 1 MB

## Command line

`viiiv` does without a window what the app does with a Script: rows, speakers, plugins, checks, voices and exports. `viiiv help` lists the commands.

```sh
viiiv create episode-1
viiiv add episode-1 "Hello" "World"
viiiv rows episode-1 --search Hello --json
viiiv edit episode-1 1 "Good morning" --base 2
viiiv text episode-1 > episode-1.txt
viiiv apply episode-1 episode-1.txt --dry-run
viiiv export episode-1 viiiv.subtitle
```

- It works on the data of the app, or on the folder in `--data` or `VIIIV_DATA_DIR`. `--project` takes the name or the ID of a Project
- While the app runs, the app does the work, so its windows show the change at once. Otherwise the command does it alone, and other commands and the app wait for it
- `--json` prints one line of JSON. A failure is `{"error","reason"}` on the standard error, with `lines` if lines of a text are wrong
- `apply` reads a [text](#script-text) from a file, or from the standard input for `-`. It refuses a text without rows, unless `--allow-empty` says that all rows shall go
- With `--base <ver>`, taken from the answer of `rows` or `text`, an edit fails if somebody has changed the same value since
- What a plugin is allowed to do is decided in the app, and so is installing one, and renaming or deleting a Script

| Exit code | Meaning |
| --- | --- |
| 0 | Done |
| 1 | Failed |
| 2 | Wrong usage |
| 3 | The Project, Script or row does not exist |
| 4 | Somebody else has changed it |
| 5 | Another program uses the data |

## Relay

`pnpm --filter @viiiv/relay run deploy` puts the Relay on your Cloudflare account with [`cf`](https://developers.cloudflare.com/cf/). These variables are read when it is built. Without `AUTH_JWKS_URL` it is not deployed, unless `RELAY_OPEN=1` lets everybody who knows its address use it:

| Variable | Contents |
| --- | --- |
| `AUTH_JWKS_URL` | JWKS with the Ed25519 keys that sign the tokens. Lets in only Hosts with an account |
| `AUTH_ISSUER`, `AUTH_AUDIENCE` | Expected `iss` and `aud`. Required with `AUTH_JWKS_URL` |
| `RELAY_DOMAIN` | [Custom domain](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/) in a zone of your account. Turns `workers.dev` off. Optional |

`pnpm --filter @viiiv/relay run deploy --mode official` ignores them and deploys the official Relay, whose values are in [`cloudflare.config.ts`](relay/cloudflare.config.ts). A deployed Relay turns away an IP address (a /48 network of IPv6) that connects more than about 120 times in a minute.

A Host gets a token for the Relay from the sign-in server, with `resource=https://relay.viiiv.inurun.work` ([RFC 8707](https://www.rfc-editor.org/rfc/rfc8707)). It offers the token as the WebSocket subprotocol `viiiv.jwt.<token>` next to `viiiv.relay.v1`, and only to the official Relay. The address of another Relay is set in the desktop client and needs no account.

## Account

People sign in at `https://auth.viiiv.inurun.work` in the browser of the system, with OAuth 2.1 and PKCE. The Host holds the verifier and the tokens. The browser goes back to one of these:

| Client | `client_id` | Redirect URI |
| --- | --- | --- |
| Desktop | `viiiv-desktop` | `http://127.0.0.1:<port>/callback`, where the Host listens |
| Mobile | `viiiv-mobile` | `work.inurun.viiiv:/oauth/callback`, which the app hands to the Host. Expo Go on Android does not get it, so use a development build or paste the URL |

Debug builds of the desktop client read `VIIIV_AUTH_URL`, `VIIIV_API_URL` and `VIIIV_RELAY_URL` to try other servers than the official ones. Set `EXPO_PUBLIC_VIIIV_AUTH_URL` to the same sign-in server for `expo start`, since the mobile client opens no other one.

## Releases

The app reads three assets of the latest release on GitHub. Without them, everything except the store and the updates works.

| Asset | Contents |
| --- | --- |
| `plugins.json` | Catalog: `{ "format": 1, "plugins": [{ "id", "version", "tier", "name", "description", "category", "surfaces", "url", "sha256" }] }`. `category` is `speakers`, `visuals`, `writing`, `export` or `other`. `surfaces` must be those of the manifest, and the store shows them before anything is downloaded. Both may be missing. `url` is the packed `.wasm`, absolute or relative to the catalog |
| `plugins.json.sig` | Signature of `plugins.json`, and so of the SHA-256 of every plugin in it. An app refuses a catalog without a valid one |
| `latest.json` | [Manifest of the Tauri updater](https://v2.tauri.app/plugin/updater/#static-json-file) |

The private keys never go into this repository. Until the public ones are set, the store shows only the plugins that come with the app, and the app does not look for updates.

### Catalog key

1. `pnpm --filter @viiiv/desktop tauri signer generate -w <file outside the repository>` makes the key. Take another one than for the app updates
2. Put the public key into `OFFICIAL_CATALOG_KEY` in [`catalog.rs`](crates/viiiv-plugin-host/src/catalog.rs)
3. For each release, put `plugins.json` and every `.wasm` that it names into one folder, and sign it:

```sh
VIIIV_CATALOG_PRIVATE_KEY="$(cat <file>)" VIIIV_CATALOG_PRIVATE_KEY_PASSWORD=... viiiv plugin sign <folder>
```

It writes `plugins.json.sig` only if every plugin is what the catalog says and an app with the public key would take it. Upload the whole folder at once.

### App update key

App updates stay off until `plugins.updater.pubkey` in [`tauri.conf.json`](apps/desktop/src-tauri/tauri.conf.json) is set. A release with updates also needs `bundle.createUpdaterArtifacts`, which stays off until the key exists.

Debug builds of the desktop client read `VIIIV_CATALOG_URL`, `VIIIV_CATALOG_PUBKEY`, `VIIIV_UPDATE_URL` and `VIIIV_UPDATE_PUBKEY` to try other sources, such as `http://127.0.0.1:8000/plugins.json`. Plugins are sideloaded from `http` on this PC only while the catalog is there too.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
