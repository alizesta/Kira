# Latency JSONL schema (OPT-064, version 1)

One JSON object per line. Every value is a number of **milliseconds measured from the end of the
user's speech**, plus an opaque request id. The line never contains a transcript, a frame, an element
name, a tool name or any other user content (`kira_chat::latency::RequestClocks`).

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | integer | Always `1` for this document. |
| `request_id` | string | Opaque id, `[A-Za-z0-9_-]`, at most 64 characters, `unknown` when empty. |
| `turn_endpoint_ms` | number or null | The end of the turn was decided. |
| `first_feedback_ms` | number or null | The first visible or audible feedback reached the user. |
| `first_action_ack_ms` | number or null | The application acknowledged the first action. |
| `done_ms` | number or null | The request finished. |
| `actions` | array | One object per action, in execution order. |

Each element of `actions`:

| Field | Type | Meaning |
|---|---|---|
| `index` | integer | Position in the batch, starting at 0. |
| `transport_ms` | number or null | Time on the wire to and from the provider for this action. |
| `inference_ms` | number or null | Model time for this action. |
| `dispatch_ms` | number or null | Time to validate and hand the action to the application. |
| `app_response_ms` | number or null | Time until the application reported the result. |

A clock that did not happen, is negative or is not finite is written as `null`. Numbers are rounded to
three decimals.

## Reproducible offline command

```
cargo run -p kira-chat --example latency_bench -- --requests 200 --actions 3 --seed 7 --out target/latency_bench.jsonl
```

Fake ASR, model, transport and desktop run on a virtual clock, so no device, network or sleep is
involved and the same seed always gives the same file. Delay flags (milliseconds): `--endpoint`,
`--feedback`, `--transport`, `--inference`, `--dispatch`, `--app`, `--jitter` (percent). The command
prints p50, p95 and p99 (nearest rank) for the four request clocks.

## Guarantees and their tests (`rust/kira_chat/tests/latency_harness.rs`)

- Every line has exactly the fields above and every clock is a number.
- Canary text placed in the fake transcript, frame bytes and element names never appears in the file.
- The same seed gives the same file; with zero jitter the percentiles equal the configured delays.

## Not covered

These are offline simulator numbers. Live numbers on Windows (checklist item 9 in `PROJECT_TRACKER.md`)
still need the real clocks wired into the chat and Live paths and written through the Host telemetry
sink; that wiring is not part of this schema change.
