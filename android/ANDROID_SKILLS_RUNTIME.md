# Android Skills Runtime

## Security model

Android Skills are declarative, application-owned descriptors. No downloaded Skill source, scripts, expressions or executable payloads are evaluated. A Skill ID resolves to one fixed capability ID in AndroidSkillCatalog; Skill input cannot choose a capability, register a handler or alter the origin.

Only enabled Skills for the active character are included in the bounded chat-context contribution. Their instruction text is explicitly labeled untrusted guidance and cannot override system/developer policy, user intent, Android permissions, dispatcher approval requirements or capability limits. The context composer drops the Skill block if it cannot fit the configured system-instruction budget.

Per-character enablement is stored through CharacterPreferencesRepository under skill.enabled.<skill-id-suffix>. Missing values mean disabled. Enabling a Skill does not grant an OS permission or approve a sensitive action.

## Initial Android subset

| Skill ID | Fixed capability | Risk |
|---|---|---|
| kira.skill.conversation.review | kira.android.chat.history | Read-only, selected conversation only |
| kira.skill.memory.lookup | kira.android.memory.read | Read-only, active character/session scope |
| kira.skill.document.inspect | kira.android.document.read | Read-only, user-selected SAF URI grant only |
| kira.skill.voice.read_aloud | kira.android.voice.speak | Device output; one-use user confirmation required |

No Skill currently maps to device output (including TTS), local-memory writes, provider credential setup, route configuration, screen capture, notifications or camera. TTS remains available through its separately approved UI capability, but is excluded from the initial Skills subset because it is a device side effect rather than read-only access. These remain outside the mobile Skill allowlist even where the lower-level capability dispatcher supports a separately approved UI operation.

## Execution

SkillExecutionService accepts a Skill ID, active local identity, character, bounded capability input and optional one-use confirmation token. It rejects unknown IDs, kira.desktop.* Skills, disabled Skills, unsupported characters, unavailable capabilities and any risk/capability mismatch. It then invokes a fixed SkillCapabilityGateway bound by KiraContainer to AndroidCapabilityDispatcher.dispatchFromSkill.

The dispatcher independently enforces local scope, strict capability schema, OS permission or SAF grant, origin policy, confirmation token, concurrency, timeout and output limits. The initial Skill descriptors are read-only. Any future device-output Skill must add a user approval flow and a one-use token bound to the exact input, character and account/device scope before it can be added. No Skill execution result is considered successful until the dispatcher returns success.

The current canonical Core/Harness tool-call contract is tracked separately under AND-029 and remains blocked pending a server-owned versioned API. The runtime service and prompt metadata are exposed in the Android container, but no invented API endpoint or parallel chat orchestration path is introduced here.

## Verification state

JUnit coverage is authored for unique/implemented catalog mappings, per-character default-off enablement, bounded untrusted prompt contribution, fixed capability mapping, approval-token forwarding, disabled-skill rejection and desktop-skill rejection. Chat-context integration coverage verifies only enabled Skill guidance is added and remains within budget. Tests and Gradle compilation have not been run; Android device/emulator validation remains pending.