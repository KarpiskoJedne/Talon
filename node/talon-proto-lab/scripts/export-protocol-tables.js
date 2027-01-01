#!/usr/bin/env node
'use strict'

// Exports per-protocol packet ID maps (id -> packet name) for the states
// handshaking, status, login, configuration, play, and directions
// toClient/toServer, using the pinned minecraft-data dependency or raw
// protocol.json files (--protocol-json). The script only reads local
// inputs; it never touches the network.

const fs = require('fs')
const path = require('path')
const minecraftData = require('minecraft-data')

const RELEASES_PATH = path.resolve(__dirname, '../../../data/protocol/historical_releases.json')
const OUTPUT_DIR = path.resolve(__dirname, '../../../data/protocol/packets')

const STATES = ['handshaking', 'status', 'login', 'configuration', 'play']
const DIRECTIONS = ['toClient', 'toServer']

// Extracts the id -> name map from the `packet` container of a state and
// direction. The container looks like:
// ["container", [{ name: "name", type: ["mapper", { type: "varint", mappings: { "0x00": "..." } }] }]]
function extractPacketIdMap(versionData, state, direction) {
  const stateDir = versionData.protocol[state] && versionData.protocol[state][direction]
  if (!stateDir || !stateDir.types || !stateDir.types.packet) return null
  const container = stateDir.types.packet[1]
  if (!Array.isArray(container) || container.length === 0) return null
  const entry = container[0]
  if (!entry || !Array.isArray(entry.type) || entry.type[0] !== 'mapper') return null
  const spec = entry.type[1]
  if (!spec || !spec.mappings) return null
  const map = {}
  for (const [hex, name] of Object.entries(spec.mappings)) {
    const id = parseInt(hex, 16)
    if (!Number.isInteger(id)) continue
    map[id] = name
  }
  return map
}

// Builds { state: { toClient: {id: name}, toServer: {...} } } from a
// version data object.
function extractProtocolTables(versionData) {
  const tables = {}
  for (const state of STATES) {
    tables[state] = {}
    for (const direction of DIRECTIONS) {
      const map = extractPacketIdMap(versionData, state, direction)
      if (map) tables[state][direction] = map
    }
  }
  return tables
}

// Reads the release list and picks one representative version per
// protocol number (first occurrence wins).
function loadReleaseProxies() {
  const releases = JSON.parse(fs.readFileSync(RELEASES_PATH, 'utf8'))
  const byProtocol = new Map()
  for (const release of releases.releases) {
    if (!byProtocol.has(release.protocol)) byProtocol.set(release.protocol, release.version)
  }
  return byProtocol
}

function parseArgs(argv) {
  const args = {}
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--version') {
      args.version = argv[++i]
    } else if (arg === '--protocol-json') {
      args.protocolJson = (args.protocolJson || []).concat(argv[++i])
    } else {
      throw new Error('unknown argument ' + arg)
    }
  }
  if (!args.version && !(args.protocolJson && args.protocolJson.length)) {
    throw new Error('--version or --protocol-json is required')
  }
  return args
}

// Loads a raw protocol.json (as found in the minecraft-data git branches,
// for example pc_26_2) and adapts it to the versionData shape used by
// extractProtocolTables.
function protocolDataFromJsonFile(filePath) {
  const data = JSON.parse(fs.readFileSync(filePath, 'utf8'))
  const versionData = { protocol: {} }
  for (const state of STATES) {
    if (data[state]) versionData.protocol[state] = data[state]
  }
  return versionData
}

function main() {
  const args = parseArgs(process.argv.slice(2))
  const byProtocol = loadReleaseProxies()
  fs.mkdirSync(OUTPUT_DIR, { recursive: true })
  const exported = []
  const missing = []
  const extraVersionData = {}
  for (const filePath of args.protocolJson || []) {
    const version = path.basename(filePath, '.json')
    extraVersionData[version] = { version, versionData: protocolDataFromJsonFile(filePath) }
  }
  for (const [protocol, version] of byProtocol) {
    let versionData
    if (extraVersionData[version]) {
      versionData = extraVersionData[version].versionData
    } else {
      try {
        versionData = minecraftData(version)
        if (!versionData || !versionData.protocol) {
          throw new Error('no protocol data for version ' + version)
        }
      } catch (error) {
        missing.push({ protocol, version, reason: String(error && error.message ? error.message : error) })
        continue
      }
    }
    let tables
    try {
      tables = extractProtocolTables(versionData)
    } catch (error) {
      missing.push({ protocol, version, reason: String(error && error.message ? error.message : error) })
      continue
    }
    const output = { protocol, version, states: tables }
    const outputPath = path.join(OUTPUT_DIR, `${protocol}.json`)
    fs.writeFileSync(outputPath, `${JSON.stringify(output, null, 2)}\n`)
    exported.push({ protocol, version })
  }
  const manifest = { exported, missing }
  fs.writeFileSync(path.join(OUTPUT_DIR, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`)
  console.log(`Exported ${exported.length} protocol tables to ${OUTPUT_DIR}`)
  if (missing.length > 0) {
    console.log(`Missing ${missing.length} protocol versions:`)
    for (const entry of missing) console.log(`  protocol ${entry.protocol} (${entry.version}): ${entry.reason}`)
  }
}

module.exports = { extractPacketIdMap, extractProtocolTables, loadReleaseProxies, parseArgs, protocolDataFromJsonFile }

if (require.main === module) {
  main()
}
