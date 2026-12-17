# Request latency records (OPT-064)

Written by the Host telemetry sink (`kira_host/src/telemetry_file.rs`), one JSON object per line. Local only.
Select records with `"operation": "request_latency"`.

```json
{"component":"chat","operation":"request_latency","status":"measured","duration_ms":null,"trace_id":"<request id>",
 "details":[["schema","1"],["origin","submit"],["first_feedback_ms","812.400"],["done_ms","1930.120"],["actions","1"],
            ["a0_inference_ms","640.010"],["a0_app_response_ms","91.700"]]}
```

`details` is a list of `[key, value]` string pairs. Times are milliseconds with three decimals. A clock that was not measured is absent (never 0).

| Key | Meaning |
|---|---|
| `schema` | Format version, `1` |
| `origin` | Zero point of the request clocks: `end_of_speech` or `submit` |
| `turn_endpoint_ms` | Origin to final transcript |
| `first_feedback_ms` | Origin to first visible output (first non-empty reply chunk) |
| `first_action_ack_ms` | Origin to the first tool/action result |
| `done_ms` | Origin to the end of the model and tool loop |
| `actions` | Number of acknowledged actions; only the first 5 get per-action keys |
| `a<i>_transport_ms` | Time on the wire |
| `a<i>_inference_ms` | Model time before the action was requested |
| `a<i>_dispatch_ms` | Local routing before the app is called |
| `a<i>_app_response_ms` | Time until the app/tool returned |

## Producers

- `chat`: one record per turn, origin `submit`. A `chat.submit_message` with `"voice": true` that arrives within 30 s of a local final transcript claims that turn once and uses origin `end_of_speech` with `turn_endpoint_ms`, so all its clocks start at end of speech. It cannot split transport or dispatch out, so it writes `inference` (includes transport) and `app_response` (includes dispatch and any approval wait).
- `voice` (local route): origin `end_of_speech` (the VAD `speech_ended` event), `turn_endpoint_ms` only. Written for every final transcript, whether or not a chat request follows.
- `latency_bench`: all keys, from fakes with fixed delays.

## Offline benchmark

From `rust/` (the output file must not exist yet):

```sh
cargo run -p kira-dev-checks --example latency_bench -- out.jsonl 50 30 60 20 5 15
# args: file, requests, asr_ms, inference_ms, transport_ms, dispatch_ms, app_ms
```

Canary test: `cargo test -p kira-dev-checks --test latency_canary`.
