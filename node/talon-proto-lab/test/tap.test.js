'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const { createTap, loginProbe, statusProbe } = require('../src')
const { startStubServer } = require('./helpers')

test('tap proxies status traffic and records protocol-aware events', async (t) => {
  const stub = await startStubServer({ motd: 'Tap status target' })
  t.after(() => stub.close())
  const tap = createTap({
    listenPort: 0,
    targetHost: stub.host,
    targetPort: stub.port
  })
  const address = await tap.listen()
  t.after(() => tap.close())

  const result = await statusProbe({
    host: '127.0.0.1',
    port: address.port,
    version: '1.20.4',
    expectProtocol: 765
  })
  assert.equal(result.ok, true, JSON.stringify(result))
  assert.equal(result.response.description.text, 'Tap status target')

  const packets = tap.events.filter((event) => event.kind === 'packet')
  const names = packets.map((event) => event.name)
  assert.ok(names.includes('set_protocol'), names.join(','))
  assert.ok(names.includes('ping_start'), names.join(','))
  assert.ok(names.includes('server_info'), names.join(','))
  const handshake = packets.find((event) => event.name === 'set_protocol')
  assert.equal(handshake.summary.protocolVersion, 765)
  assert.equal(handshake.protocolVersion, '1.20.4')
  const info = packets.find((event) => event.name === 'server_info')
  assert.equal(info.summary.version.protocol, 765)
  const snapshot = tap.sniffer.snapshot()
  assert.equal(snapshot.protocolNumber, 765)
  assert.equal(snapshot.errors, 0)
})

test('tap proxies compressed login and configuration into PLAY', async (t) => {
  const stub = await startStubServer()
  t.after(() => stub.close())
  const tap = createTap({
    listenPort: 0,
    targetHost: stub.host,
    targetPort: stub.port
  })
  const address = await tap.listen()
  t.after(() => tap.close())

  const result = await loginProbe({
    host: '127.0.0.1',
    port: address.port,
    version: '1.20.4',
    username: 'TapProbe',
    waitForPlay: true,
    timeoutMs: 5000
  })
  assert.equal(result.ok, true, JSON.stringify(result))
  assert.equal(result.reachedPlay, true)

  const packets = tap.events.filter((event) => event.kind === 'packet')
  const names = packets.map((event) => event.name)
  assert.ok(names.includes('login_start'), names.join(','))
  assert.ok(names.includes('compress'), names.join(','))
  assert.ok(names.includes('success'), names.join(','))
  assert.ok(names.includes('login_acknowledged'), names.join(','))
  assert.ok(names.includes('finish_configuration'), names.join(','))
  assert.equal(packets[0].summary.protocolVersion, 765)
  assert.ok(packets.some((event) => event.compressed), 'expected compressed packets')

  const snapshot = tap.sniffer.snapshot()
  assert.equal(snapshot.compressionThreshold, 256)
  assert.equal(snapshot.c2sState, 'play')
  assert.equal(snapshot.s2cState, 'play')
  assert.equal(snapshot.errors, 0)
})
