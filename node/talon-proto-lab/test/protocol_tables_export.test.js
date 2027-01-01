'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const minecraftData = require('minecraft-data')

const script = path.join(__dirname, '../scripts/export-protocol-tables.js')
const packetsDir = path.resolve(__dirname, '../../../data/protocol/packets')

test('extracts packet id maps for 1.9', () => {
  const { extractProtocolTables } = require(script)
  const versionData = minecraftData('1.9')
  const tables = extractProtocolTables(versionData)
  assert.deepEqual(tables.status.toClient, { 0: 'server_info', 1: 'ping' })
  assert.deepEqual(tables.status.toServer, { 0: 'ping_start', 1: 'ping' })
  assert.deepEqual(tables.login.toClient, {
    0: 'disconnect',
    1: 'encryption_begin',
    2: 'success',
    3: 'compress'
  })
  assert.equal(tables.play.toClient[0], 'spawn_entity')
  assert.equal(tables.play.toClient[1], 'spawn_entity_experience_orb')
  assert.equal(tables.play.toClient[2], 'spawn_entity_weather')
})

test('loadReleaseProxies picks one representative version per protocol', () => {
  const { loadReleaseProxies } = require(script)
  const proxies = loadReleaseProxies()
  assert.equal(proxies.get(107), '1.9')
  assert.equal(proxies.get(765), '1.20.4')
  assert.equal(proxies.get(779), '26.4.1')
})

test('checked-in packet tables cover every protocol available in minecraft-data', () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(packetsDir, 'manifest.json'), 'utf8'))
  assert.ok(manifest.exported.length > 40, 'expected most protocol tables to be exported')
  for (const entry of manifest.exported) {
    const file = path.join(packetsDir, `${entry.protocol}.json`)
    assert.ok(fs.existsSync(file), `missing ${file}`)
    const data = JSON.parse(fs.readFileSync(file, 'utf8'))
    assert.equal(data.protocol, entry.protocol)
    assert.equal(data.version, entry.version)
    assert.ok(data.states.play, `protocol ${entry.protocol} is missing play state`)
  }
  assert.deepEqual(manifest.missing.map((entry) => entry.protocol).sort((a, b) => a - b), [776, 777, 778, 779])
})
