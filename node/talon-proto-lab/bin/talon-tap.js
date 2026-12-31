#!/usr/bin/env node
'use strict'

const fs = require('fs')
const { createTap } = require('../src')

function usage () {
  return [
    'Usage: talon-tap [options]',
    '',
    'Options:',
    '  --listen-host HOST    listen address (default 127.0.0.1)',
    '  --listen-port PORT    listen port (default 25566, 0 picks a free port)',
    '  --target-host HOST    target server host (default 127.0.0.1)',
    '  --target-port PORT    target server port (default 25565)',
    '  --log FILE            write packet events as JSON Lines to FILE',
    '  --quiet               suppress per-packet stderr logging'
  ].join('\n')
}

function parseArgs (argv) {
  const options = { quiet: false }
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    switch (arg) {
      case '--listen-host': options.listenHost = argv[++i]; break
      case '--listen-port': options.listenPort = Number(argv[++i]); break
      case '--target-host': options.targetHost = argv[++i]; break
      case '--target-port': options.targetPort = Number(argv[++i]); break
      case '--log': options.log = argv[++i]; break
      case '--quiet': options.quiet = true; break
      case '--help':
      case '-h': options.help = true; break
      default: throw new Error(`unknown option ${arg}`)
    }
  }
  return options
}

async function main () {
  let options
  try {
    options = parseArgs(process.argv.slice(2))
  } catch (error) {
    process.stderr.write(`${error.message}\n\n${usage()}\n`)
    process.exitCode = 2
    return
  }
  if (options.help) {
    process.stdout.write(usage() + '\n')
    return
  }

  let logStream = null
  if (options.log) {
    logStream = fs.createWriteStream(options.log, { flags: 'w' })
  }

  let tap
  tap = createTap({
    listenHost: options.listenHost,
    listenPort: options.listenPort,
    targetHost: options.targetHost,
    targetPort: options.targetPort,
    onEvent: (event) => {
      if (logStream) logStream.write(JSON.stringify(event) + '\n')
      if (!options.quiet && event.kind === 'packet') {
        process.stderr.write(
          `${event.direction} ${event.state} ${event.name || event.idHex} (${event.size} B)\n`
        )
      }
    }
  })

  const address = await tap.listen()
  process.stdout.write(JSON.stringify({
    event: 'listening',
    host: address.address,
    port: address.port,
    targetHost: options.targetHost || '127.0.0.1',
    targetPort: Number(options.targetPort ?? 25565)
  }) + '\n')

  let stopping = false
  const stop = async () => {
    if (stopping) return
    stopping = true
    await tap.close()
    const summary = { event: 'stopped', snapshot: tap.snapshot() }
    if (logStream) {
      logStream.write(JSON.stringify(summary) + '\n')
      await new Promise((resolve) => logStream.end(resolve))
    }
    process.stdout.write(JSON.stringify(summary) + '\n')
    process.exit(0)
  }
  process.on('SIGINT', stop)
  process.on('SIGTERM', stop)
}

main().catch((error) => {
  process.stderr.write(`${error && error.stack ? error.stack : error}\n`)
  process.exitCode = 1
})
