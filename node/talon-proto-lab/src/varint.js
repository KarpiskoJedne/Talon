'use strict'

/** Returns `{ value, signed, bytes }`, or `null` when the buffer is incomplete. */
function readVarInt (buffer, offset = 0) {
  let unsigned = 0
  let shift = 0
  let position = offset
  while (position < buffer.length) {
    if (position - offset >= 5) {
      throw new Error('VarInt is longer than five bytes')
    }
    const byte = buffer[position++]
    unsigned |= (byte & 0x7f) << shift
    if ((byte & 0x80) === 0) {
      return {
        value: unsigned >>> 0,
        signed: unsigned | 0,
        bytes: position - offset
      }
    }
    shift += 7
  }
  if (position - offset >= 5) {
    throw new Error('VarInt is longer than five bytes')
  }
  return null
}

function writeVarInt (value) {
  let remaining = value >>> 0
  const bytes = []
  do {
    let byte = remaining & 0x7f
    remaining >>>= 7
    if (remaining !== 0) byte |= 0x80
    bytes.push(byte)
  } while (remaining !== 0)
  return Buffer.from(bytes)
}

/** Returns `{ value, bytes }` or `null` when the length or bytes are incomplete. */
function readString (buffer, offset = 0, maxBytes = 1 << 20) {
  const length = readVarInt(buffer, offset)
  if (!length) return null
  const byteLength = length.signed
  if (byteLength < 0 || byteLength > maxBytes) {
    throw new Error(`invalid string length ${byteLength}`)
  }
  const start = offset + length.bytes
  const end = start + byteLength
  if (buffer.length < end) return null
  return {
    value: buffer.toString('utf8', start, end),
    bytes: length.bytes + byteLength
  }
}

module.exports = { readString, readVarInt, writeVarInt }
