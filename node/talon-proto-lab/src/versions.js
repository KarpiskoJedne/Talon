'use strict'

const minecraftData = require('minecraft-data')
const minecraftProtocol = require('minecraft-protocol')
const nmpPackage = require('minecraft-protocol/package.json')

const DRIVER_NAME = 'minecraft-protocol'
const DRIVER_VERSION = nmpPackage.version
const SUPPORTED_VERSIONS = [...minecraftProtocol.supportedVersions]

function releaseTable () {
  return minecraftData.versionsByMinecraftVersion.pc
}

function entryForVersion (version) {
  return releaseTable()[version] || null
}

function supportedEntry (version) {
  if (!SUPPORTED_VERSIONS.includes(version)) return null
  const entry = entryForVersion(version)
  if (!entry) return null
  return {
    version,
    protocol: entry.version,
    dataVersion: entry.dataVersion,
    majorVersion: entry.majorVersion,
    releaseType: entry.releaseType || null
  }
}

function supportedForProtocol (protocol) {
  const candidates = SUPPORTED_VERSIONS
    .map((version) => supportedEntry(version))
    .filter((entry) => entry && entry.protocol === protocol)
  if (candidates.length === 0) return null
  // Prefer a stable release when multiple NMP-supported versions share a protocol.
  return candidates.find((entry) => entry.releaseType === 'release') || candidates[0]
}

function releaseForProtocol (protocol) {
  const matches = Object.values(releaseTable())
    .filter((entry) => entry.version === protocol)
  return matches.find((entry) => entry.releaseType === 'release') || matches[0] || null
}

/**
 * Resolves a requested Minecraft release and/or protocol to the version string
 * the driver can hand to minecraft-protocol.
 *
 * A missing driver version is reported explicitly as `supported: false`; it is
 * never silently treated as a pass or approximated with a different protocol.
 */
function resolveTarget ({ version, protocol } = {}) {
  const requestedVersion = version ? String(version) : null
  const requestedProtocol = protocol !== undefined && protocol !== null
    ? Number(protocol)
    : (requestedVersion ? (entryForVersion(requestedVersion)?.version ?? null) : null)

  if (requestedProtocol === null || !Number.isInteger(requestedProtocol) || requestedProtocol <= 0) {
    return {
      supported: false,
      reason: `unknown_version: ${requestedVersion || '(none)'}`,
      requestedVersion,
      requestedProtocol,
      protocol: null,
      driverVersion: null,
      driver: driverInfo()
    }
  }

  let driverEntry = null
  if (requestedVersion && SUPPORTED_VERSIONS.includes(requestedVersion)) {
    const entry = supportedEntry(requestedVersion)
    if (entry && entry.protocol === requestedProtocol) driverEntry = entry
  }
  if (!driverEntry) driverEntry = supportedForProtocol(requestedProtocol)

  const release = releaseForProtocol(requestedProtocol)
  if (!driverEntry) {
    return {
      supported: false,
      reason: `driver_gap: ${DRIVER_NAME} ${DRIVER_VERSION} does not support protocol ${requestedProtocol}${release ? ` (${release.minecraftVersion})` : ''}`,
      requestedVersion: requestedVersion || (release ? release.minecraftVersion : null),
      requestedProtocol,
      protocol: requestedProtocol,
      driverVersion: null,
      driver: driverInfo(),
      release: release ? {
        minecraftVersion: release.minecraftVersion,
        protocol: release.version,
        dataVersion: release.dataVersion
      } : null
    }
  }

  return {
    supported: true,
    reason: null,
    requestedVersion,
    requestedProtocol,
    protocol: requestedProtocol,
    driverVersion: driverEntry.version,
    aliased: Boolean(requestedVersion && requestedVersion !== driverEntry.version),
    driver: driverInfo(),
    release: release ? {
      minecraftVersion: release.minecraftVersion,
      protocol: release.version,
      dataVersion: release.dataVersion
    } : null
  }
}

function driverInfo () {
  return {
    name: DRIVER_NAME,
    version: DRIVER_VERSION,
    supportedVersions: SUPPORTED_VERSIONS
  }
}

module.exports = {
  DRIVER_NAME,
  DRIVER_VERSION,
  SUPPORTED_VERSIONS,
  driverInfo,
  entryForVersion,
  releaseForProtocol,
  resolveTarget,
  supportedEntry,
  supportedForProtocol
}
