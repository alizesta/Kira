# @aone/settings

The reusable Settings UI for AOne's bundled WebShell. It consumes the canonical Core settings catalogue and does not define a parallel defaults store.

## Host integration

The Tauri host exposes typed IPC through the shared bridge `call`. Use the provided adapters rather than inventing an invoke method:

```tsx
import { SettingsWorkspace } from "@aone/settings";
import { createSettingsBridgeClient } from "@aone/settings/bridge-client";
import "@aone/settings/styles.css";

const settingsClient = createSettingsBridgeClient((command, payload, scope) => call(command, payload, scope));
const domainClient = { call: (command, payload = {}) => call(command, payload) };

<SettingsWorkspace
  client={settingsClient}
  domainClient={domainClient}
  characterId={activeCharacterId}
/>;
```

Memoize both clients in the host component so page effects do not reload when the parent re-renders. Errors from the Tauri IPC bridge are propagated.

Provider API keys use the dedicated `settings.set_secret` command. The provider snapshot returns only a `has_api_key` flag; it never sends stored key material to the UI. Secrets are excluded from ordinary settings reads and exports.

## Pages and domain controls

The package exports separate page components for Appearance, Assistant/AI, Characters, Connections, Eye/Vision, News, Preferences, Skills and Help/About. The integrated Connections page edits provider metadata and credentials, route models and enablement, timeout/cooldown, default/manual route selection and failover. Character profiles support list/create/update/delete/activate. Vision controls show the stored Eye profile and Core capture permission, and expose only the processing modes supported by the Core. News and Skills panels are character-aware; Help/About reads diagnostics and MCP metadata only after an explicit request. Voice remains part of the separate Voice UI task.

The generic editor supports booleans, declared-choice fields, bounded numbers, strings, string arrays and structured JSON values. Character-scoped settings require a valid `characterId`.

## Verification

The Settings page and its domain panels are registered in the production route and use the typed Tauri IPC contract.
