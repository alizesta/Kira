# @kira/settings

The reusable Settings UI for the web shell. It consumes typed metadata from the Core settings catalogue; it does not define a second defaults store.

## Host integration

The host must pass an invoker that forwards a typed command through the active bridge transport and returns the full command response:

\`\`\`tsx
import { createSettingsBridgeClient } from "@kira/settings/bridge-client";
import { AppearanceSettingsPage } from "@kira/settings";
import "@kira/settings/styles.css";

const settingsClient = createSettingsBridgeClient(
  (command, payload, characterId) =>
    kiraBridge.invoke(command, payload, characterId)
);

<AppearanceSettingsPage client={settingsClient} characterId={activeCharacterId} />
\`\`\`

The invoke call above is the host adapter contract, not a global API. The Shell is responsible for connecting it to QWebChannel and preserving the bridge request envelope, including character_id.

The bridge adapter unwraps the dispatcher's payload.result, propagates bridge errors, and keeps secret updates on settings.set_secret. Never pass raw provider keys into ordinary settings.set calls.

## Pages

The package exports separate page components for Appearance, Assistant/AI, Characters, Connections, Eye/Vision, News, Preferences, Skills, and Help/About. The host registers them in its lazy page registry. Voice remains part of the separate Voice UI task.

The generic editor currently supports booleans, declared-choice fields, bounded numeric settings, and strings. Structured arrays/objects remain read-only until their domain-specific UI is implemented. Character-scoped settings require a valid characterId.

The package does not claim that the future Shell is connected yet. Page registration, production QWebChannel invocation, owner RTL screenshots, and owner-run typecheck/build remain pending.
