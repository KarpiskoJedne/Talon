'use strict'

const net = require('net')
const { ProtocolSniffer } = require('./sniffer')

/**
 * Starts a protocol-aware TCP man-in-the-middle tap.
 *
 * Bytes are forwarded unchanged in both directions; each TCP connection gets
 * its own bounded parser (so compression/state never leaks between clients)
 * and parsed frame metadata is emitted as JSON-friendly events.
 */
function createTap (options = {}) {
  const listenHost = options.listenHost || '127.0.0.1'
  const listenPort = options.listenPort ?? 0
  const targetHost = options.targetHost || '127.0.0.1'
  const targetPort = Number(options.targetPort ?? 25565)
  const events = []
  const sniffers = []
  const sockets = new Set()
  let nextConnectionId = 1
  let latestSniffer = null

  const emit = (event) => {
    events.push(event)
    if (options.onEvent) {
      try {
        options.onEvent(event)
      } catch (_) {
        // Ignore observer failures.
      }
    }
  }

  const server = net.createServer((client) => {
    const connectionId = nextConnectionId++
    const sniffer = new ProtocolSniffer({
      onEvent: (event) => emit({ ...event, connectionId })
    })
    sniffers.push(sniffer)
    latestSniffer = sniffer

    const upstream = net.connect({ host: targetHost, port: targetPort })
    sockets.add(client)
    sockets.add(upstream)
    let closed = false

    const teardown = (source) => {
      if (closed) return
      closed = true
      sockets.delete(client)
      sockets.delete(upstream)
      if (source === 'client') upstream.destroy()
      else client.destroy()
      if (options.onConnectionClose) {
        try {
          options.onConnectionClose(sniffer.snapshot(), connectionId)
        } catch (_) {
          // Ignore observer failures.
        }
      }
    }

    client.on('data', (chunk) => {
      sniffer.push('c2s', chunk)
      upstream.write(chunk)
    })
    upstream.on('data', (chunk) => {
      sniffer.push('s2c', chunk)
      client.write(chunk)
    })
    client.on('end', () => {
      if (!upstream.destroyed) upstream.end()
      teardown('client')
    })
    upstream.on('end', () => {
      if (!client.destroyed) client.end()
      teardown('upstream')
    })
    client.on('close', () => teardown('client'))
    upstream.on('close', () => teardown('upstream'))
    client.on('error', () => teardown('client'))
    upstream.on('error', (error) => {
      emit({
        kind: 'connection_error',
        ts: new Date().toISOString(),
        connectionId,
        error: String(error.message || error)
      })
      teardown('upstream')
    })
  })

  return {
    server,
    sniffers,
    events,
    get sniffer () {
      return latestSniffer
    },
    snapshot () {
      const snapshot = {
        protocolNumber: null,
        protocolVersion: null,
        compressionThreshold: null,
        c2sState: 'handshaking',
        s2cState: 'handshaking',
        packetCount: 0,
        errors: 0,
        connections: sniffers.length
      }
      for (const sniffer of sniffers) {
        const current = sniffer.snapshot()
        if (current.protocolNumber !== null) {
          snapshot.protocolNumber = current.protocolNumber
          snapshot.protocolVersion = current.protocolVersion
        }
        if (current.compressionThreshold !== null) {
          snapshot.compressionThreshold = current.compressionThreshold
        }
        snapshot.c2sState = current.c2sState
        snapshot.s2cState = current.s2cState
        snapshot.packetCount += current.packetCount
        snapshot.errors += current.errors
      }
      return snapshot
    },
    listen () {
      return new Promise((resolve, reject) => {
        server.once('error', reject)
        server.listen(listenPort, listenHost, () => {
          server.removeListener('error', reject)
          resolve(server.address())
        })
      })
    },
    close () {
      for (const socket of sockets) socket.destroy()
      sockets.clear()
      return new Promise((resolve) => server.close(() => resolve()))
    }
  }
}

module.exports = { createTap }
