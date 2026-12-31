# talon-script

Ruby sidecar client and CLI for the Talon control protocol v1 over a Unix
domain socket. See [`spec/control-protocol/control-v1.md`](../../spec/control-protocol/control-v1.md)
for the wire contract.

## Usage

```bash
bundle install
bundle exec ruby exe/talon-script --help
TALON_CONTROL_SOCKET=/run/talon/control.sock bundle exec ruby exe/talon-script hello
TALON_CONTROL_SOCKET=/run/talon/control.sock bundle exec ruby exe/talon-script apply --set mob:zombie=off
TALON_CONTROL_SOCKET=/run/talon/control.sock bundle exec ruby exe/talon-script watch --event player_join --count 1
```

Commands:

- `hello` — connects and prints the runtime's enabled and auto-enabled modules.
- `apply` — atomically applies module requests from `--config FILE` and/or
  repeated `--set ID=on|off` flags. Use `--live` for live-safe toggles.
- `watch` / `events` — subscribes to named events and prints one JSON line per
  event.
- `run` — executes a declarative sidecar action file (`client`, `live`,
  `modules`, `subscribe`) and can continue following events.

All commands print newline-delimited JSON on stdout. A sidecar disconnect never
rolls back the last module state accepted by the runtime.

## Tests

```bash
for f in test/*_test.rb; do bundle exec ruby "$f"; done
```

Tests use local Unix sockets and a fake client; they never contact a running
server or the network.
