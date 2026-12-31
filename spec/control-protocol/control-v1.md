# Talon control protocol v1

The Ruby control-plane sidecar talks to the Rust runtime over a Unix-domain
stream socket. Every message is one UTF-8 JSON object terminated by `\n`.
Unknown fields are ignored. `protocol` must be `1`.

Messages are exchanged in request/response form, with server-pushed events
allowed after a subscription.

## Hello

Client:

```json
{"protocol":1,"type":"hello","client":"talon-script"}
```

Server:

```json
{"protocol":1,"type":"hello_ack","server_version":"0.1.0","enabled":["mechanic:gravity"],"auto_enabled":[]}
```

## Apply module state

The batch is atomic. `config` is optional; when present it replaces that
module's effective configuration object.

Client:

```json
{"protocol":1,"type":"apply","request_id":"req-1","live":true,"modules":[{"id":"mob:zombie","enabled":false}]}
```

Server success:

```json
{"protocol":1,"type":"apply_result","request_id":"req-1","ok":true,"changed":["mob:zombie"],"enabled":["mechanic:gravity"],"error":null}
```

Server failure (state unchanged):

```json
{"protocol":1,"type":"apply_result","request_id":"req-1","ok":false,"changed":[],"enabled":["mechanic:gravity"],"error":"module mob:zombie cannot be toggled live; a restart is required"}
```

## Events

Client:

```json
{"protocol":1,"type":"subscribe","events":["player_join"]}
```

Server acknowledgment:

```json
{"protocol":1,"type":"subscribe_ack","events":["player_join"]}
```

Server event:

```json
{"protocol":1,"type":"event","name":"player_join","data":{"player":"Steve"}}
```

Events are advisory and must not be required for the runtime to make progress.
A sidecar disconnect leaves the last accepted module state active.

## Errors

Malformed JSON or unsupported protocol versions receive:

```json
{"protocol":1,"type":"error","error":"unsupported control protocol version"}
```

The server may close the connection after a protocol error.
