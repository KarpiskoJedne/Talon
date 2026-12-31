'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { execFile } = require('node:child_process')
const { promisify } = require('node:util')
const path = require('node:path')

const execFileAsync = promisify(execFile)
const driver = path.join(__dirname, '..', 'bin', 'talon-driver.js')

test('driver CLI reports installed capabilities without a target', async () => {
  const { stdout } = await execFileAsync(process.execPath, [driver, 'capabilities'])
  const result = JSON.parse(stdout)
  assert.equal(result.ok, true)
  assert.equal(result.operation, 'capabilities')
  assert.equal(result.driver.name, 'minecraft-protocol')
  assert.equal(result.driver.version, '1.68.0')
  assert.ok(result.driver.supportedVersions.includes('1.20.4'))
  assert.ok(!result.driver.supportedVersions.includes('26.4.1'))
})

test('driver CLI exits 2 for a driver gap and still emits JSON', async () => {
  await assert.rejects(
    execFileAsync(process.execPath, [
      driver,
      'status',
      '--host', '127.0.0.1',
      '--port', '1',
      '--protocol', '779',
      '--timeout', '200'
    ]),
    (error) => {
      assert.equal(error.code, 2)
      const result = JSON.parse(error.stdout)
      assert.equal(result.classification, 'driver_gap')
      assert.equal(result.ok, false)
      return true
    }
  )
})
