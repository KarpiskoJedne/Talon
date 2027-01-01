# talon-proto-lab

Independent Minecraft Java protocol test tools for Talon. This package is not a
Minecraft client or server implementation: it drives the wire protocol with
[`minecraft-protocol`](https://github.com/PrismarineJS/node-minecraft-protocol)
(`1.68.0`, pinned in `package-lock.json`) and sniffs framed packets with its own
protocol-aware tap.

## Why this exists

Mineflayer and Wireshark are not required to test Talon:

- `talon-driver` performs server-list pings and offline logins through
  `minecraft-protocol`. It uses the installed driver's native version mapping,
  reports unsupported protocols as explicit `driver_gap` results instead of
  passing them, and can also target an operator-supplied official vanilla
  client/server oracle.
- `talon-tap` is a transparent TCP man-in-the-middle proxy. It forwards every
  byte unchanged while decoding VarInt framing, compression, handshake
  protocol/state transitions, and packet names from `minecraft-data`. Each TCP
  connection gets its own parser and no state is shared between clients.
- The protocol driver, tap, and offline tests never download anything.
  The separate vanilla file export (`node scripts/export-vanilla-files.js`)
  can fetch a version's client jar from piston-meta when `--version` is
  given; `--jar <path>` reads a local jar instead.
  Raw captures use optional `tcpdump`; Wireshark is only an optional viewer
  for a human operator.

`talon-driver` supports whatever recessed versions `minecraft-protocol@1.68.0`
supports (through 26.1 / protocol 775 at the time of writing). Newer stable
releases such as 26.4.1 (protocol 779) are reported as `driver_gap` until the
pinned dependency is updated and verified.

## Usage

```bash
npm ci
npm test
npm run lint

# Report driver capabilities (versions supported by the pinned driver)
node bin/talon-driver.js capabilities

# Ping a server (offline, no network fetch)
node bin/talon-driver.js status --host 127.0.0.1 --port 25565 --protocol 765

# Offline login probe; --wait-play waits for configuration and PLAY entry
node bin/talon-driver.js login --host 127.0.0.1 --port 25565 --version 1.20.4 --username TalonProbe

# Also wait for the initial chunk batch and verify the spawn chunk arrives
node bin/talon-driver.js login --host 127.0.0.1 --port 25565 --version 1.20.4 --wait-chunks

# Regenerate the Ruby pipeline's offline 1.20.4 registry fixture
npm run export:registry

# Export the vanilla data files of a version (downloads the client jar)
node scripts/export-vanilla-files.js --version 26.1.2

# Or use a local client jar
node scripts/export-vanilla-files.js --version 26.1.2 --jar client.jar --output <dir>

# Transparent tap from 127.0.0.1:25566 to 127.0.0.1:25565
node bin/talon-tap.js --listen-port 25566 --target-port 25565 --log /tmp/talon-packets.jsonl
```

All commands emit JSON on stdout. `talon-driver` exits `0` for a pass, `1` for a
failed probe, and `2` when the pinned driver does not support the requested
protocol. `talon-tap` emits a `listening` JSON line on startup and a `stopped`
summary on `SIGINT`/`SIGTERM`.

The Ruby `talon-testkit` gem orchestrates this driver and tap into multi-version
reports. See `ruby/talon-testkit/README.md` and `spec/testing-strategy.md`.
