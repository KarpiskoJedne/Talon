# Changelog

All notable changes to Talon are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `LIST.md`: work-item list for the multi-version scope (protocol 107
  through 779, target 26.4.1) and for the copy/optimize pipelines and
  codegens covering mechanics, blocks, mobs, and every vanilla file.
- Per-protocol packet ID tables exported from the pinned `minecraft-data`
  (protocols 107–779; the 26.x tables are imported from raw protocol.json
  files found in the minecraft-data git branches pc_26_2, pc_26_3,
  pc_26_4, pc_26_4_1).
- `talon-protocol::protocol_tables`: embedded loader for those tables with
  a `lookup_packet_name(protocol, state, direction, id)` API and tests.
- `talon-protocol::login::decode_login_success`: parses the login success
  payload per protocol, reading the UUID as a string before protocol 735
  and as raw uuid bytes from 735, plus the property count varint from
  protocol 759; invalid UUID strings raise the new
  `ProtocolError::InvalidUuidString`.
- `talon-protocol::configuration`: decode counterparts for the
  configuration-state payloads: `decode_feature_flags`,
  `decode_empty_tags`, and `decode_finish_configuration`.
- `talon-protocol::nbt`: an anonymous NBT decoder (`decode_registry_codec`,
  `decode_plain_text`) for the subset used by configuration payloads
  (strings, byte/short/int/long/float/double, compounds, lists), plus
  `decode_registry_data` and `decode_disconnect` in
  `talon-protocol::configuration`.
- proto-lab sniffer: packet events whose id is not in the protocol
  packet table now carry `classification: 'driver_gap'` and a
  reason instead of being silently unnamed.
- `talon-pipeline sync --offline` (and `VersionSync#sync(offline: true)`):
  builds the lock from the curated historical releases without any
  network access; metadata and artifact downloads are skipped.
- `talon-protocol::protocol_tables::lookup_packet_name_for_version`:
  resolves packet names for a `ProtocolVersion` (state, direction,
  id) using the embedded per-protocol tables.
- Ruby module enable/disable configuration: registry sources accept a
  `module_overrides` object (id → true/false), and `DescriptorBuilder`
  applies it to generated module descriptors (unknown ids and
  non-boolean values raise).
- Vanilla file copy as modules for the 26.1.x line: `node/talon-proto-lab/scripts/export-vanilla-files.js`
  (with a dependency-free ZIP reader in `scripts/lib/zip.js`) copies
  every file under a version's vanilla `data/` directory from its client
  jar into `data/vanilla/26.1.2/`; `vanilla_files.json` records each
  file (path, size, sha256) and exposes each file as a module
  (`vanilla:<path>`). Note: 26.1.4 does not exist in the Mojang version
  manifest; the latest 26.1.x release is 26.1.2 (protocol 775), and all
  8,283 of its data files are copied.
- Ruby `VanillaFiles` loader (`ruby/talon-pipeline`): loads a
  `vanilla_files.json` manifest, validates every recorded file's size
  and sha256 against disk, and exposes each file as a module id
  (`vanilla:<path>`). Module enable/disable overrides apply to
  vanilla file modules (id → true/false). The checked-in 26.1.2
  manifest (8,283 files) is validated by tests.
- `talon-pipeline vanilla` command: validates the checked-in vanilla
  file manifest (default `data/vanilla/26.1.2/vanilla_files.json`)
  and prints version/protocol/file/module counts; `--manifest PATH`
  and repeatable `--module-overrides KEY=VALUE` options are supported.
- Pack building now excludes modules whose `default_enabled` is
  false (opt-out via `module_overrides`); only default-enabled
  modules are included in a pack's `modules` list.

### Fixed

- Corrected the `ProtocolEra` boundary: protocol 758 (1.18.2) is `Nether`,
  not `ChatSigning`; version-era tests updated, including a curated
  boundary-matrix test over the protocol numbers from
  `data/protocol/historical_releases.json`.
- Startup errors for packs that are too old or not supported by the play
  pipeline now include the pack version name from the data pack.
- Reconstructed the play-session read loop in `crates/talon-net/src/session.rs`
  (broken `tokio::select!`/`match` restructure: stray `PlayInput` enum,
  dangling `match event {`, orphan `Ok(Err(...))` arms) and removed the
  resulting unclosed-delimiter compile errors.
- Removed unused imports flagged by Clippy with `-D warnings`:
  `std::sync::Mutex` and `talon_game::{Game, Player}` / `crate::players` in
  `crates/talon-net/src/session.rs`, and `talon_core::module::ModuleId` in
  `crates/talon-game/src/player.rs`.
- Pinned the Ruby version in CI to `4.0.7` (matching `.ruby-version`) and
  bumped `actions/setup-node` to `v7`.

### Changed

- `TalonPipeline::Builder.pack_hash`: a pack for a given protocol now
  keeps a module (and the registry data entry it describes) only when
  the module's protocol range contains the pack's protocol, and drops
  opt-out modules together with their data entries, so data and module
  descriptors stay in sync.
- Ran `cargo fmt --all` across the workspace (also normalizes long lines in
  `crates/talon-game/src/game.rs`).

## [0.1.0] - 2026-12-31

### Added

- Workspace crates: `talon-core` (protocol-number boundaries, module manager),
  `talon-data` (v1/v2/v3 `.talon` parsers, v3 registry codecs, fixture packs),
  `talon-protocol` (varints, framing, handshake/status/login, 1.20.4
  configuration/play codecs, chunk encoding, version eras), `talon-net`
  (Tokio TCP sessions: status, offline login, 1.20.4 configuration/play join
  with keep-alives and initial chunk batch), `talon-world` (paletted chunk
  columns, checksummed atomic storage), `talon-game` (headless game core with
  module wiring, world blocks, placeholder flat world generation), `talon-control`
  (Unix-socket NDJSON control protocol v1), and the `talon` server binary.
- Versioned `.talon` v2/v3 data-pack loading with specs under `spec/data-format/`.
- Ruby tooling: `talon-pipeline` (sync, build, check, compile) and `talon-script`
  (control client, CLI, config parser).
- Node.js protocol harness: `talon-proto-lab` (driver, tap, version resolver,
  registry fixture export, offline tests).
- `.github/workflows/ci.yml` and `.github/workflows/release.yml`.

### Notes

- Runtime play is bounded: protocol 1.20.4 (765) configuration/play join with
  an initial chunk batch for a placeholder flat overworld; other protocol
  versions are rejected in login with an explicit message.
