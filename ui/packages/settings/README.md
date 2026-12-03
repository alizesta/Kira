# @kira/settings

The reusable Settings UI for the web shell. It consumes typed metadata from the Core settings catalogue; it does not define a second defaults store.

## Host integration

The Qt WebChannel shell exposes a callback-based dispatch method. Use the provided adapter rather than inventing an invoke method:

\`\`\`tsx
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
import { AppearanceSettingsPage } from "@kira/settings";
import "@kira/settings/styles.css";

const settingsClient = createQWebChannelSettingsClient(window.kiraBridge);

<AppearanceSettingsPage client={settingsClient} characterId={activeCharacterId} />
\`\`\`

Memoize the Settings client in the host component so page effects do not reload when the parent re-renders. For a different transport, use createSettingsBridgeClient with an invoker that resolves to the complete versioned bridge response.

The Qt adapter sends the canonical request envelope, includes character_id when supplied, parses the callback's JSON response and unwraps the dispatcher's payload.result. Bridge errors are propagated. Secret updates always use settings.set_secret; never pass raw provider keys into ordinary settings.set calls.

## Pages

The package exports separate page components for Appearance, Assistant/AI, Characters, Connections, Eye/Vision, News, Preferences, Skills, and Help/About. The host registers them in its lazy page registry. Voice remains part of the separate Voice UI task.

The generic editor currently supports booleans, declared-choice fields, bounded numeric settings, and strings. Structured arrays/objects remain read-only until their domain-specific UI is implemented. Character-scoped settings require a valid characterId.

The package does not claim that the future Shell is connected yet. Page registration in the production bundle, owner RTL screenshots, and owner-run typecheck/build remain pending.
