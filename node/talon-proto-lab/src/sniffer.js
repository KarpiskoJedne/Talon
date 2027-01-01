'use strict'

const zlib = require('zlib')
const minecraftData = require('minecraft-data')
const { readString, readVarInt } = require('./varint')
const { releaseForProtocol, supportedForProtocol } = require('./versions')

const MAX_FRAME_LENGTH = 2 * 1024 * 1024 + 1024
const MAX_UNCOMPRESSED = 2 * 1024 * 1024
const MAX_STRING_BYTES = 32767 * 4

const FALLBACK_NAMES = {
  handshaking: {
    c2s: { 0x00: 'set_protocol' }
  },
  status: {
    c2s: { 0x00: 'ping_start', 0x01: 'ping' },
    s2c: { 0x00: 'server_info', 0x01: 'ping' }
  },
  login: {
    c2s: {
      0x00: 'login_start',
      0x01: 'encryption_begin',
      0x02: 'login_plugin_response',
      0x03: 'login_acknowledged'
    },
    s2c: {
      0x00: 'disconnect',
      0x01: 'encryption_begin',
      0x02: 'success',
      0x03: 'compress',
      0x04: 'login_plugin_request'
    }
  }
}

function nowIso () {
  return new Date().toISOString()
}

function sixel (id) {
  return '0x' + Number(id).toString(16)
}

function findMappings (packetType) {
  if (!packetType) return null
  if (Array.isArray(packetType)) {
    for (const item of packetType) {
      const found = findMappings(item)
      if (found) return found
    }
    return null
  }
  if (typeof packetType !== 'object') return null
  if (packetType.mappings && typeof packetType.mappings === 'object') {
    return packetType.mappings
  }
  for (const value of Object.values(packetType)) {
    const found = findMappings(value)
    if (found) return found
  }
  return null
}

class PacketNameTable {
  constructor () {
    this.cache = new Map()
  }

  mappingsFor (version, state, direction) {
    const key = `${version}|${state}|${direction}`
    if (this.cache.has(key)) return this.cache.get(key)
    let mappings = null
    try {
      const data = minecraftData(version)
      const packetType = data?.protocol?.[state]?.[direction === 'c2s' ? 'toServer' : 'toClient']?.types?.packet
      mappings = findMappings(packetType)
    } catch (_) {
      mappings = null
    }
    this.cache.set(key, mappings || null)
    return mappings || null
  }

  lookup (version, state, direction, id) {
    if (version) {
      const mappings = this.mappingsFor(version, state, direction)
      if (mappings) {
        const keys = [sixel(id), '0x' + Number(id).toString(16).padStart(2, '0'), String(id)]
        for (const key of keys) {
          if (Object.prototype.hasOwnProperty.call(mappings, key)) return mappings[key]
        }
      }
    }
    return FALLBACK_NAMES[state]?.[direction]?.[id] || null
  }
}

class ProtocolSniffer {
  constructor (options = {}) {
    this.onEvent = options.onEvent || (() => {})
    this.nameTable = options.nameTable || new PacketNameTable()
    this.protocolNumber = null
    this.protocolVersion = null
    this.compressionThreshold = null
    this.c2sState = 'handshaking'
    this.s2cState = 'handshaking'
    this.buffers = { c2s: Buffer.alloc(0), s2c: Buffer.alloc(0) }
    this.packetCount = 0
    this.errors = 0
  }

  setProtocol (protocolNumber) {
    this.protocolNumber = protocolNumber
    const supported = supportedForProtocol(protocolNumber)
    const release = releaseForProtocol(protocolNumber)
    this.protocolVersion = supported?.version || release?.minecraftVersion || null
  }

  push (direction, chunk) {
    if (!Buffer.isBuffer(chunk)) chunk = Buffer.from(chunk)
    this.buffers[direction] = Buffer.concat([this.buffers[direction], chunk])
    while (true) {
      let outcome
      try {
        outcome = this.decodeFrame(direction)
      } catch (error) {
        this.errors += 1
        this.buffers[direction] = Buffer.alloc(0)
        this.emit({ kind: 'parse_error', direction, error: String(error.message || error) })
        return
      }
      if (!outcome) return
      this.processFrame(direction, outcome)
    }
  }

  decodeFrame (direction) {
    const buffer = this.buffers[direction]
    const length = readVarInt(buffer, 0)
    if (!length) return null
    const outerLength = length.value
    if (outerLength <= 0 || outerLength > MAX_FRAME_LENGTH) {
      throw new Error(`invalid frame length ${outerLength}`)
    }
    const frameEnd = length.bytes + outerLength
    if (buffer.length < frameEnd) return null

    const frame = buffer.subarray(length.bytes, frameEnd)
    this.buffers[direction] = buffer.subarray(frameEnd)

    let inner = frame
    let compressed = false
    let declaredLength = null
    if (this.compressionThreshold !== null) {
      const declared = readVarInt(frame, 0)
      if (!declared) throw new Error('truncated compression header')
      declaredLength = declared.signed
      const rest = frame.subarray(declared.bytes)
      if (declaredLength === 0) {
        inner = rest
      } else {
        if (declaredLength < 0 || declaredLength > MAX_UNCOMPRESSED) {
          throw new Error(`invalid uncompressed length ${declaredLength}`)
        }
        compressed = true
        inner = zlib.inflateSync(rest)
        if (inner.length !== declaredLength) {
          throw new Error(`inflated length ${inner.length} does not match declared ${declaredLength}`)
        }
      }
    }

    const packetId = readVarInt(inner, 0)
    if (!packetId) throw new Error('frame has no packet id')
    const id = packetId.value
    const payload = inner.subarray(packetId.bytes)
    return {
      id,
      payload,
      inner,
      compressed,
      outerLength,
      declaredLength
    }
  }

