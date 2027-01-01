# talon-pipeline

Ruby asset pipeline for Talon. It synchronizes stable Minecraft Java Edition
release metadata, resolves numeric protocols with explicit provenance, builds
deterministic format v2/v3 (`.talon`, `TAL2`/`TAL3`) data packs, and validates
generated packs offline.

## Usage

From this directory:

```bash
bundle install
bundle exec ruby exe/talon-pipeline help
bundle exec ruby exe/talon-pipeline sync
bundle exec ruby exe/talon-pipeline build
bundle exec ruby exe/talon-pipeline check
```

Or install/run the executable as a gem:

```bash
gem build talon-pipeline.gemspec
bundle exec talon-pipeline --help
```

### Commands

- `sync [--cache DIR] [--lock PATH] [--download-artifacts] [--offline]` — fetches the Mojang
  `version_manifest_v2.json` fresh on every run, selects stable `release`
  versions `>= 1.9`, resolves protocols from
  `data/protocol/historical_releases.json` (falling back only to the pinned,
  SHA-256-verified PrismarineJS `protocolVersions.json` snapshot for newer
  releases), downloads and verifies each release's metadata, and writes the
  deterministic lock file (`data/versions.lock.json` by default).
  `--download-artifacts` additionally downloads the `client` and `server` jars
  listed in version metadata (not mappings, assets, or other cosmetic files).
  `--offline` builds the lock from the curated historical releases without
  any network access (metadata and artifact downloads are skipped).
- `build [--lock PATH] [--registry-data PATH] [--output DIR] [--protocol N]` —
  builds one `v<protocol>.talon` pack per unique protocol in the lock, plus
  `report.json` containing sizes, SHA-256 checksums, coverage, and registry
  provenance. Without `--registry-data`, it uses the built-in minimal fixture
  registry (`fixtures/minimal_registry.json`), which is explicitly labeled as
  fixture data and is not full Minecraft registry data. Use `--fixture` to make
  that choice explicit. Registry data in `--registry-data` may include a
  `registries` array (each entry with `name` and base64 anonymous NBT); packs
  with registries are encoded as format v3 (`TAL3`).
- `check [--lock PATH] [--packs DIR]` — offline validation of lock consistency
  and fingerprint, required packs for every unique protocol, report checksums,
  canonical re-encoding determinism, module coverage, and packs for protocols
  absent from the lock.
- `compile` — legacy-like single compile of the latest release using the same
  v2 encoder and protocol resolution rules.

Snapshots are not supported; `sync --snapshots` fails before making network
requests.

## Cache and safety

- The default cache is `.cache/talon` under the repository root and can be
  changed with `--cache` or the Ruby API.
- Cached files are written through a temporary file in the destination
  directory and atomically renamed. Existing entries are verified against
  SHA-1/SHA-256/size metadata and re-fetched if corrupt.
- Network failures retry with exponential backoff. Tests inject fake fetchers
  and never access the network.
- Protocols are never guessed. An unknown release fails with an actionable
  error unless it is present in the pinned protocol map.

## Fixtures and tests

- `fixtures/minimal_registry.json` is a tiny offline fixture (7 blocks, 2
  entities, 3 mechanics) used by `talon-pipeline build --fixture`, tests, and
  `script/generate_v779_fixture.rb`.
- `fixtures/minecraft_1_20_4_registry.json` is the offline protocol-765
  registry snapshot exported from the pinned `minecraft-data` package by
  `node/talon-proto-lab/scripts/export-1-20-4-registry.js`. Its block list is
  the Talon palette subset; its `registries` cover the full 1.20.4 login
  codec.
- `script/generate_v779_fixture.rb` deterministically writes
  `crates/talon-data/assets/v779.talon` (protocol `779`, release `26.4.1`,
  data version `5141`) from the minimal fixture data.
- `script/generate_v765_fixture.rb` deterministically writes
  `crates/talon-data/assets/v765.talon` (protocol `765`, release `1.20.4`,
  data version `3700`) from the 1.20.4 registry snapshot.
- Run offline tests with:

```bash
bundle exec ruby test/compiler_test.rb
for f in test/*_test.rb; do bundle exec ruby "$f"; done
```

The binary format is specified in `spec/data-format/talon-v2.md` (v2) and
`spec/data-format/talon-v3.md` (v3 registry codec section).
