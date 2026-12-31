# Talon

[![CI](https://github.com/KarpiskoJedne/Talon/actions/workflows/ci.yml/badge.svg)](https://github.com/KarpiskoJedne/Talon/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Source--Available%201.0-orange.svg)](LICENSE)

Talon is a multi-machine, high-performance Minecraft engine workspace written primarily in Rust, with a Ruby pipeline for compiling versioned game assets into a compact binary format.

> **Project status:** early development. The repository currently provides the asset-store format, a Ruby asset compiler, a Rust asset loader, and a TCP server scaffold. Minecraft protocol handling, world simulation, and multi-machine coordination are not implemented yet.

## Current capabilities

- **Rust workspace (`talon-core`)** — parses and validates `.talon` asset stores containing protocol metadata, blocks, entities, and mechanics.
- **Embedded default assets** — the runtime embeds `talon-core/assets/v765.talon`, so the release binary is self-contained.
- **Configurable server listener** — binds a TCP address, accepts connections, and logs them. Incoming connections are not yet handled as Minecraft sessions.
- **Ruby asset pipeline (`talon-pipeline`)** — fetches Mojang's version manifest and compiles the pipeline's default block, entity, and mechanics mappings into a `.talon` binary.
- **Automated quality checks** — Rust formatting, Clippy, Rust tests, Ruby syntax checks, and Ruby pipeline tests run in GitHub Actions.
- **Automatic GitHub releases** — pushing a new `talon-core` version to `main` builds and publishes a Linux release archive with checksums.

## Repository layout

| Path | Purpose |
| --- | --- |
| `talon-core/` | Rust library and binary crate for the Talon runtime |
| `talon-core/src/assets.rs` | `.talon` binary asset-store parser and tests |
| `talon-core/assets/v765.talon` | Compiled protocol 765 asset fixture embedded in the binary |
| `talon-pipeline/` | Ruby asset compiler and Minitest suite |
| `talon-assets/config.json` | Deployment profile notes; not yet consumed by the runtime |
| `.github/workflows/ci.yml` | CI workflow for pushes, pull requests, and manual runs |
| `.github/workflows/release.yml` | Automatic GitHub release workflow |
| `AGENTS.md` | Repository-specific guidance for coding agents |
| `LICENSE` | Talon Source-Available License 1.0 |

## Requirements

- **Rust:** stable toolchain with `rustfmt` and `clippy` (see `rust-toolchain.toml`)
- **Ruby:** 4.0.7 with Bundler 4 (only needed for `talon-pipeline`)
- **Node.js:** optional; only needed to use the `npm run ...` shortcuts in `package.json`
- **Network access:** required for `bundle install` and for fetching Mojang metadata when running the asset pipeline

## Quick start

```bash
git clone https://github.com/KarpiskoJedne/Talon.git
cd Talon

# Build the runtime and embedded assets
cargo build --release --locked

# Start the TCP server scaffold on 0.0.0.0:25565
cargo run --release --locked -p talon-core
```

The embedded asset store is loaded at startup. The server logs the loaded asset counts and then listens for connections.

### Runtime configuration

| Variable | Default | Description |
| --- | --- | --- |
| `TALON_BIND_ADDR` | `0.0.0.0:25565` | TCP address the server binds to |
| `TALON_ASSET_PATH` | embedded `talon-core/assets/v765.talon` | Path to a compiled `.talon` asset store to load instead of the embedded one |

Examples:

```bash
TALON_BIND_ADDR=127.0.0.1:25565 cargo run --release --locked -p talon-core
TALON_ASSET_PATH=/path/to/v765.talon cargo run --release --locked -p talon-core
```

## Asset pipeline

The Ruby pipeline fetches Mojang's version manifest, compiles the current default asset mappings, and writes a protocol-specific binary to `talon-core/assets/`.

```bash
cd talon-pipeline
bundle install
bundle exec ruby compiler.rb
```

The compiler currently writes `v765.talon` unless the version metadata provides a `protocol_version`. The runtime embeds `talon-core/assets/v765.talon` at compile time, so rebuild the Rust binary after regenerating that file or point `TALON_ASSET_PATH` at another compiled store.

### `.talon` format

All integers are big-endian and strings are length-prefixed:

1. Magic bytes: `TALN`
2. Protocol version: `u32`
3. Blocks: `u32` count, then repeated `u16` name length + UTF-8 name + `u32` id
4. Entities: `u32` count, then repeated `u16` name length + UTF-8 name + `i32` id + three `f32` values (`health`, `attack_damage`, `movement_speed`)
5. Mechanics: `u32` count, then repeated `u16` key length + key + `u16` value length + value

Keep the Ruby encoder, Rust parser, tests, and compiled fixture in sync when changing this format.

## Development

### Rust checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

### Pipeline checks

```bash
cd talon-pipeline
bundle install
ruby -c compiler.rb
bundle exec ruby test/compiler_test.rb
```

### npm shortcuts

With Node.js installed, the workspace scripts are available from the repository root:

| Command | Action |
| --- | --- |
| `npm run build` | `cargo build --release --locked` |
| `npm run run` | Runs `talon-core` in release mode |
| `npm run test` | Runs Rust tests and Ruby pipeline tests |
| `npm run lint` | Runs `cargo fmt --check` and Clippy |
| `npm run format` | Formats Rust code with `cargo fmt` |
| `npm run pipeline` | Runs the Ruby asset compiler |

Run `bundle install` in `talon-pipeline/` before using pipeline-related npm scripts.

## CI and releases

### Continuous integration

`.github/workflows/ci.yml` runs on pushes to `main`, pull requests, manual dispatches, and calls from the release workflow. It performs:

- Rust formatting, Clippy (`-D warnings`), all workspace tests, and a release build
- Ruby syntax checks and pipeline tests

### Automatic releases

`.github/workflows/release.yml` runs on every push to `main` and on manual dispatch:

1. It calls the CI workflow and waits for it to pass.
2. It reads the `talon-core` package version from Cargo metadata and derives the tag `v<version>`.
3. If a GitHub Release for that tag does not exist, it builds `talon-core`, packages `talon-<tag>-x86_64-unknown-linux-gnu.tar.gz` with `README.md` and `LICENSE`, and generates `SHA256SUMS`.
4. It publishes the GitHub Release with automatically generated release notes.
5. If the release already exists, the publish steps are skipped, so pushes that do not change the version are safe.

To publish a release, bump `version` in `talon-core/Cargo.toml`, update `Cargo.lock` (for example with `cargo check --workspace`), and push or merge to `main`. The workflow uses the repository `GITHUB_TOKEN` with `contents: write`, so the repository must allow workflows to create releases.

## Contributing and security

- Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request.
- Report security vulnerabilities privately as described in [SECURITY.md](SECURITY.md).
- Coding agents should follow [AGENTS.md](AGENTS.md).

## License

Talon is distributed under the **Talon Source-Available License 1.0**. It is not an OSI-approved open-source license. In particular:

- You may use, run, study, and modify the Software, including operating game servers and paid server-hosting services.
- Forks must retain copyright and license notices, be clearly identified as modified and unofficial, and attribute the original Talon project.
- You may not sell or distribute the Software or a Fork as a standalone game engine or development product, or use it to create or market a competing game engine.
- Redistribution must include this license and may not weaken its restrictions.

The complete and controlling terms are in [LICENSE](LICENSE).
