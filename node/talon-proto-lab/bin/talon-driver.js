#!/usr/bin/env node
'use strict'

const { loginProbe, statusProbe, resolveTarget, driverInfo } = require('../src')

function usage () {
  return [
    'Usage: talon-driver <status|login|capabilities> [options]',
    '',
    'Options:',
    '  --host HOST           target host (default 127.0.0.1)',
    '  --port PORT           target port (default 25565)',
    '  --version VERSION     Minecraft Java release, e.g. 1.20.4',
    '  --protocol N          numeric protocol version, e.g. 765',
    '  --expect-protocol N   fail when status reports another protocol',
    '  --username NAME       offline username for login (default TalonProbe)',
    '  --timeout MS          operation timeout',
    '  --wait-play           wait for configuration and PLAY entry on login',
    '  --wait-chunks         wait for the initial chunk batch in PLAY (implies --wait-play)',
    '  --json                emit JSON (default)'
  ].join('\n')
}

function parseArgs (argv) {
  const options = {}
  const positional = []
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    switch (arg) {
      case '--host': options.host = argv[++i]; break
      case '--port': options.port = Number(argv[++i]); break
      case '--version': options.version = argv[++i]; break
      case '--protocol': options.protocol = Number(argv[++i]); break
      case '--expect-protocol': options.expectProtocol = Number(argv[++i]); break
      case '--username': options.username = argv[++i]; break
      case '--timeout': options.timeoutMs = Number(argv[++i]); break
      case '--wait-play': options.waitForPlay = true; break
      case '--wait-chunks': options.waitForChunks = true; break
      case '--json': break
      case '--help':
      case '-h': options.help = true; break
      default:
        if (arg.startsWith('-')) throw new Error(`unknown option ${arg}`)
        positional.push(arg)
    }
  }
  return { command: positional[0] || 'capabilities', options }
}

async function main () {
  let parsed
  try {
    parsed = parseArgs(process.argv.slice(2))
  } catch (error) {
    process.stderr.write(`${error.message}\n\n${usage()}\n`)
    process.exitCode = 2
    return
  }
  const { command, options } = parsed
  if (options.help || command === 'help') {
    process.stdout.write(usage() + '\n')
    return
  }

  let result
  if (command === 'capabilities') {
    if (options.version === undefined && options.protocol === undefined) {
      result = { ok: true, operation: 'capabilities', driver: driverInfo() }
    } else {
      const target = resolveTarget({ version: options.version, protocol: options.protocol })
      result = { ok: true, operation: 'capabilities', target }
    }
  } else if (command === 'status') {
    result = await statusProbe(options)
  } else if (command === 'login') {
    result = await loginProbe(options)
  } else {
    process.stderr.write(`unknown command ${command}\n\n${usage()}\n`)
    process.exitCode = 2
    return
  }

  process.stdout.write(JSON.stringify(result) + '\n')
  if (result.unsupported) process.exitCode = 2
  else if (!result.ok) process.exitCode = 1
}

main().catch((error) => {
  process.stderr.write(`${error && error.stack ? error.stack : error}\n`)
  process.exitCode = 1
})
