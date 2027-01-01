#!/usr/bin/env node
'use strict'

// Exports the vanilla data files of a Minecraft version from its client
// jar (local file header + central directory parsing, no external
// dependencies). Every file under `data/` is copied into the output
// directory and recorded in `vanilla_files.json`, where each file is
// also a module (id `vanilla:<path>`).
//
// Usage:
//   node export-vanilla-files.js --version <version> [--jar <path>] [--output <dir>]
//
// `--jar` reads a local client jar (offline, for tests); otherwise the
// version manifest and version JSON are fetched from piston-meta and
// the client jar is downloaded to a temp file.

const fs = require('fs')
const path = require('path')
const crypto = require('crypto')
const { listZipEntries, readZipEntry } = require('./lib/zip')

const REPO_ROOT = path.resolve(__dirname, '../../..')
const RELEASES_PATH = path.join(REPO_ROOT, 'data/protocol/historical_releases.json')
const VERSION_MANIFEST_URL = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'

function loadProtocolForVersion(version) {
  const releases = JSON.parse(fs.readFileSync(RELEASES_PATH, 'utf8'))
  for (const release of releases.releases) {
    if (release.version === version) return release.protocol
  }
  throw new Error('no protocol mapping for version ' + version)
}

function parseArgs(argv) {
  const args = {}
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    if (arg === '--version') {
      args.version = argv[++i]
    } else if (arg === '--jar') {
      args.jar = argv[++i]
    } else if (arg === '--output') {
      args.output = argv[++i]
    } else {
      throw new Error('unknown argument ' + arg)
    }
  }
  if (!args.version) throw new Error('--version is required')
  return args
}

async function fetchJson(url) {
  const response = await fetch(url)
  if (!response.ok) throw new Error('fetch failed for ' + url + ': ' + response.status)
  return response.json()
}

async function resolveClientJar(version) {
  const manifest = await fetchJson(VERSION_MANIFEST_URL)
  const entry = manifest.versions.find((candidate) => candidate.id === version)
  if (!entry) throw new Error('version not found in manifest: ' + version)
  const versionJson = await fetchJson(entry.url)
  return versionJson.downloads.client
}

async function collectVanillaFilesFromVersion(version) {
  const client = await resolveClientJar(version)
  const response = await fetch(client.url)
  if (!response.ok) throw new Error('client jar download failed: ' + response.status)
  const buffer = Buffer.from(await response.arrayBuffer())
  return { buffer, client }
}

function assertSafeRelativePath(relPath) {
  const segments = relPath.split('/')
  if (segments.includes('..')) {
    throw new Error('refusing unsafe path in jar entry: ' + relPath)
  }
}

function collectVanillaFiles(buffer) {
  const entries = listZipEntries(buffer)
  const files = []
  for (const entry of entries) {
    if (!entry.name.startsWith('data/')) continue
    if (entry.name.endsWith('/')) continue
    const rel = entry.name.slice('data/'.length)
    if (rel === '') continue
    assertSafeRelativePath(rel)
    const content = readZipEntry(buffer, entry)
    files.push({ path: rel, content })
  }
  files.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
  return files
}

function fileRecord(file) {
  return {
    path: file.path,
    size: file.content.length,
    sha256: crypto.createHash('sha256').update(file.content).digest('hex')
  }
}

function buildManifest(version, protocol, files, source) {
  const records = files.map(fileRecord)
  const modules = {}
  for (const record of records) {
    modules['vanilla:' + record.path] = record
  }
  const manifest = {
    version,
    protocol,
    files: records,
    modules
  }
  if (source) manifest.source = source
  return manifest
}

function writeVanillaFiles(files, outputDir) {
  fs.mkdirSync(outputDir, { recursive: true })
  for (const file of files) {
    const destination = path.join(outputDir, file.path)
    fs.mkdirSync(path.dirname(destination), { recursive: true })
    fs.writeFileSync(destination, file.content)
  }
}

async function main() {
  const args = parseArgs(process.argv.slice(2))
  const version = args.version
  const protocol = loadProtocolForVersion(version)
  let buffer
  let client = null
  if (args.jar) {
    buffer = fs.readFileSync(args.jar)
  } else {
    const collected = await collectVanillaFilesFromVersion(version)
    buffer = collected.buffer
    client = collected.client
  }
  const files = collectVanillaFiles(buffer)
  if (files.length === 0) throw new Error('no data files found in jar for version ' + version)
  const outputDir = args.output
    ? path.resolve(args.output)
    : path.join(REPO_ROOT, 'data/vanilla', version)
  writeVanillaFiles(files, outputDir)
  const source = client
    ? { client: client.url, sha1: client.sha1 || null }
    : null
  const manifest = buildManifest(version, protocol, files, source)
  fs.writeFileSync(path.join(outputDir, 'vanilla_files.json'), JSON.stringify(manifest, null, 2) + '\n')
  console.log('copied ' + files.length + ' vanilla files to ' + outputDir)
}

if (require.main === module) {
  main().catch((error) => {
    console.error(error && error.stack ? error.stack : error)
    process.exit(1)
  })
}

module.exports = {
  parseArgs,
  loadProtocolForVersion,
  collectVanillaFiles,
  buildManifest,
  fileRecord
}
