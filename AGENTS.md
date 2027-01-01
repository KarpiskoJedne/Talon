# AGENTS.md

The project uses Keep a Changelog; release notes live in [CHANGELOG.md](CHANGELOG.md).

Repository-specific instructions for coding agents working on Talon.

## Project overview

Talon is a source-available Minecraft engine workspace targeting low-overhead,
multi-machine server operation. It is in early development and is organized as
a Rust workspace with Ruby asset/control tooling and a Node.js protocol test
harness. The current runtime implements handshake/status/login protocol
handling, the 1.20.4 (765) configuration state and play join with network
registry codecs and an initial chunk batch for a placeholder flat overworld,
versioned `.talon` data-pack loading, a headless world/game core, and a local
control protocol. Play packet handling for other protocol versions, dynamic
chunk streaming or block updates, full world simulation, and multi-machine
coordination are not implemented yet.

### Layout

- `crates/talon-core/` — shared protocol boundaries, module IDs/descriptors,
  `ModuleManager`, and control constants.
- `crates/talon-data/` — v1 (`TALN`), v2 (`TAL2`), and v3 (`TAL3`, with
  registry codecs) `.talon` parsers, `TalonAssetStore`, and carried fixture
  packs under `assets/`.
- `crates/talon-protocol/` — varints, packet framing/compression, primitive
  codec, handshake/status/login packets, 1.20.4 configuration/play packet
  codecs, overworld chunk paletted-container/heightmap/light encoding,
  anonymous NBT registry codec assembly, and protocol era/capability helpers.
- `crates/talon-net/` — Tokio TCP listener, connection limits, timeouts, and
  session state for status, offline login, and the 1.20.4
  login-acknowledged → configuration → play join flow with keep-alives and the
  initial chunk batch (`ChunkSource`).
- `crates/talon-world/` — paletted chunk columns and checksummed, atomic
  per-chunk Talon Native world storage.
- `crates/talon-game/` — headless `Game`, world blocks/entities, placeholder
  flat world generation, module integration, and deterministic tick behavior.
- `crates/talon-control/` — Unix-socket NDJSON control protocol v1 server.
- `crates/talon-server/` — `talon` binary entrypoint (loads the embedded v765
  v3 registry pack or `TALON_ASSET_PATH`, assembles join registry codec,
  generates and encodes the placeholder flat overworld around spawn, starts
  TCP and optional control sockets). Runtime play currently requires protocol
  765 and a v3 pack with registries; other packs/protocols fail explicitly at
  startup.
- `ruby/talon-pipeline/` — Ruby release sync, pack builder, checker, encoder,
  decoder, registry export fixtures, and offline Minitest suite.
- `ruby/talon-script/` — Ruby control protocol client, CLI, config parser, and
  offline Minitest suite.
- `node/talon-proto-lab/` — Node.js protocol driver (status/login and
  `--wait-chunks` spawn chunk verification), framing tap, version resolver,
  registry fixture export script, and tests.
- `spec/data-format/talon-v2.md` — `.talon` v2 binary format.
- `spec/data-format/talon-v3.md` — `.talon` v3 binary format (registry codec
  section).
- `spec/control-protocol/control-v1.md` — control protocol v1.
- `data/protocol/historical_releases.json` — curated release/protocol
  provenance for the pipeline.
- `talon-assets/config.json` — deployment profile notes; not consumed by the
  runtime or pipeline yet.
- `.github/workflows/ci.yml` — Rust, Ruby pipeline, Ruby script, and Node checks.
- `.github/workflows/release.yml` — calls CI, then publishes a GitHub Release
  for the `talon-server` package version if that tag does not already exist.
- `LICENSE` — Talon Source-Available License 1.0. Read it before changing
  licensing, branding, or redistribution behavior.

## Toolchain and setup

- Rust: stable toolchain with `rustfmt` and `clippy` (`rust-toolchain.toml`);
  Cargo workspace at the repository root.
- Ruby: 4.0.7 (`.ruby-version`) with Bundler 4 for `ruby/talon-pipeline` and
  `ruby/talon-script`.
- Node.js: 20+ for `node/talon-proto-lab` (dependencies installed with
  `npm ci` from its lockfile).
- Install Ruby dependencies once with:

```bash
cd ruby/talon-pipeline && bundle install
cd ../talon-script && bundle install
```

## Commands

Run commands from the repository root unless noted.

### Build and run

```bash
cargo build --release --locked -p talon-server
cargo run --release --locked -p talon-server
```

Useful runtime variables:

- `TALON_BIND_ADDR` (default `0.0.0.0:25565`)
- `TALON_ASSET_PATH` (defaults to embedded `crates/talon-data/assets/v765.talon`; runtime play requires protocol 765 and a v3 pack with registries)
- `TALON_CONTROL_SOCKET` (optional Unix socket path to enable the control server)

### Tests and checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked

