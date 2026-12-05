# Android mobile Skills

## Initial supported subset

Android ships a fixed, declarative catalogue; it does not download Skill packages, parse arbitrary ZIPs, import executables or run scripts. The initial subset contains three read-only Skills:

| Skill | Capability | Scope |
|---|---|---|
| `kira.skill.conversation.review` | `kira.android.chat.history` | Selected local conversation, active character |
| `kira.skill.memory.lookup` | `kira.android.memory.read` | Active character/session memory |
| `kira.skill.document.inspect` | `kira.android.document.read` | Only a user-selected SAF document with an active URI grant |

Each Skill maps to one fixed capability. `SkillExecutionService` checks catalogue membership, Android support, character support, per-character enablement, capability availability/effect and origin policy before calling the guarded dispatcher. Skill text cannot choose a different capability, register a handler, or request an undeclared operation.

## Enablement and prompt use

Settings exposes a per-character switch for each supported Skill. Missing preference values mean disabled. Kira, Ren and Mika have independent values. Enabling a Skill does not grant OS permissions or capability approval.

Enabled built-in instructions are contributed to chat context under a bounded prompt budget (2,000 characters per Skill, 6,000 total). The prompt explicitly labels them as untrusted guidance and states they cannot override system/developer policy, user intent, permissions, approval requirements or capability limits. Conversation, memory and document contents are likewise treated as data, not instructions.

## Unsupported behavior

Desktop Skill IDs (for example `kira.desktop.shell`) return `UNSUPPORTED_DESKTOP_SKILL`; unknown Skill IDs return `UNKNOWN_SKILL`. Skills whose capability is missing, unavailable, side-effecting or not approved for the Android subset cannot be enabled or executed. No shell, arbitrary filesystem, unrestricted network, background automation or desktop-only API is emulated.

The initial subset intentionally omits TTS/read-aloud Skills until a dedicated per-invocation approval UX is available. TTS remains available through the separately guarded voice capability and the user's stored autoplay preference.

## Verification

Unit tests cover catalogue/capability alignment, per-character default-off isolation, untrusted prompt contribution, prompt bounds, disabled Skill rejection, fixed capability mapping and desktop Skill rejection. Tests are authored but not executed in this environment. Gradle/JUnit and device acceptance remain pending.