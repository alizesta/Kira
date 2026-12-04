# Android Device-mode capability boundary

Status: implementation contract for AND-022. Device mode is deliberately narrower than Connected mode. It is a usable on-device client with install-scoped provider configuration and local state—not a second Kira Core, a second Harness, or a parallel permission authority.

## Supported capabilities

| Capability | Device-mode behavior | Network dependency |
|---|---|---|
| Text chat | Android ModelGateway uses only provider routes saved for the active installation | Direct network to selected provider |
| Provider discovery | Queries the explicitly selected supported provider catalog | Direct provider network |
| Provider credentials | AES-GCM encrypted by Android Keystore and stored in install-scoped SQLite | Provider network when used |
| Conversation history | Stored in local SQLite with account/device/character/session scope | None |
| Bounded local memory | Existing TTL- and session-scoped local memory store | None |
| Character preferences | Local Kira/Ren/Mika preferences and voice configuration | None |
| Persian speech input | Shenava CPU ASR after explicit model download; captured PCM is memory-only | Download requires network; inference is local |
| Speech output | Installed Android TTS engine, explicit read-aloud and per-character opt-in autoplay | No cloud TTS route |

## Explicitly unavailable in Device mode

- Shared account/profile/settings synchronization, cross-device transcript synchronization and Core-owned memory.
- Kira Core /v1/chat/messages, Core cloud-route selection and Core-owned provider credentials.
- Skills execution or autonomous model/tool actions. The Android Skills contract and guarded dispatcher are separate future tasks.
- Arbitrary shell, accessibility automation or unrestricted Android system actions.
- File/document, screen-capture, notification, camera and background-agent capabilities that have not passed their Android-specific permission and lifecycle work.

The inventory is encoded in domain/policy/DeviceModeCapabilityBoundary.kt. Unsupported capabilities fail closed via requireAvailable rather than being treated as future-compatible success.

## Enforced data-plane rules

1. The only local account scope accepted by Device repositories is AccountId(local:<device_id>), derived by SqliteLocalIdentityRepository. The device ID must match exactly.
2. Local preferences, character preferences, conversation history, local memory and provider-route storage reject a Core account ID or another installation's scope.
3. RoutedModelGateway validates the local account/device scope before lookup, then validates every stored route against that same scope and immutable ProviderCatalog base URL before route selection.
4. ProviderApplicationService performs the same install-scope check before provider discovery, route creation, refresh, enable/disable or priority changes.
5. Provider API keys are fetched only from the matching account/device row and decrypted by the existing Android Keystore vault. Core HTTP clients do not read or serialize local provider records.
6. Core account/settings and shared-data repositories are separate Connected-mode adapters. No Device-mode local endpoint, provider key, local transcript or local memory is copied to those APIs.
7. Network failure never changes mode, provider, privacy boundary or cost semantics. A Device-mode chat with no eligible configured route fails explicitly. Connected-to-Device changes require the user to select Device mode.
8. Local conversation and memory deletion remains scoped to the same installation and character; this capability boundary does not grant a model permission to mutate those stores.

## Ownership and future work

Android OS permissions and the later Android capability policy/dispatcher remain authoritative for native actions. The inventory is descriptive and fail-closed; it is not a system-action dispatcher or a grant. AND-027 owns the guarded dispatcher, AND-028 owns the safe Skills subset, and AND-030–033 own file, notification/connectivity, screen and camera adapters. Connected Harness/Core remains the source of shared execution authority.
