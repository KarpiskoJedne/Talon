'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { execFileSync } = require('node:child_process')

const repoRoot = path.resolve(__dirname, '../../..')
const script = path.join(__dirname, '../scripts/export-1-20-4-registry.js')
const fixture = path.join(repoRoot, 'ruby/talon-pipeline/fixtures/minecraft_1_20_4_registry.json')

test('checked-in 1.20.4 registry fixture is the deterministic export of pinned minecraft-data', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'talon-registry-export-'))
  try {
    const output = path.join(dir, 'registry.json')
    execFileSync(process.execPath, [script, output], { cwd: repoRoot, stdio: 'pipe' })
    assert.equal(fs.readFileSync(output, 'utf8'), fs.readFileSync(fixture, 'utf8'))

    const data = JSON.parse(fs.readFileSync(fixture, 'utf8'))
    assert.equal(data.fixture, true)
    assert.equal(data.protocol_range.min, 765)
    assert.equal(data.protocol_range.max, 765)
    assert.equal(data.data_version, 3700)
    assert.equal(data.blocks['minecraft:stone'], 1)
    assert.equal(data.blocks['minecraft:grass_block'], 9)
    assert.equal(data.entities['minecraft:zombie'].id, 120)
    assert.equal(data.registries.length, 6)
    assert.deepEqual(
      data.registries.map((registry) => registry.name),
      [
        'minecraft:trim_pattern',
        'minecraft:trim_material',
        'minecraft:chat_type',
        'minecraft:dimension_type',
        'minecraft:damage_type',
        'minecraft:worldgen/biome'
      ]
    )
    const dimensionType = data.registries.find((registry) => registry.name === 'minecraft:dimension_type')
    assert.equal(dimensionType.entries[0].name, 'minecraft:overworld')
    const nbt = Buffer.from(dimensionType.entries[0].nbt_base64, 'base64')
    assert.equal(nbt[0], 0x0a)
    assert.match(data.source.codec_sha256, /^[0-9a-f]{64}$/)
  } finally {
    fs.rmSync(dir, { recursive: true, force: true })
  }
})
