# LIST.md

Scope of this list: support **every protocol version from 1.9 (107) up to
26.4.1 (779)** — the full release list in
`data/protocol/historical_releases.json` — with **26.4.1 (779) as the
target version**. In addition, pipelines and code generators are required
that **copy and optimize** mechanics, blocks, mobs, and **all vanilla
files** (every file = every module). Definitions must be connected in
Ruby (`ruby/talon-pipeline` is the source of truth for pack building).

Legend: `[x]` done, `[ ]` open.

---

## 1. Version scope

- [x] Enumerate all releases (protocol → version) from
  `data/protocol/historical_releases.json` (min `1.9` / 107,
  max `26.4.1` / 779).
- [x] Correct era boundaries in `crates/talon-protocol/src/version.rs`
  (Legacy ≤340, Flattened 341–578, Nether 579–758, ChatSigning 759–763,
  Configuration 764–765, Components ≥766) and lock them with a
  boundary-matrix test.
- [ ] Support the join flow (handshake → status → login → configuration
  (when ≥764) → play join) for every version in the range, not only
  765.

## 2. Protocol layer (Rust: `crates/talon-protocol`)

- [x] Per-version packet ID tables (clientbound + serverbound) for
  handshake, status, login, and play (configuration has no packet ID
  table of its own), for every protocol number in the range. Export
  from the pinned `minecraft-data` via
  `node/talon-proto-lab/scripts/export-protocol-tables.js`; commit the
  result under `data/protocol/packets/<protocol>.json` with a
  provenance header. Protocols 107–779 are exported; the 26.x
  (776–779) tables are imported from raw protocol.json files found
  in the minecraft-data git branches (pc_26_2, pc_26_3, pc_26_4,
  pc_26_4_1). The configuration state is extracted as well.
- [x] Load the tables at runtime
  (`crates/talon-protocol/src/protocol_tables.rs` via
  `include_str!`, keyed by protocol; era fallback for releases
  without a table). Exposed as
  `lookup_packet_name(protocol, state, direction, id)`.
- [x] Report unknown packet IDs as explicit `driver_gap` (proto-lab
  convention), never silent ignore: the protocol sniffer marks
  packet events whose id is not in the protocol table with
  `classification: 'driver_gap'` and a reason.
- [ ] Era adapter hooks, partially done: login success (uuid string
  vs binary, property count) and the configuration state (≥764:
  feature flags, tags, finish, registry data, disconnect) are decoded
  per protocol era. Data components (≥766), known-packs/cookie
  negotiation (≥766), and per-era play packet IDs remain open.
- [ ] `JoinData` becomes per-connection (one registry codec and spawn
  per protocol version) instead of single-protocol.

## 3. Data pipeline (Ruby: `ruby/talon-pipeline`) and codegen

### 3.1 Sync (existing)

- [x] Live Mojang manifest/version JSON fetch (`sync`).
- [x] Offline fixture mode for every version (no network in tests).
  `talon-pipeline sync --offline` (and `VersionSync#sync(offline: true)`)
  build the lock from the curated historical releases
  (`data/protocol/historical_releases.json`) without any network access;
  metadata and artifact downloads are skipped.

### 3.2 Copy every vanilla file (per version)

Partial progress: the 26.1.x line is exported as modules (output under
`data/vanilla/26.1.2/`), and the Ruby pipeline can load and validate
that copy (`TalonPipeline::VanillaFiles` and the `talon-pipeline
vanilla` command). Note that 26.1.4 does not exist in the Mojang
version manifest; the latest 26.1.x release is 26.1.2 (protocol 775).

For each version in the range, enumerate **every file** under the
version's vanilla data directory (data/<namespace>/<path>) and copy it
into the pack. Required file categories (every file = every module):

- Blocks: `blocks/**` (block states), `blockCollisionShapes`,
  `biomes`, `sounds`, `structures`, `worldgen/**`, `carvers/**`,
  `dimension/**`, `trim/**`, `tags/**` (block/item/entity tags),
  `enchantments/**`, `recipe_serializers/**`, `datafixerupper` config,
  `loot_tables/**`, `loot_modifiers/**`, `recipes/**`, `advancements/**`,
  `functions/**`, `item_model_definitions` (1.21.5+),
- Items: `items.json` and item model definitions.
- Mobs/entities: `entities.json`, entity type definitions, spawn eggs,
  `attributes`, `effects`, `instrument`/`note` data, `particles`.
- Mechanics/modules: the existing `mechanics` (gravity, zombie_ai,
  wood_decay) and `modules` (mechanic:gravity, etc.) definitions.

### 3.3 Optimize (copy + optimize)

- [x] Block palette optimization per version (BlockTable keeps
  world-local IDs; packs supply `name → protocol_id`). `BlockTable`
  maps world-local state IDs to the pack's protocol IDs
  (`world_local_block_ids_stay_decoupled_from_protocol_ids` test).
- [ ] Registry codec assembly per version (6 registries for 765;
  per-version registry data for older/newer versions).
- [x] Mechanics selection: only default-enabled mechanics are
  included; explicit opt-out per version (a module disabled via
  `module_overrides` is excluded from the pack's modules).
- [x] Mobs: copy every mob definition; keep only the ones the version's
  protocol supports. Pack building (`Builder.pack_hash`) now keeps a
  module (and the registry data entry it describes) only when the
  module's protocol range contains the pack's protocol, and drops
  opt-out modules together with their data entries.

### 3.4 Ruby definitions (source of truth)

- [ ] Move block/mob/mechanic definitions into Ruby
  (`ruby/talon-pipeline`) so the pipeline can regenerate packs offline.

### 3.5 Codegen outputs

- [ ] Per-version `.talon` pack files (v4 with
  `registries_by_protocol`, or per-version v3 packs) under
  `crates/talon-data/assets/`.
- [ ] Specs: `spec/data-format/talon-v4.md` (or per-version v3 spec).
- [ ] Ruby pipeline encoder/decoder + tests for the new pack format.
- [ ] `crates/talon-data` parsers + tests.
- [ ] Regenerated fixture packs for every supported version.

## 4. Game/world integration

- [ ] `BlockTable` mapping per version (world-local ID ↔ protocol ID).
- [ ] Mob/entity wiring per version (entity IDs, spawn, health,
  movement).
- [ ] Mechanics (gravity, zombie_ai, wood_decay) per version.
- [ ] Chunk encoding per era (old column pre-1.13, sections 1.13+,
  height changes).

## 5. Runtime join tests

- [ ] `crates/talon-net/tests/protocol_flow.rs` matrix for every
  representative version: 107 (1.9), 210 (1.10), 315 (1.11), 340 (1.12.2),
  393/404 (1.13), 477 (1.14), 578 (1.15.2), 735 (1.16), 754 (1.16.5),
  758 (1.18.2), 763 (1.20.1), 765 (1.20.4), 766 (1.20.5), 767–779
  (1.21.x, 26.x).
- [ ] proto-lab `--wait-chunks` per version (spawn chunk batch).
- [ ] Unsupported per-version features report `driver_gap`, never
  silent ignore.

## 6. Out of scope (unchanged)

Multi-node sharding, redstone parity, dimensions, crafting depth,
Anvil import, online-mode auth (P3.3 optional), full gameplay parity
for every version (Tier A join-only for legacy eras is the ceiling).
