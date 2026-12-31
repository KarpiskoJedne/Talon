# Contributing to Talon

Thanks for your interest in improving Talon. This project is in early
development, so focused changes with clear tests and documentation are
especially valuable.

## Before you start

- For large features, refactors, protocol-version additions, or `.talon` format
  changes, open an issue first so the approach can be discussed.
- Read [SECURITY.md](SECURITY.md) before reporting anything security-related.
  Do not open public issues for vulnerabilities.
- Talon is distributed under the source-available [LICENSE](LICENSE), not an
  OSI-approved open-source license. By submitting a contribution, you confirm
  that you have the right to submit it and agree that it may be distributed as
  part of Talon under `LICENSE`.
- Do not add third-party code or dependencies unless their license is
  compatible with Talon's license and the change is justified.

## Development setup

Requirements:

- Rust stable with `rustfmt` and `clippy` (the repository pins stable in
  `rust-toolchain.toml`)
- Ruby 4.0.7 with Bundler 4 for the asset pipeline and control client
- Node.js 20+ for `node/talon-proto-lab`
- Network access for dependency installation and live pipeline `sync` commands

```bash
git clone https://github.com/KarpiskoJedne/Talon.git
cd Talon

cargo build --release --locked -p talon-server

cd ruby/talon-pipeline && bundle install
cd ../talon-script && bundle install
cd ../../node/talon-proto-lab && npm ci
```

## Workspace overview

- `crates/talon-core` — shared IDs, module contracts, protocol boundaries
- `crates/talon-data` — `.talon` v1/v2/v3 loaders and registry access
- `crates/talon-protocol` — framing, primitives, handshake/status/login
- `crates/talon-net` — TCP listener and status/login sessions
- `crates/talon-world` — chunks and Talon Native world storage
- `crates/talon-game` — headless game runtime and module integration
- `crates/talon-control` — control protocol v1 server
- `crates/talon-server` — `talon` binary
- `ruby/talon-pipeline` — release sync, pack build, validation
- `ruby/talon-script` — control client and CLI
- `node/talon-proto-lab` — protocol driver, tap, and test harness

## Tests and checks

Run from the repository root unless noted:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --release --locked -p talon-server

cd ruby/talon-pipeline
for f in test/*_test.rb; do bundle exec ruby "$f"; done

cd ../talon-script
for f in test/*_test.rb; do bundle exec ruby "$f"; done

cd ../../node/talon-proto-lab
npm run lint
npm test
```

Or use `npm run test` and `npm run lint` / `npm run lint:node` from the root.
Pipeline tests and script tests are offline; `talon-pipeline sync` uses live
Mojang metadata and must not be added to the test suite.

## Changing formats or protocol handling

- `.talon` format changes must stay in sync between the Ruby encoder/decoder,
  the Rust parsers, both test suites, the format spec, and tracked fixtures.
- Do not guess protocol numbers, packet IDs, or registry IDs. Packet tables and
  registries must come from versioned data packs or explicit generated sources
  with provenance. Document unsupported versions honestly.
- Keep changes to `spec/` in English and update `README.md`/`AGENTS.md` when
  commands or layout change.

## Submitting changes

- Keep each commit focused on one concern and use English imperative commit
  messages.
- Do not bump versions unless asked; releases are triggered from the
  `talon-server` version in Cargo metadata.
- The [pull request template](.github/pull_request_template.md) lists the
  expected verification steps.

Use the GitHub issue forms. Include the affected component (crate, Ruby gem,
proto-lab, CI/release, or documentation), steps to reproduce, expected and
actual behavior, and relevant logs with secrets removed.
