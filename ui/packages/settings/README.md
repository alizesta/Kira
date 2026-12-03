# @kira/settings

The reusable Settings UI for Kira's bundled WebShell. It consumes the canonical Core settings catalogue and does not define a parallel defaults store.

## Host integration

The Qt WebChannel shell exposes a callback-based `dispatch(rawRequest, callback)` method. Use the provided adapters rather than inventing an invoke method:

```tsx
import { SettingsWorkspace } from "@kira/settings";
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
import { createQWebChannelDomainClient } from "@kira/settings/domain-client";
import "@kira/settings/styles.css";

const settingsClient = createQWebChannelSettingsClient(window.kiraBridge);
const domainClient = createQWebChannelDomainClient(window.kiraBridge);

<SettingsWorkspace
  client={settingsClient}
  domainClient={domainClient}
  characterId={activeCharacterId}
/>;
```

Memoize both clients in the host component so page effects do not reload when the parent re-renders. Both adapters send the canonical versioned request envelope, unwrap the dispatcher's `payload.result`, and propagate Bridge errors.

Provider API keys use the dedicated `settings.set_secret` command. The provider snapshot returns only a `has_api_key` flag; it never sends stored key material to the UI. Secrets are excluded from ordinary settings reads and exports.

## Pages and domain controls

The package exports separate page components for Appearance, Assistant/AI, Characters, Connections, Eye/Vision, News, Preferences, Skills and Help/About. The integrated Connections page edits provider metadata and credentials, route models and enablement, timeout/cooldown, default/manual route selection and failover. Character profiles support list/create/update/delete/activate. Vision controls show the stored Eye profile and Core capture permission, and expose only the processing modes supported by the Core. News and Skills panels are character-aware; Help/About reads diagnostics and MCP metadata only after an explicit request. Voice remains part of the separate Voice UI task.

The generic editor supports booleans, declared-choice fields, bounded numbers, strings, string arrays and structured JSON values. Character-scoped settings require a valid `characterId`.

## Verification

The Settings page and its domain panels are registered in the bundled WebShell route and use the actual Qt WebChannel callback contract. Owner-run typecheck/build, QWebChannel runtime verification, Windows persistence validation, Persian RTL / English LTR screenshots and visual acceptance are still required before release.
