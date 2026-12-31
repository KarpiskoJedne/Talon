'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { loginProbe, statusProbe } = require('../src')
const { startStubServer } = require('./helpers')

test('status probe reads version, protocol, and motd from an oracle server', async (t) => {
  const stub = await startStubServer({ motd: 'Talon status stub' })
  t.after(() => stub.close())

  const result = await statusProbe({
    host: stub.host,
    port: stub.port,
    version: '1.20.4',
    expectProtocol: 765
  })
  assert.equal(result.ok, true)
  assert.equal(result.classification, 'pass')
  assert.equal(result.observedProtocol, 765)
  assert.equal(result.response.version.name, '1.20.4')
  assert.equal(result.response.description.text, 'Talon status stub')
})

test('status probe detects protocol mismatches', async (t) => {
  const stub = await startStubServer()
  t.after(() => stub.close())

  const result = await statusProbe({
    host: stub.host,
    port: stub.port,
    version: '1.20.4',
    expectProtocol: 766
  })
  assert.equal(result.ok, false)
  assert.equal(result.classification, 'protocol_mismatch')
  assert.equal(result.observedProtocol, 765)
})

test('status probe reports driver gaps for unsupported protocols', async () => {
  const result = await statusProbe({
    host: '127.0.0.1',
    port: 1,
    protocol: 779,
    timeoutMs: 500
  })
  assert.equal(result.ok, false)
  assert.equal(result.classification, 'driver_gap')
  assert.equal(result.unsupported, true)
  assert.match(result.reason, /minecraft-protocol/)
})

test('login probe reaches login success and optionally PLAY', async (t) => {
  const stub = await startStubServer()
  t.after(() => stub.close())

  const loginOnly = await loginProbe({
    host: stub.host,
    port: stub.port,
    version: '1.20.4',
    username: 'TalonProbe',
    timeoutMs: 5000
  })
  assert.equal(loginOnly.ok, true, JSON.stringify(loginOnly))
  assert.equal(loginOnly.classification, 'pass')
  assert.equal(loginOnly.loginSuccess.username, 'TalonProbe')

  const play = await loginProbe({
    host: stub.host,
    port: stub.port,
    version: '1.20.4',
    username: 'TalonProbe',
    waitForPlay: true,
    timeoutMs: 5000
  })
  assert.equal(play.ok, true, JSON.stringify(play))
  assert.equal(play.reachedPlay, true, JSON.stringify(play))
})

test('login probe waits for an initial chunk batch when requested', async (t) => {
  const stub = await startStubServer()
  t.after(() => stub.close())

  const result = await loginProbe({
    host: stub.host,
    port: stub.port,
    version: '1.20.4',
    username: 'TalonProbe',
    waitForChunks: true,
    timeoutMs: 800
  })
  assert.equal(result.ok, false)
  assert.equal(result.classification, 'failed')
  assert.equal(result.timedOut, true)
  assert.match(result.error, /timed out after 800ms after receiving 0 chunks/)
  assert.equal(result.chunks.received, 0)
})

test('login probe fails cleanly when nothing listens', async () => {
  const result = await loginProbe({
    host: '127.0.0.1',
    port: 1,
    version: '1.20.4',
    timeoutMs: 1500
  })
  assert.equal(result.ok, false)
  assert.equal(result.classification, 'failed')
  assert.ok(result.error)
})
