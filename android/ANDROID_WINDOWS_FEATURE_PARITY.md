# Android / Windows capability parity matrix (AND-040)

Snapshot: 2026-12-05, source-level comparison of feature code and current architecture documents. “Present” means source or client integration exists; it does not mean release acceptance, live Core operation or full Harness parity has passed.

## Status vocabulary

- **Integrated**: feature has a concrete implementation path in that client.
- **Limited**: a bounded subset exists; do not advertise full parity.
- **Source only / gate pending**: code exists, but required build/device/live validation has not been demonstrated.
- **Absent**: no supported Android implementation was found in the active tree.
- **Shared target**: architecture direction exists, but the canonical cross-client runtime is not proven.

## Matrix

| Capability | Windows desktop | Android client | Parity / release interpretation |
|---|---|---|---|
| Native UI and lifecycle | Qt desktop application and desktop services | Kotlin / Jetpack Compose app with Android lifecycle adapters | Platform-native, intentionally different |
| Account identity | Core email/password client source | Core email/password client source; encrypted local session | Both client paths exist; live server and device acceptance pending |
| Shared settings and character profiles | Core-backed settings/profile sync source | Revisioned Core settings/profile adapters | Source-integrated; live conflict/sync validation pending |
| Kira / Ren / Mika | Desktop character profiles and session/context paths | Built-in character catalog, scoped local preferences and conversation context | Character set shared; presentation and local state are platform-specific |
| Device-mode chat | Python ModelGateway and desktop chat routing | Android ModelGateway and install-scoped provider routes | Both can route to cloud providers; Android has no local LLM runtime |
| Connected Core chat | Optional Core client path; current route remains transitional | Explicit Connected route and typed Core history | Not full Harness parity; Core chat calls HybridRouter directly |
| Conversation history | Local desktop persistence plus Core history source | Local SQLite plus paginated Core history source | Source paths exist; cross-device live operation unverified |
| Memory | Desktop memory service and Rust memory integration path | Local SQLite memory plus Rust native Memory engine and Core revision cache | Domain overlap, different integration/lifecycle; parity gate pending |
| Emotion | Desktop Rust Emotion engine with Python-facing integration | Shared Rust Emotion engine through JNI | Shared domain engine; parity and runtime acceptance pending |
| Voice input | Desktop speech providers/engines and microphone selection | Shenava offline ASR with Android microphone/permission lifecycle | Different platform engines; not equivalent provider/quality behavior |
| Voice output | Desktop TTS providers and playback ownership | Android system TTS with per-character settings and Rust text normalization | Limited parity; Android does not reproduce all desktop TTS providers |
| Skills | Desktop Skill catalog and broader ToolAgent/ToolRegistry execution paths | Fixed declarative three-Skill read-only subset; disabled by default per character | Intentionally limited; no downloaded scripts or desktop Skill execution |
| Shell / arbitrary local tools | Desktop tool execution paths with desktop-specific guards | Unsupported; dispatcher is fixed allowlist and rejects shell/arbitrary executables | No parity by design; Android OS permission boundary is distinct |
| Coding workspace / coding agent | Desktop Kode / coding workspace and local development workflow | No Android coding workspace found | Absent on Android |
| Browser / web research | Desktop web-search and browser/ToolAgent handoff paths | No general browser automation or web-research agent path | Absent/limited on Android |
| Screen context | Windows Eye Mode / desktop capture and Gemini Live visual handoff | MediaProjection session, explicit system consent, ephemeral frames and manual Device-mode attachment | Similar purpose, different capture/consent/transport; Connected image context is not implemented |
| Notifications | Desktop notification/context capabilities differ by host OS | Optional read-only notification listener; in-memory filtered metadata | Android-specific limited adapter; default off and system permission required |
| Document access | Desktop file/document access under Windows controls | SAF user-selected URI read-only adapter | Different security model; Android does not have arbitrary filesystem access |
| PC discovery / pairing | Desktop host service and local pairing architecture | Android NSD discovery metadata; pairing/authentication still separate | Discovery is not an authenticated session |
| Camera context | Desktop camera/device paths depend on host support | No accepted Android camera-context feature in the current release scope | Not parity; do not advertise |
| Background autonomy | Desktop Supervisor/KSE background/recovery source | No autonomous background agent; Android work is bounded and permission/lifecycle scoped | Absent by design on Android |
| Rust domain engines | Rust libraries integrated through desktop adapters | Rust Android aggregation crate through versioned JNI | Shared engine source, platform-specific adapters; native build/device gate pending |
| Local model runtime | Desktop Ollama/local model endpoints supported by desktop routes | No supported Android local LLM runtime | Absent on Android |
| Cross-device synchronization | Core API/client source | Core API/client source | Depends on production Core deployment, migrations, TLS and live tests; not accepted |
| Update/recovery | Desktop update/rollback workflows and Windows-specific deployment | Android signed APK rollout and forward-only SQLite migration policy | Different release mechanisms; Android rollout/rollback not yet device-verified |

## Product claims allowed today

- Android is a native client with local conversations/preferences, cloud-provider Device mode, optional Connected account/history source, bounded Skills, Shenava input and Android TTS.
- Android is not a full Harness desktop port, local LLM host, coding workspace, shell automation agent or complete Skills runtime.
- Connected chat is transitional until the canonical Harness API, server-side idempotency, durable Run lifecycle, approval/recovery and live backend deployment exist.
- A source-integrated feature is not considered device-accepted until its owning phase gate records build, emulator/physical-device and owner evidence.

## Parity closure requirements

1. Maintain separate status fields for source, client integration, Core integration, Harness integration and device acceptance.
2. Do not expand Android's capability allowlist merely to make the matrix look symmetrical.
3. Treat shared Rust domain logic separately from platform-specific permissions, audio, storage and UI.
4. Require live Core contract tests and staging deployment before marking shared account/history/memory synchronization as accepted.
5. Require explicit owner acceptance for every capability whose Android behavior materially differs from Windows.