  processFrame (direction, frame) {
    const state = direction === 'c2s' ? this.c2sState : this.s2cState
    const id = frame.id
    const payload = frame.payload
    let name = this.nameTable.lookup(this.protocolVersion, state, direction, id)
    let summary = null

    if (state === 'handshaking' && direction === 'c2s' && id === 0x00) {
      name = 'set_protocol'
      try {
        const protocol = readVarInt(payload, 0)
        const address = protocol ? readString(payload, protocol.bytes, 255 * 4) : null
        if (protocol && address) {
          const portOffset = protocol.bytes + address.bytes
          if (payload.length < portOffset + 3) throw new Error('truncated handshake')
          const serverPort = payload.readUInt16BE(portOffset)
          const nextState = readVarInt(payload, portOffset + 2)
          if (!nextState) throw new Error('truncated handshake next state')
          this.setProtocol(protocol.value)
          const next = nextState.value
          const nextLabel = next === 1 ? 'status' : next === 2 ? 'login' : `unknown(${next})`
          this.c2sState = nextLabel
          this.s2cState = nextLabel
          summary = {
            protocolVersion: protocol.value,
            serverAddress: address.value,
            serverPort,
            nextState: next
          }
        }
      } catch (error) {
        summary = { parseError: String(error.message || error) }
      }
    } else if (state === 'status' && direction === 's2c' && name === 'server_info') {
      try {
        const json = readString(payload, 0, MAX_STRING_BYTES)
        if (json) {
          const parsed = JSON.parse(json.value)
          summary = {
            version: parsed.version || null,
            players: parsed.players
              ? {
                  max: parsed.players.max ?? null,
                  online: parsed.players.online ?? null
                }
              : null
          }
        }
      } catch (error) {
        summary = { parseError: String(error.message || error) }
      }
    } else if (state === 'login' && direction === 'c2s' && (name === 'login_start' || id === 0x00)) {
      try {
        const username = readString(payload, 0, 16 * 4)
        if (username) summary = { username: username.value }
      } catch (error) {
        summary = { parseError: String(error.message || error) }
      }
    } else if (state === 'login' && direction === 's2c' && (name === 'compress' || (!name && id === 0x03))) {
      name = 'compress'
      try {
        const threshold = readVarInt(payload, 0)
        if (threshold) {
          this.compressionThreshold = threshold.signed >= 0 ? threshold.signed : null
          summary = { threshold: threshold.signed }
        }
      } catch (error) {
        summary = { parseError: String(error.message || error) }
      }
    }

    const event = {
      kind: 'packet',
      ts: nowIso(),
      direction,
      state,
      id,
      idHex: sixel(id),
      name,
      size: frame.inner.length,
      wireSize: frame.outerLength,
      compressed: frame.compressed,
      protocolNumber: this.protocolNumber,
      protocolVersion: this.protocolVersion
    }
    if (name === null && this.protocolVersion) {
      // Packet ids that no protocol table knows are explicit driver
      // gaps (proto-lab convention), never silent.
      const expectedUnnamed =
        (state === 'login' && direction === 'c2s' && id === 0x00) ||
        (state === 'login' && direction === 's2c' && (id === 0x02 || id === 0x03))
      if (!expectedUnnamed) {
        event.classification = 'driver_gap'
        event.reason = `unknown packet id ${id} (0x${id.toString(16)}) in protocol ${this.protocolVersion} state ${state}`
      }
    }
    if (summary) event.summary = summary
    this.packetCount += 1

    this.applyTransitions(direction, state, id, name, payload)
    this.emit(event)
  }

  applyTransitions (direction, state, id, name, payload) {
    const protocol = this.protocolNumber ?? 0

    if (state === 'login' && direction === 's2c' && (name === 'success' || (!name && id === 0x02))) {
      if (protocol >= 764) {
        // 1.20.2+: server sends login success, client acknowledges it, then
        // both sides enter the configuration state.
        this.s2cState = 'configuration'
      } else {
        this.c2sState = 'play'
        this.s2cState = 'play'
      }
      return
    }

    if (state === 'login' && direction === 'c2s' && protocol >= 764 && (name === 'login_acknowledged' || id === 0x03)) {
      this.c2sState = 'configuration'
      return
    }

    if (state === 'configuration' && name === 'finish_configuration') {
      this.c2sState = 'play'
      this.s2cState = 'play'
      return
    }

    if (state === 'play' && direction === 's2c' && name === 'start_configuration') {
      this.c2sState = 'configuration'
      this.s2cState = 'configuration'
    }
  }

  emit (event) {
    try {
      this.onEvent(event)
    } catch (_) {
      // A tap observer must never break packet proxying.
    }
  }

  snapshot () {
    return {
      protocolNumber: this.protocolNumber,
      protocolVersion: this.protocolVersion,
      compressionThreshold: this.compressionThreshold,
      c2sState: this.c2sState,
      s2cState: this.s2cState,
      packetCount: this.packetCount,
      errors: this.errors
    }
  }
}

module.exports = { FALLBACK_NAMES, PacketNameTable, ProtocolSniffer, findMappings }
