# Talon data pack format v3 (`TAL3`)

Format version 3 extends the v2 pack (`TAL2`, see
[`talon-v2.md`](talon-v2.md)) with a registry codec section. Packs that carry
network registry data (needed by Minecraft 1.20.2+ configuration state and
other versioned registry formats) use `TAL3`; packs without registry data may
continue to use `TAL2`.

The file is big-endian. Strings, booleans, section order, and validation rules
for the header, blocks, entities, mechanics, and modules are identical to v2,
except that the header magic is ASCII `TAL3` and the format version is `3`.

## Header

| Field | Type | Notes |
| --- | --- | --- |
| Magic | 4 bytes | ASCII `TAL3` |
| Format version | `u16` | Must be `3` |
| Protocol | `u32` | Numeric Minecraft Java Edition protocol |
| Release version | string | Canonical Minecraft release, e.g. `1.20.4` |
| Data version | `u32` | Mojang data version, or `0` if unknown |

The header is followed by the unchanged v2 sections: blocks, entities,
mechanics, and module descriptors.

## Registry codec section

After the module descriptors comes one registry section:

| Field | Type | Notes |
| --- | --- | --- |
| Registry count | `u32` | Number of registries in the codec |
| Registries | repeated | See below |

Each registry is:

| Field | Type | Notes |
| --- | --- | --- |
| Name | string | Registry name, e.g. `minecraft:dimension_type` |
| Entry count | `u32` | Number of entries in registry order |
| Entries | repeated | See below |

Each entry is:

| Field | Type | Notes |
| --- | --- | --- |
| Name | string | Entry name, e.g. `minecraft:overworld` |
| NBT length | `u32` | Byte length of the entry payload |
| NBT | `NBT length` bytes | Anonymous network NBT compound |

Registry order and entry order are preserved exactly as stored. Entry order is
significant: the entry's numeric ID is its zero-based list index. Names must be
non-empty and unique within a registry; registry names must be non-empty and
unique. Every entry payload must be at least one byte long and start with tag
type `0x0a` (compound). The payload uses the 1.20.2+ network NBT encoding: the
root compound tag byte followed by the compound payload, without the root name
length that classic NBT includes.

To assemble the configuration `registry_data` packet codec, each registry is
written as a compound keyed by its name containing two fields: `type` (string,
the registry name) and `value` (list of compounds). Each list element is a
compound with `name` (string), `id` (int, index in list order), and `element`
(the stored anonymous NBT compound re-labeled as a named compound element). The
final codec is an anonymous root compound containing all registries.

The pack must contain no trailing bytes after the registry section.

## Fixtures

- `crates/talon-data/assets/legacy_v1.talon` — legacy v1 (`TALN`) fixture.
- `crates/talon-data/assets/v779.talon` — v2 (`TAL2`) fixture generated from the
  minimal offline fixture registry.
- `crates/talon-data/assets/v765.talon` — v3 (`TAL3`) fixture generated from
  `ruby/talon-pipeline/fixtures/minecraft_1_20_4_registry.json`, an offline
  1.20.4 (protocol 765) registry snapshot exported from the pinned
  `minecraft-data` package. Its block table covers the Talon palette subset and
  is not a complete Minecraft block registry; the registry codec entries cover
  the full 1.20.4 login codec exported by the pinned package.
