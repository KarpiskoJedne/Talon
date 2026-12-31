'use strict'

const minecraftProtocol = require('minecraft-protocol')
const { resolveTarget } = require('./versions')

function nowMs () {
  return Number(process.hrtime.bigint() / 1000n) / 1000
}

function withTimeout (promise, ms, message) {
  let timer
  return Promise.race([
    promise,
    new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(message)), ms)
    })
  ]).finally(() => clearTimeout(timer))
}

/**
 * Runs a server-list ping using minecraft-protocol.
 *
 * Returns a structured result instead of throwing so callers can distinguish a
 * driver gap from a protocol failure.
 */
async function statusProbe (options) {
  const started = nowMs()
  const target = resolveTarget({ version: options.version, protocol: options.protocol })
  const timeoutMs = options.timeoutMs || 5000
  const expectProtocol = options.expectProtocol ?? target.protocol ?? null
  const base = {
    operation: 'status',
    host: options.host || '127.0.0.1',
    port: Number(options.port || 25565),
    targetProtocol: target.protocol,
    driverVersion: target.driverVersion,
    driver: target.driver,
    aliased: Boolean(target.aliased),
    timedOut: false
  }

  if (!target.supported) {
    return {
      ...base,
      ok: false,
      classification: 'driver_gap',
      unsupported: true,
      reason: target.reason,
      durationMs: Math.round((nowMs() - started) * 100) / 100
    }
  }

  try {
    const response = await withTimeout(
      minecraftProtocol.ping({
        host: base.host,
        port: base.port,
        version: target.driverVersion,
        closeTimeout: timeoutMs,
        noPongTimeout: Math.min(timeoutMs, 1500)
      }),
      timeoutMs + 500,
      `status probe timed out after ${timeoutMs}ms`
    )
    const observedProtocol = response?.version?.protocol ?? null
    const protocolMatches = expectProtocol === null || observedProtocol === expectProtocol
    return {
      ...base,
      ok: protocolMatches,
      classification: protocolMatches ? 'pass' : 'protocol_mismatch',
      observedProtocol,
      expectedProtocol: expectProtocol,
      latencyMs: typeof response.latency === 'number' ? response.latency : null,
      response: {
        version: response.version || null,
        players: response.players || null,
        description: response.description ?? null
      },
      durationMs: Math.round((nowMs() - started) * 100) / 100
    }
  } catch (error) {
    return {
      ...base,
      ok: false,
      classification: 'failed',
      error: String(error && error.message ? error.message : error),
      durationMs: Math.round((nowMs() - started) * 100) / 100
    }
  }
}

/**
 * Performs an offline-mode login and waits for the login-success packet (or,
 * with `waitForPlay`, the post-configuration play state).
 */
async function loginProbe (options) {
  const started = nowMs()
  const target = resolveTarget({ version: options.version, protocol: options.protocol })
  const timeoutMs = options.timeoutMs || 8000
  const username = options.username || 'TalonProbe'
  const expectProtocol = options.expectProtocol ?? target.protocol ?? null
  const base = {
    operation: 'login',
    host: options.host || '127.0.0.1',
    port: Number(options.port || 25565),
    username,
    targetProtocol: target.protocol,
    driverVersion: target.driverVersion,
    driver: target.driver,
    aliased: Boolean(target.aliased),
    timedOut: false
  }

  if (!target.supported) {
    return {
      ...base,
      ok: false,
      classification: 'driver_gap',
      unsupported: true,
      reason: target.reason,
      durationMs: Math.round((nowMs() - started) * 100) / 100
    }
  }

  return await new Promise((resolve) => {
    let settled = false
    let timer = null
    let client = null

    const finish = (result) => {
      if (settled) return
      settled = true
      if (timer) clearTimeout(timer)
      try {
        if (client) client.end('probe complete')
      } catch (_) {
        // The connection may already be closed.
      }
      resolve({
        ...base,
        ...result,
        durationMs: Math.round((nowMs() - started) * 100) / 100
      })
    }

    try {
      client = minecraftProtocol.createClient({
        host: base.host,
        port: base.port,
        username,
        version: target.driverVersion,
        auth: 'offline',
        hideErrors: true,
        keepAlive: false
      })
    } catch (error) {
      finish({
        ok: false,
        classification: 'failed',
        error: String(error && error.message ? error.message : error)
      })
      return
    }

    timer = setTimeout(() => {
      finish({
        ok: false,
        classification: 'failed',
        timedOut: true,
        error: `login probe timed out after ${timeoutMs}ms`
      })
    }, timeoutMs)

    let loginSuccess = null
    let reachedPlay = false

    client.once('success', (packet) => {
      loginSuccess = {
        uuid: packet.uuid ?? null,
        username: packet.username ?? packet.name ?? null
      }
      if (!options.waitForPlay) {
        finish({
          ok: true,
          classification: 'pass',
          observedProtocol: target.protocol,
          expectedProtocol: expectProtocol,
          loginSuccess,
          reachedPlay: false
        })
      }
    })

    client.once('playerJoin', () => {
      reachedPlay = true
      finish({
        ok: true,
        classification: 'pass',
        observedProtocol: target.protocol,
        expectedProtocol: expectProtocol,
        loginSuccess,
        reachedPlay
      })
    })

    client.on('error', (error) => {
      finish({
        ok: false,
        classification: 'failed',
        observedProtocol: null,
        expectedProtocol: expectProtocol,
        loginSuccess,
        reachedPlay,
        error: String(error && error.message ? error.message : error)
      })
    })

    client.once('end', () => {
      if (!settled) {
        finish({
          ok: Boolean(loginSuccess) && !options.waitForPlay,
          classification: loginSuccess && !options.waitForPlay ? 'pass' : 'failed',
          observedProtocol: loginSuccess ? target.protocol : null,
          expectedProtocol: expectProtocol,
          loginSuccess,
          reachedPlay,
          error: loginSuccess ? null : 'connection closed before login success'
        })
      }
    })
  })
}

module.exports = { loginProbe, statusProbe }
