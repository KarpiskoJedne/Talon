'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { resolveTarget, driverInfo } = require('../src')

test('resolves a supported release and protocol', () => {
  const target = resolveTarget({ version: '1.20.4' })
  assert.equal(target.supported, true)
  assert.equal(target.protocol, 765)
  assert.equal(target.driverVersion, '1.20.4')
  assert.equal(target.aliased, false)
  assert.equal(target.driver.name, 'minecraft-protocol')
  assert.match(target.driver.version, /^\d+\.\d+\.\d+/)
  assert.ok(target.driver.supportedVersions.includes('1.20.4'))
})

test('resolves patch-release aliases that share a protocol', () => {
  const target = resolveTarget({ version: '1.20.3' })
  assert.equal(target.requestedProtocol, 765)
  assert.equal(target.protocol, 765)
  assert.equal(target.driverVersion, '1.20.4')
  assert.equal(target.aliased, true)
  assert.equal(target.supported, true)
})

test('reports newest protocols as explicit driver gaps instead of passing', () => {
  const target = resolveTarget({ protocol: 779 })
  assert.equal(target.supported, false)
  assert.equal(target.protocol, 779)
  assert.equal(target.driverVersion, null)
  assert.match(target.reason, /^driver_gap:/)
  assert.match(target.reason, /779/)
})

test('reports unknown versions explicitly', () => {
  const target = resolveTarget({ version: 'not-a-version' })
  assert.equal(target.supported, false)
  assert.match(target.reason, /^unknown_version:/)
})

test('driver info lists supported versions', () => {
  const info = driverInfo()
  assert.equal(info.name, 'minecraft-protocol')
  assert.ok(info.supportedVersions.length >= 20)
  assert.ok(!info.supportedVersions.includes('26.4.1'))
})