cd ruby/talon-pipeline
bundle exec ruby exe/talon-pipeline check
for f in test/*_test.rb; do bundle exec ruby "$f"; done

cd ../talon-script
for f in test/*_test.rb; do bundle exec ruby "$f"; done

cd ../../node/talon-proto-lab
npm test
```

`npm run test` runs Rust, pipeline, script, and Node tests. `npm run lint`
runs Rust formatting and Clippy; `npm run lint:node` runs the Node syntax lint.

### Asset pipeline

```bash
cd ruby/talon-pipeline
bundle exec ruby exe/talon-pipeline sync
bundle exec ruby exe/talon-pipeline build --registry-data path/to/registry.json
bundle exec ruby exe/talon-pipeline check
```

`sync` uses live Mojang metadata and must not run inside tests or without
network access. Without `--registry-data`, `build` uses the explicit minimal
fixture registry and labels the pack as fixture data.

## Conventions and invariants

### Rust

- Keep `edition = "2021"` and `#![forbid(unsafe_code)]` in every crate.
- Prefer structured errors (`io::Result`, `thiserror`) over panics in runtime
  code. Tests may use `expect`/`expect_err`.
- Keep dependencies minimal; add crates only when the standard library or an
  existing dependency is insufficient, and verify license compatibility.
- Commit `Cargo.lock`. CI runs with `--locked`, so regenerate the lockfile after
  changing manifests.
- Protocol numbers, packet IDs, and registry IDs must come from explicit data or
  version boundaries—never guess them. Report unsupported versions explicitly.

### Ruby

- Keep `# frozen_string_literal: true` in Ruby files.
- Pipeline tests must never call Mojang or other external services; inject
  fetchers and stubs.
- Preserve CLI entrypoint guards (`if __FILE__ == $PROGRAM_NAME`).
- Keep `ruby/talon-script` tests offline as well; use local Unix sockets or fake
  clients.

### Node

- `node/talon-proto-lab` is an independent protocol harness, not a Minecraft
  client/server implementation. Do not hide driver/version gaps; report them as
  explicit `driver_gap` results.
- Keep `package-lock.json` committed; CI runs `npm ci`.

### `.talon` binary format

The format is big-endian with a `TALN` (v1), `TAL2` (v2), or `TAL3` (v3)
magic header. Packs without registry codecs use v2; packs carrying network
registry data use v3. Any format change must stay in sync across:

1. `spec/data-format/talon-v2.md` / `spec/data-format/talon-v3.md` (or a new
   versioned spec),
2. `ruby/talon-pipeline` encoder/decoder and tests,
3. `crates/talon-data` parsers and tests,
4. regenerated fixture packs under `crates/talon-data/assets/` when applicable
   (`script/generate_v779_fixture.rb`, `script/generate_v765_fixture.rb`).

Do not modify tracked `.talon` fixtures by hand when they can be regenerated by
the pipeline or fixture generator scripts.

### Documentation

- Keep `README.md`, `AGENTS.md`, `CONTRIBUTING.md`, and command references in
  sync with behavior and workflow changes.
- Document implemented behavior accurately; do not claim protocol play,
  simulation, or clustering exists before it is implemented.
- Write code, comments, documentation, commit messages, and pull request text in
  English.

## CI and release workflow

- `.github/workflows/ci.yml` must keep passing Rust formatting, Clippy with
  `-D warnings`, Rust tests, release build of `talon-server`, Ruby syntax and
  tests for both Ruby gems, and Node lint/tests.
- `.github/workflows/release.yml` reads the `talon-server` version from Cargo
  metadata, derives tag `v<version>`, and skips publishing when a GitHub Release
  for that tag already exists. It packages `target/release/talon` as
  `talon-v<version>-x86_64-unknown-linux-gnu.tar.gz` with `SHA256SUMS`.
- Do not bump the crate version unless the task explicitly asks for a
  release/version change. Do not create or move release tags manually.
- Workflows rely on the repository `GITHUB_TOKEN` (`contents: write` in the
  release workflow). Do not add personal tokens or secrets to workflow files.

## Licensing and security

- Talon is source-available, not OSI-approved open source. Do not remove or
  weaken the terms in `LICENSE`, its copyright notice, or attribution
  requirements.
- Keep the project name and branding usage consistent with Sections 2 and 6 of
  `LICENSE`.
- Before adding a dependency, verify its license is compatible with distributing
  Talon under `LICENSE`.
- Never commit secrets, credentials, tokens, or private environment files.
  `.env*` files are ignored except `.env.example`; do not print secrets while
  debugging.
- Report or handle suspected vulnerabilities according to `SECURITY.md`.

## Definition of done

Before finishing a change, verify as applicable:

- Rust formatting, Clippy, and workspace tests pass.
- Ruby syntax and tests pass when Ruby code changed.
- Node lint and tests pass when proto-lab changed.
- New behavior has tests and user-facing changes are documented.
- `README.md` and this file are updated if commands, layout, configuration, or
  workflow behavior changed.
- No unrelated files, generated build output, caches (`target/`, `.cache/`,
  `node_modules/`), release archives, or secrets are staged.
