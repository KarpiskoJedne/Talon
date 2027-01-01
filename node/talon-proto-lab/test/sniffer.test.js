'use strict'

const test = require('node:test')
const assert = require('node:assert/strict')
const zlib = require('zlib')
const { ProtocolSniffer, readVarInt, writeVarInt } = require('../src')

function frame (id, payload) {
  const body = Buffer.concat([writeVarInt(id), payload])
  return Buffer.concat([writeVarInt(body.length), body])
}

function handleString (value) {
  const bytes = Buffer.from(value, 'utf8')
  return Buffer.concat([writeVarInt(bytes.length), bytes])
}

function handshakePayload (protocol, address, port, nextState) {
  const portBytes = Buffer.alloc(2)
  portBytes.writeUInt16BE(port)
  return Buffer.concat([
    writeVarInt(protocol),
    handleString(address),
    portBytes,
    writeVarInt(nextState)
  ])
}

test('varint reader handles complete and truncated input', () => {
  const encoded = writeVarInt(765)
  assert.deepEqual(readVarInt(encoded), { value: 765, signed: 765, bytes: 2 })
  assert.equal(readVarInt(encoded.subarray(0, 1)), null)
  assert.throws(() => readVarInt(Buffer.from([0x80, 0x80, 0x80, 0x80, 0x80, 0x01])), /five bytes/)
})

test('sniffer decodes handshake and status exchange', () => {
  const events = []
  const sniffer = new ProtocolSniffer({ onEvent: (event) => events.push(event) })

  const handshake = frame(0x00, handshakePayload(765, 'localhost', 25565, 1))
  // Split across arbitrary chunks to verify streaming reassembly.
  sniffer.push('c2s', handshake.subarray(0, 3))
  sniffer.push('c2s', handshake.subarray(3))
  sniffer.push('c2s', frame(0x00, Buffer.alloc(0)))

  const status = JSON.stringify({
    version: { name: '1.20.4', protocol: 765 },
    players: { max: 20, online: 0 },
    description: { text: 'stub' }
  })
  sniffer.push('s2c', frame(0x00, handleString(status)))

  assert.equal(events.length, 3)
  assert.equal(events[0].name, 'set_protocol')
  assert.equal(events[0].summary.protocolVersion, 765)
  assert.equal(events[0].summary.serverPort, 25565)
  assert.equal(events[0].summary.nextState, 1)
  assert.equal(events[1].name, 'ping_start')
  assert.equal(events[1].state, 'status')
  assert.equal(events[2].name, 'server_info')
  assert.equal(events[2].summary.version.protocol, 765)
  assert.equal(events[2].summary.players.max, 20)
  assert.equal(events[2].summary.version.name, '1.20.4')
  assert.deepEqual(sniffer.snapshot(), {
    protocolNumber: 765,
    protocolVersion: '1.20.4',
    compressionThreshold: null,
    c2sState: 'status',
    s2cState: 'status',
    packetCount: 3,
    errors: 0
  })
})

test('sniffer handles compression and login to configuration transition', () => {
  const events = []
  const sniffer = new ProtocolSniffer({ onEvent: (event) => events.push(event) })
  sniffer.push('c2s', frame(0x00, handshakePayload(765, 'localhost', 25565, 2)))
  sniffer.push('c2s', frame(0x00, handleString('Steve')))

  // Uncompressed set-compression packet (threshold 16).
  sniffer.push('s2c', frame(0x03, writeVarInt(16)))

  // Compressed login success: dataLength nonzero + zlib(packet id + payload).
  const successPayload = Buffer.concat([writeVarInt(0x02), handleString('steve')])
  const compressed = zlib.deflateSync(successPayload)
  const body = Buffer.concat([writeVarInt(successPayload.length), compressed])
  sniffer.push('s2c', Buffer.concat([writeVarInt(body.length), body]))
  // Once compression is active, an uncompressed packet still carries a zero
  // data-length VarInt inside the frame body.
  const ackBody = Buffer.concat([writeVarInt(0), writeVarInt(0x03)])
  sniffer.push('c2s', Buffer.concat([writeVarInt(ackBody.length), ackBody]))

  assert.equal(events[0].name, 'set_protocol')
  assert.equal(events[1].name, 'login_start')
  assert.equal(events[1].summary.username, 'Steve')
  assert.equal(events[2].name, 'compress')
  assert.equal(events[2].summary.threshold, 16)
  assert.equal(events[3].name, 'success')
  assert.equal(events[3].compressed, true)
  assert.equal(events[4].name, 'login_acknowledged')
  assert.equal(sniffer.snapshot().c2sState, 'configuration')
  assert.equal(sniffer.snapshot().s2cState, 'configuration')
})

test('sniffer keeps working for unknown protocol versions without guessing names', () => {
  const events = []
  const sniffer = new ProtocolSniffer({ onEvent: (event) => events.push(event) })
  sniffer.push('c2s', frame(0x00, handshakePayload(779, 'localhost', 25565, 1)))
  assert.equal(events[0].summary.protocolVersion, 779)
  assert.equal(events[0].protocolVersion, null)
  sniffer.push('c2s', frame(0x00, Buffer.alloc(0)))
  assert.equal(events[1].id, 0)
  assert.equal(events[1].state, 'status')
})

test('sniffer reports unknown packet ids as driver_gap', () => {
  const events = []
  const sniffer = new ProtocolSniffer({ onEvent: (event) => events.push(event) })
  sniffer.push('c2s', frame(0x00, handshakePayload(765, 'localhost', 25565, 1)))
  // Status s2c packet id 0x7F is not in the protocol table.
  sniffer.push('s2c', frame(0x7F, Buffer.alloc(0)))
  assert.equal(events.length, 2)
  assert.equal(events[1].name, null)
  assert.equal(events[1].classification, 'driver_gap')
  assert.match(events[1].reason, /unknown packet id 127/)
})
