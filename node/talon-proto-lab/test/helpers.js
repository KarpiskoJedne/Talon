'use strict'

const minecraftProtocol = require('minecraft-protocol')

async function startStubServer (options = {}) {
  const version = options.version || '1.20.4'
  const server = minecraftProtocol.createServer({
    host: '127.0.0.1',
    port: 0,
    version,
    'online-mode': false,
    motd: options.motd || 'Talon protocol-lab stub',
    'max-players': 10,
    hideErrors: true
  })
  await new Promise((resolve, reject) => {
    if (server.socketServer.listening) return resolve()
    server.socketServer.once('listening', resolve)
    server.socketServer.once('error', reject)
  })
  const address = server.socketServer.address()
  return {
    server,
    host: '127.0.0.1',
    port: address.port,
    version,
    close: () => new Promise((resolve) => {
      for (const client of Object.values(server.clients || {})) {
        try {
          if (client.socket) client.socket.destroy()
        } catch (_) {
          // The client may already be closing.
        }
      }
      if (!server.socketServer.listening) return resolve()
      server.socketServer.close(() => resolve())
    })
  }
}

module.exports = { startStubServer }
