'use strict'

// Minimal, dependency-free ZIP reader used to enumerate and extract entries
// from the vanilla client jars (local file header + central directory +
// raw-deflate support). Only the pieces needed by the vanilla file export
// are implemented.

const zlib = require('zlib')

const LOCAL_HEADER_SIGNATURE = 0x04034b50
const CENTRAL_HEADER_SIGNATURE = 0x02014b50
const EOCD_SIGNATURE = 0x06054b50

function findEocd(buffer) {
  if (!Buffer.isBuffer(buffer) || buffer.length < 22) {
    throw new Error('buffer too small for zip end of central directory')
  }
  for (let i = buffer.length - 22; i >= 0; i--) {
    if (buffer.readUInt32LE(i) !== EOCD_SIGNATURE) continue
    const commentLength = buffer.readUInt16LE(i + 20)
    if (i + 22 + commentLength === buffer.length) return i
  }
  throw new Error('zip end of central directory not found')
}

function listZipEntries(buffer) {
  const eocd = findEocd(buffer)
  const total = buffer.readUInt16LE(eocd + 10)
  let offset = buffer.readUInt32LE(eocd + 16)
  const entries = []
  for (let i = 0; i < total; i++) {
    if (buffer.readUInt32LE(offset) !== CENTRAL_HEADER_SIGNATURE) {
      throw new Error('bad central directory entry signature')
    }
    const method = buffer.readUInt16LE(offset + 10)
    const compressedSize = buffer.readUInt32LE(offset + 20)
    const uncompressedSize = buffer.readUInt32LE(offset + 24)
    const nameLength = buffer.readUInt16LE(offset + 28)
    const extraLength = buffer.readUInt16LE(offset + 30)
    const commentLength = buffer.readUInt16LE(offset + 32)
    const localOffset = buffer.readUInt32LE(offset + 42)
    const name = buffer.toString('utf8', offset + 46, offset + 46 + nameLength)
    entries.push({ name, method, compressedSize, uncompressedSize, localOffset })
    offset += 46 + nameLength + extraLength + commentLength
  }
  return entries
}

function readZipEntry(buffer, entry) {
  if (buffer.readUInt32LE(entry.localOffset) !== LOCAL_HEADER_SIGNATURE) {
    throw new Error('bad local file header signature for ' + entry.name)
  }
  const nameLength = buffer.readUInt16LE(entry.localOffset + 26)
  const extraLength = buffer.readUInt16LE(entry.localOffset + 28)
  const dataStart = entry.localOffset + 30 + nameLength + extraLength
  const data = buffer.slice(dataStart, dataStart + entry.compressedSize)
  if (entry.method === 0) return Buffer.from(data)
  if (entry.method === 8) return zlib.inflateRawSync(data)
  throw new Error('unsupported zip compression method ' + entry.method + ' for ' + entry.name)
}

module.exports = { listZipEntries, readZipEntry }
