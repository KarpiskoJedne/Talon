'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const fs = require('fs')
const os = require('os')
const path = require('path')
const crypto = require('crypto')
const { execFileSync } = require('child_process')

const repoRoot = path.resolve(__dirname, '../../..')
const script = path.join(__dirname, '../scripts/export-vanilla-files.js')
const zipLib = require(path.join(__dirname, '../scripts/lib/zip.js'))
const fixtureJar = path.join(__dirname, '../fixtures/vanilla-sample.jar')

test('zip reader lists and extracts jar entries', () => {
  const buffer = fs.readFileSync(fixtureJar)
  const entries = zipLib.listZipEntries(buffer)
  assert.equal(entries.length, 3)
  const entry = entries.find((candidate) => candidate.name === 'data/minecraft/advancement/adventure/root.json')
  assert.ok(entry, 'expected the advancement json entry')
  assert.equal(entry.method, 8)
  const content = zipLib.readZipEntry(buffer, entry)
  assert.equal(content.toString('utf8'), '{"root": true}')
})

test('export script copies every vanilla file and records modules', () => {
  const outputDir = fs.mkdtempSync(path.join(os.tmpdir(), 'talon-vanilla-export-'))
  execFileSync(process.execPath, [script, '--version', '1.9', '--jar', fixtureJar, '--output', outputDir], {
    cwd: repoRoot,
    stdio: 'pipe'
  })
  const manifest = JSON.parse(fs.readFileSync(path.join(outputDir, 'vanilla_files.json'), 'utf8'))
  assert.equal(manifest.version, '1.9')
  assert.equal(manifest.protocol, 107)
  assert.equal(manifest.files.length, 3)
  assert.deepEqual(
    manifest.files.map((file) => file.path).sort(),
    ['.mcassetsroot', 'minecraft/advancement/adventure/root.json', 'minecraft/loot_table/test.json']
  )
  assert.ok(manifest.modules['vanilla:.mcassetsroot'])
  assert.ok(manifest.modules['vanilla:minecraft/advancement/adventure/root.json'])
  assert.equal(fs.readFileSync(path.join(outputDir, '.mcassetsroot')).length, 0)
  assert.equal(
    fs.readFileSync(path.join(outputDir, 'minecraft/advancement/adventure/root.json')).toString('utf8'),
    '{"root": true}'
  )
  assert.equal(
    fs.readFileSync(path.join(outputDir, 'minecraft/loot_table/test.json')).toString('utf8'),
    '{"type": "minecraft:generic"}'
  )
})

test('checked-in vanilla files for 26.1.2 are complete and hashed', () => {
  const manifestPath = path.join(repoRoot, 'data/vanilla/26.1.2/vanilla_files.json')
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))
  assert.equal(manifest.version, '26.1.2')
  assert.equal(manifest.protocol, 775)
  assert.ok(manifest.files.length > 8000, 'expected the full 26.1.2 data file set')
  assert.equal(Object.keys(manifest.modules).length, manifest.files.length)
  for (const file of manifest.files) {
    const absolute = path.join(repoRoot, 'data/vanilla/26.1.2', file.path)
    assert.ok(fs.existsSync(absolute), 'missing copied file ' + file.path)
    const content = fs.readFileSync(absolute)
    assert.equal(content.length, file.size, 'size mismatch for ' + file.path)
    assert.equal(crypto.createHash('sha256').update(content).digest('hex'), file.sha256, 'sha mismatch for ' + file.path)
  }
  for (const file of manifest.files) {
    assert.ok(manifest.modules['vanilla:' + file.path], 'missing module for ' + file.path)
  }
})
