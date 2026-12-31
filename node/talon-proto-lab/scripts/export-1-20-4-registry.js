#!/usr/bin/env node
'use strict'

// Exports the protocol-765 (Minecraft 1.20.4) registry data from the pinned
// minecraft-data dependency into the offline JSON fixture consumed by the Ruby
// asset pipeline. The script only reads installed packages; it never touches
// the network.

const crypto = require('crypto')
const fs = require('fs')
const path = require('path')

const minecraftData = require('minecraft-data')
const minecraftProtocol = require('minecraft-protocol')
const nbt = require('prismarine-nbt')

const VERSION = '1.20.4'
const OUTPUT = process.argv[2] ||
  path.resolve(__dirname, '../../../ruby/talon-pipeline/fixtures/minecraft_1_20_4_registry.json')

// Default block state IDs for the palette used by the world core. In flattened
// protocols (1.13+) these IDs are global block state IDs, not block IDs.
const BLOCK_NAMES = [
  'air',
  'stone',
  'dirt',
  'grass_block',
  'sand',
  'gravel',
  'water',
  'bedrock',
  'coal_ore',
  'iron_ore',
  'oak_log',
  'oak_leaves',
  'oak_planks',
  'oak_wood',
  'glass'
]

const ENTITY_STATS = {
  zombie: { id: null, health: 20.0, attack_damage: 3.0, movement_speed: 0.23 },
  player: { id: null, health: 20.0, attack_damage: 1.0, movement_speed: 0.1 }
}

function anonymousCompoundFromValue (value) {
  const named = nbt.writeUncompressed({ type: 'compound', name: '', value }, 'big')
  if (named[0] !== 0x0a || named.readUInt16BE(1) !== 0) {
    throw new Error('expected an unnamed compound root')
  }
  // The 1.20.2+ network NBT format ("anonymousNbt") is a root tag type byte
  // followed by the payload, with no root name length.
  return Buffer.concat([named.subarray(0, 1), named.subarray(3)])
}

function namedCompoundFromAnonymous (anonymous) {
  if (anonymous[0] !== 0x0a) throw new Error('anonymous NBT must be a compound')
  return Buffer.concat([Buffer.from([0x0a, 0x00, 0x00]), anonymous.subarray(1)])
}

function exportRegistries (md) {
  const codec = md.loginPacket && md.loginPacket.dimensionCodec
  if (!codec || codec.type !== 'compound') {
    throw new Error('minecraft-data is missing the 1.20.4 login dimension codec')
  }

  const registries = []
  for (const [registryName, registryTag] of Object.entries(codec.value)) {
    const listTag = registryTag.value.value
    if (registryTag.type !== 'compound' || listTag.type !== 'list') {
      throw new Error(`unexpected codec layout for registry ${registryName}`)
    }
    const entries = []
    listTag.value.value.forEach((entry, index) => {
      if (entry.name.type !== 'string' || entry.element.type !== 'compound') {
        throw new Error(`unexpected entry layout in registry ${registryName}`)
      }
      if (typeof entry.id === 'object' && entry.id.value !== index) {
        throw new Error(`registry ${registryName} entry ${entry.name.value} has non-sequential id`)
      }
      entries.push({
        name: entry.name.value,
        nbt_base64: anonymousCompoundFromValue(entry.element.value).toString('base64')
      })
    })
    registries.push({ name: registryName, entries })
  }
  return registries
}

function reassembleCodec (registries) {
  const registryValues = {}
  for (const registry of registries) {
    const list = registry.entries.map((entry, index) => {
      const anonymous = Buffer.from(entry.nbt_base64, 'base64')
      const parsed = nbt.parseUncompressed(namedCompoundFromAnonymous(anonymous), 'big')
      return {
        name: { type: 'string', value: entry.name },
        id: { type: 'int', value: index },
        element: { type: 'compound', value: parsed.value }
      }
    })
    registryValues[registry.name] = {
      type: 'compound',
      value: {
        type: { type: 'string', value: registry.name },
        value: {
          type: 'list',
          value: { type: 'compound', value: list }
        }
      }
    }
  }
  return anonymousCompoundFromValue(registryValues)
}

function main () {
  const md = minecraftData(VERSION)
  const registries = exportRegistries(md)

  // Verify that the stored per-entry NBT reassembles into the exact codec the
  // pinned driver sends for a 1.20.4 configuration registry_data packet.
  const reassembled = reassembleCodec(registries)
  const serializer = minecraftProtocol.createSerializer({
    state: 'configuration',
    isServer: true,
    version: VERSION
  })
  const referencePacket = serializer.createPacketBuffer({
    name: 'registry_data',
    params: { codec: md.loginPacket.dimensionCodec }
  })
  const referenceCodec = referencePacket.subarray(1)
  if (!reassembled.equals(referenceCodec)) {
    throw new Error('reassembled registry codec does not match the reference serialization')
  }

  const blocks = {}
  for (const name of BLOCK_NAMES) {
    const block = md.blocksByName[name]
    if (!block) throw new Error(`missing 1.20.4 block ${name}`)
    blocks[`minecraft:${name}`] = block.defaultState
  }

  const entities = {}
  for (const [name, stats] of Object.entries(ENTITY_STATS)) {
    const entity = md.entitiesByName[name]
    if (!entity) throw new Error(`missing 1.20.4 entity ${name}`)
    entities[`minecraft:${name}`] = {
      id: entity.id,
      health: stats.health,
      attack_damage: stats.attack_damage,
      movement_speed: stats.movement_speed
    }
  }

  const fixture = {
    schema_version: 1,
    name: 'minecraft-1.20.4-registry-snapshot',
    description:
      'Offline protocol-765 (1.20.4) registry snapshot exported from the pinned minecraft-data package. ' +
      'Registries cover the full 1.20.4 login codec; the block list is the palette subset used by Talon.',
    fixture: true,
    protocol_range: { min: md.version.version, max: md.version.version },
    data_version: md.version.dataVersion,
    source: {
      package: 'minecraft-data',
      version: require('minecraft-data/package.json').version,
      minecraft_version: VERSION,
      export_script: 'node/talon-proto-lab/scripts/export-1-20-4-registry.js',
      codec_sha256: crypto.createHash('sha256').update(reassembled).digest('hex')
    },
    blocks,
    entities,
    mechanics: {
      gravity: 0.08,
      zombie_ai: 'pathfind_direct',
      wood_decay: true
    },
    modules: {
      'mechanic:gravity': {
        kind: 'mechanic',
        default_enabled: true,
        live_toggle: true,
        behavior: 'partial',
        config_schema: {
          type: 'object',
          properties: {
            multiplier: { type: 'number', default: 0.08 }
          }
        }
      }
    },
    registries
  }

  fs.mkdirSync(path.dirname(OUTPUT), { recursive: true })
  fs.writeFileSync(OUTPUT, `${JSON.stringify(fixture, null, 2)}\n`)
  const totalEntries = registries.reduce((sum, registry) => sum + registry.entries.length, 0)
  console.log(
    `Wrote ${path.relative(process.cwd(), OUTPUT)}: ${Object.keys(blocks).length} blocks, ` +
    `${registries.length} registries, ${totalEntries} entries, ` +
    `codec sha256 ${fixture.source.codec_sha256}`
  )
}

main()
