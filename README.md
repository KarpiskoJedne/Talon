# Talon

[![CI](https://github.com/KarpiskoJedne/Talon/actions/workflows/ci.yml/badge.svg)](https://github.com/KarpiskoJedne/Talon/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Source--Available%201.0-orange.svg)](LICENSE)

Talon is a multi-machine, high-performance Minecraft engine workspace written
primarily in Rust, with Ruby asset and control-plane tooling and a Node.js
protocol test harness.

> **Project status:** early development. The repository currently provides
> bounded Minecraft framing, handshake/status/login state handling for protocol
> 1.9+, a 1.20.4 (protocol 765) configuration and play join with network
> registry codecs and an initial chunk batch for a placeholder flat overworld,
> versioned `.talon` data packs, a headless world/game core with native chunk
> storage, and a local Unix-socket control protocol. Play packet handling for
> other protocol versions, dynamic chunk streaming or block updates, full
> gameplay simulation, and multi-machine coordination are not implemented yet.

> See [CHANGELOG.md](CHANGELOG.md) for release notes.

## Workspace layout

| Path | Purpose |
| --- | --- |
| `crates/talon-core/` | Shared IDs, protocol-number boundaries, module contracts, and configuration primitives |
| `crates/talon-data/` | Parser and registry access for v1 (`TALN`), v2 (`TAL2`), and v3 (`TAL3`) `.talon` data packs |
| `crates/talon-protocol/` | Minecraft Java protocol primitives, varints, framing/compression, handshake, status, login, 1.20.4 configuration/play packets, chunk encoding, and version eras |
| `crates/talon-net/` | Tokio TCP listener and per-connection session state for status, offline login, and the 1.20.4 configuration/play join with initial chunk batches |
| `crates/talon-world/` | Paletted chunk columns and checksummed, atomic Talon Native world storage |
| `crates/talon-game/` | Headless game runtime, module manager wiring, world blocks, placeholder flat world generation, entities, and deterministic ticks |
| `crates/talon-control/` | Unix-socket NDJSON control protocol v1 server |
| `crates/talon-server/` | `talon` server binary: loads the embedded 1.20.4 v3 data pack, generates and encodes the placeholder flat overworld, starts TCP and optional control sockets |
| `ruby/talon-pipeline/` | Offline-capable Ruby asset sync, `.talon` pack build, and validation pipeline |
| `ruby/talon-script/` | Ruby control-plane client and CLI for the local control socket |
| `node/talon-proto-lab/` | Node.js protocol driver, transparent framing tap, and oracle harness used for protocol tests |
| `spec/data-format/` | `.talon` v2 and v3 binary format specifications |
| `spec/control-protocol/` | Control protocol v1 specification |
| `data/protocol/` | Curated historical release/protocol provenance used by the Ruby pipeline |
| `talon-assets/` | Deployment profile notes; not consumed by the runtime yet |

## Current capabilities

- **Status and login sessions** — handshake, server-list ping/pong, compression
  negotiation, and offline-mode login success across protocol boundaries from
  1.9 (107) onward. With join data configured (as in the `talon` binary for
  1.20.4 / 765), accepted logins continue through the configuration state —
  feature flags, registry codec, tags, and finish configuration — into a play
  join with login, spawn position, view/time, teleport, keep-alives, and an
  initial `chunk_batch` of `map_chunk` payloads for the 289-chunk placeholder
  flat overworld around spawn (radius 8) with heightmaps, plains biome, and
  direct sky light. Other protocols are rejected in login with an explicit
  message. Entities, dynamic chunk updates, block updates, and other gameplay
  packets are not implemented yet.
- **Versioned data packs** — v1, v2, and v3 `.talon` loaders, generated module
  descriptors, network registry codecs in v3, and a Ruby pipeline with `sync`,
  `build`, `check`, and `compile` commands. The checked-in `v765.talon` v3
  fixture carries the offline 1.20.4 registry codec exported from the pinned
  `minecraft-data` package with a Talon block palette subset; `v779.talon` is a
  minimal v2 fixture and not full Minecraft registries.
- **World storage** — in-memory paletted chunk columns plus per-chunk atomic
  records with CRC32 validation and a world manifest.
- **Headless game core** — module defaults/overrides, dependency/conflict
  checks, world block edits, a placeholder flat overworld generator, entity
  spawning, and a small gravity/mob-movement tick.
- **Local control protocol v1** — request/response `hello`, atomic module
  `apply`, event `subscribe`, and server-pushed events over a Unix socket.
- **Protocol test harness** — Node.js status/login probes (including
  `--wait-chunks` verification of the spawn chunk batch), version resolution
  with explicit driver-gap reporting, and a transparent packet tap.

## Requirements

- **Rust:** stable toolchain with `rustfmt` and `clippy` (pinned in
  `rust-toolchain.toml`)
- **Ruby:** 4.0.7 with Bundler 4 for `ruby/talon-pipeline` and
  `ruby/talon-script`
- **Node.js:** 20+ for `node/talon-proto-lab`
- **Network access:** only needed for `bundle install`/`npm ci` and pipeline
  commands that fetch Mojang metadata. Pipeline tests are offline.

## Quick start

```bash
# Build and run the server with the embedded v765 (1.20.4) v3 fixture pack
cargo build --release --locked -p talon-server
cargo run --release --locked -p talon-server
```

By default the server listens on `0.0.0.0:25565` and logs asset/module counts
at startup. Useful runtime environment variables:

| Variable | Default | Description |
| --- | --- | --- |
| `TALON_BIND_ADDR` | `0.0.0.0:25565` | TCP listen address |
| `TALON_ASSET_PATH` | embedded `crates/talon-data/assets/v765.talon` | Load another `.talon` pack (runtime play currently requires protocol 765 with a v3 registry codec) |
| `TALON_CONTROL_SOCKET` | unset | Enable the control protocol on this Unix socket path |

Example:

```bash
TALON_BIND_ADDR=127.0.0.1:25565 \
TALON_CONTROL_SOCKET=/tmp/talon-control.sock \
cargo run --release --locked -p talon-server
```

## Tests and checks

```bash
# Rust formatting, Clippy, tests, and release build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --release --locked -p talon-server

# Ruby asset pipeline (offline tests)
cd ruby/talon-pipeline
bundle install
for f in test/*_test.rb; do bundle exec ruby "$f"; done

# Ruby control client (offline tests)
cd ruby/talon-script
bundle install
for f in test/*_test.rb; do bundle exec ruby "$f"; done

# Node protocol lab
cd node/talon-proto-lab
npm ci
npm test
```

Root `package.json` shortcuts:

| Command | Action |
| --- | --- |
| `npm run build` | Build the release `talon` binary |
| `npm run run` | Run `talon-server` in release mode |
| `npm run test` | Run Rust, pipeline, script, and proto-lab tests |
| `npm run test:rust` | Run workspace Rust tests |
| `npm run test:pipeline` | Run all Ruby pipeline tests |
| `npm run test:script` | Run all Ruby control client tests |
| `npm run test:node` | Run Node proto-lab tests |
| `npm run lint` | Rust formatting and Clippy checks |
| `npm run lint:node` | Node syntax lint |
| `npm run pipeline` | Run the Ruby pipeline executable |

## Asset pipeline

The Ruby pipeline lives in `ruby/talon-pipeline` and is documented in
[`ruby/talon-pipeline/README.md`](ruby/talon-pipeline/README.md). In short:

```bash
cd ruby/talon-pipeline
bundle exec ruby exe/talon-pipeline sync
bundle exec ruby exe/talon-pipeline build --registry-data path/to/registry.json
bundle exec ruby exe/talon-pipeline check
```

Without `--registry-data`, `build` uses the explicit minimal fixture registry
(7 blocks, 2 entities, 3 mechanics) and produces a v2 pack. Production packs
require a real registry input; registry codec data produces a v3 pack. The
binary format is specified in
[`spec/data-format/talon-v2.md`](spec/data-format/talon-v2.md) and
[`spec/data-format/talon-v3.md`](spec/data-format/talon-v3.md).

## Control protocol and sidecar

When `TALON_CONTROL_SOCKET` is set, the server exposes newline-delimited JSON
messages over a Unix socket. The Ruby client can query state, apply module
batches atomically, and subscribe to events:

```bash
cd ruby/talon-script
TALON_CONTROL_SOCKET=/tmp/talon-control.sock bundle exec ruby exe/talon-script hello
```

The wire contract is in
[`spec/control-protocol/control-v1.md`](spec/control-protocol/control-v1.md).
Runtime event publication is still being wired; the current server can deliver
events injected into its broadcast channel.

## CI, releases, and contribution

- `.github/workflows/ci.yml` runs Rust formatting, Clippy, tests, release
  build, Ruby pipeline tests, Ruby control client tests, and Node proto-lab
  tests.
- `.github/workflows/release.yml` builds `talon-server`, packages
  `target/release/talon` as `talon-v<version>-x86_64-unknown-linux-gnu.tar.gz`
  with `SHA256SUMS`, and publishes a GitHub Release when the tag does not exist.
- Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.
- Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).
- Coding agents should follow [AGENTS.md](AGENTS.md).

## License

Talon is distributed under the **Talon Source-Available License 1.0**. It is not
an OSI-approved open-source license. In particular:

- You may use, run, study, and modify the Software, including operating game
  servers and paid server-hosting services.
- Forks must retain copyright and license notices, be clearly identified as
  modified and unofficial, and attribute the original Talon project.
- You may not sell or distribute the Software or a Fork as a standalone game
  engine or development product, or use it to create or market a competing game
  engine.
- Redistribution must include this license and may not weaken its restrictions.

The complete and controlling terms are in [LICENSE](LICENSE).
