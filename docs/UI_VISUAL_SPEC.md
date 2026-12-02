# Kira Chat & Dashboard — Visual Specification (Source-Derived)

**Snapshot:** 2026-12-02, branch new-main  
**Status:** Source-derived specification only. No target-machine render or pixel comparison was performed.  
**Rule:** This document records current code values. It does not declare that every visual state has been approved or rendered.

## 1. Skin activation and ownership

The chat surface is built in VoiceSettingsController.build_chat_tab(). On appearance application, kira/ui/appearance_runtime.py applies the global stylesheet and current character theme, then calls:
1. apply_chat_shell(context) — three-column dashboard layout, navigation, portrait/action/mood areas and responsive behavior.
2. apply_dashboard_chat(context) — message bubbles, Today chip, chat header icons, composer pill, typing box and portrait refinements.

This order matters: dashboard_chat expects the shell's widgets to exist. Both modules move and restyle existing widgets; they must not recreate widgets or discard their signal connections. SessionController.apply_chat_theme() can replace the page stylesheet after a character switch, so the dashboard wrappers and character style must remain compatible with that reapplication.

Files of record:
- kira/theme.py — base app stylesheet, per-character palette and chat page stylesheet.
- kira/ui/chat_shell.py — dashboard columns, sidebar/navigation, greeting/stat/mood/right rail, compact/reflow rules.
- kira/ui/dashboard_chat.py — bubble painter, composer pill, Today chip, typing box, header icons and portrait.
- kira/ui/dash_theme.py — runtime hue remapping for inline CSS/SVG icons.
- kira/ui/appearance_runtime.py — ordering and native window effect application.
- kira/ui/ui_icons.py — SVG icon rendering and character face conversion.
- docs/DASHBOARD_UI_HANDOFF.md — reference comparison history and known not-yet-rendered differences.

## 2. Base application design tokens

The application is dark-first in the inspected QSS. No approved light palette or light-mode screenshot was supplied.

| Token | Current source value | Usage |
|---|---|---|
| Base background | #0A0A1C | Main application/window default |
| Main text | #EAF2FF | Labels, inputs and chat text |
| Title accent | #A6F7FF | Primary title/cyan emphasis |
| Hint | #A9B4D2 | Secondary/help text |
| Status | #8E9BC4 | Status and metadata |
| Section title | #C8B8FF | Section labels |
| Primary violet | #8C63FF | Active/primary controls |
| Cyan accent | #35D9F2 | Secondary/focus accents |
| Stop/magenta | #A83261 | Stop/destructive-accent button |
| Popup/tooltip surface | #120F26 | Popup and tooltip backgrounds |
| Base font stack | Vazirmatn, Segoe UI, Tahoma | Base stylesheet, 10 pt |

General QSS uses opaque popup surfaces for legibility (GLASS_OPAQUE) and supports GLASS_TINTS. build_style(effect, appearance) applies background color, brightness and transparency, with a glow/border-alpha calculation. These are actual QSS implementation defaults, not a separate design-token package yet.

## 3. Chat shell base skin

The initial shell stylesheet in chat_shell.py uses:
- Page gradient: #09050f → #140a2b (diagonal).
- Brand: #c4a6ff, 26 px, weight 800, letter spacing 2 px; subtitle #c9b8f5, 12 px.
- Navigation: transparent, #cbbcff, 14 px, radius 12 px, padding 10×14 px; hover #1a1038; checked horizontal gradient #4b2bb8 → #6d3fe0.
- Sidebar cards (profile/playlist/quote/stat/actions): rgba(18,10,38,178), border rgba(91,63,150,150), radius 16 px.
- Avatar card: rgba(15,8,36,168), border rgba(91,63,150,150), radius 20 px.
- Chat card: rgba(18,10,38,92), border rgba(91,63,150,135), radius 20 px.
- Text hierarchy: greeting 24 px / weight 600, character name 15 px / weight 600, section labels 12 px, secondary labels 11–13 px.
- Character tabs: radius 12 px, padding 6×10 px, minimum height 40 px; active tab is a darker violet surface with border.
- Conversation rows: radius 10 px; active background #1a1038; metadata #9a86c9.
- Round icon control: 38×38 px, radius 19 px.
- Add/action buttons: generally radius 12 px, 6–8 px internal padding.
- Chat shell left column uses nominal LEFT_WIDTH = 250 px plus a 5 px holder allowance. The conversation list itself is a child in this fixed-width rail.
- Avatar/right card width is remeasured on resize and clamps to 185–250 px (23% of available width). The existing hand-off records that the portrait is hidden below 640 px.
- _compact_for_size() reduces navigation heights at short/tiny sizes; resize_chat_shell() also adjusts left and history widths. The exact final geometry depends on current page width and is not a fixed 1536 px canvas.

## 4. Dashboard chat components

dashboard_chat.py supplies an additional visual layer:

| Element | Source token/value |
|---|---|
| User bubble | #1f1445 |
| Assistant bubble | #171034 |
| Bubble border | #2b1b57 |
| Bubble radius | 16 px |
| Text | #f1ecff |
| Metadata | #8f7bc0 |
| Tick accent | #8b5cf6, character-overridable |
| Avatar size | 52 px |
| Bubble table cell padding | user 11 px, assistant 12 px |
| Bubble outer margins | 7 px vertical |
| Bubble painter padding | x 16 px, top 14 px, bottom 10 px |
| Left/right reference column ratio | 0.166 / 0.257 (approximately 255 / 395 px at 1536 px reference width) |
| Composer surface | rgba(18,10,38,190), border #6d4bc2, radius 26 px, minimum height 62 px |
| Sparkle/tool tray button | 40×40 px, radius 22 px |
| Send button | 44×44 px, radius 22 px |
| Today chip | #150c2e, border #2a1a52, radius 12 px, padding 4×16 px |
| Typing card | #120a26, border #2a1a52, radius 14 px |
| Header icons | transparent surface, #cbbcff default, 16 px glyph size |

Bubble shapes are painted behind transparent QTextDocument tables; the painter uses the real text-block geometry and the table padding to distinguish user and assistant rows. Time/ticks/action icons share the bubble footer row. Restored history without a real timestamp must not be assigned a fabricated one.

Composer layout is the single pill/tray model: the left sparkle/Eye button opens the legacy toolbar tray; input, emoji, attachment, stop and send controls remain present. The old toolbar functions must not be dropped when re-skinning.

## 5. Character palettes and tinting

The base character palettes are defined in theme.py:

| Character | Main | Secondary | Deep RGB | Bubble | Name |
|---|---|---|---|---|---|
| Kira | #9C7BFF | #35D9F2 | (10, 10, 28) | #252052 | #D9D0FF |
| Ren | #FF5964 | #35D9F2 | (30, 8, 18) | #351824 | #FFB0B7 |
| Mika | #FF4D91 | #58D9FF | (36, 8, 30) | #3C1730 | #FFB3D0 |

A custom character profile can override its main theme color through theme_color. The code derives deep/bubble/name values from that custom color; invalid values fall back to the base palette.

The dashboard overlay adds a second hue transform:
- Ren dashboard hue: main 354°, secondary 146°, tick color #35d07f.
- Mika dashboard hue: main 326°, secondary 312°, tick color #ff8acb.
- Kira uses the original violet/cyan values.

dash_theme.tone()/css() recolor hex and rgb()/rgba() literals only in the defined hue ranges, preserving low-saturation greys/whites. Icons remember their original icon spec and are repainted on retheme. Avoid introducing a raw accent color into a dashboard stylesheet unless it is intentionally outside these palette transforms.

## 6. Appearance effect, translucency and glow

The appearance map is:
- Background color: user-selected hex color; default #0A0A1C.
- Brightness: clamped to 40–150%.
- Transparency: clamped to 0–100; default 28 in the character style calculation.
- Glow: clamped to 0–100; default 58 in the character style calculation (the session glow path has its own fallback value when the setting is absent).
- Window effect: off, mica or acrylic.

appearance_tint() blends the deep character surface with a custom background color by 35% only when the background differs from the default, then applies brightness. character_style() computes card alpha from transparency, clamped to 0.34–0.94; Mica caps alpha at 0.62 and Acrylic at 0.46. It paints the main chat page as one flat character-colored surface; avatar/history/chat/composer cards are transparent within it.

SessionController.apply_chat_theme() uses the character's main color for glow. The blur radius is 14 + (glow × 0.38), and glow alpha is approximately 54 + (glow × 0.92). appearance_runtime also updates global button/icon/neon effects and applies the platform window effect. These operations are runtime/Qt-owned and should remain outside the pure palette data.

## 7. Layout, spacing, direction and typography

| Concern | Current source behavior |
|---|---|
| Window minimum | 360×320 px via window_fluid_guard |
| Fluid layout default | margins 12,10,12,12 px; spacing 10 px; SetMinAndMaxSize |
| Chat outer layout | zero margins; 8 px spacing |
| Conversation sidebar | nominal fixed width 154 px before dashboard repositioning |
| Dashboard left rail | nominal 250 px + 5 px holder |
| Avatar/right card | clamped 185–250 px; hidden below 640 px per hand-off |
| General direction | Persian/English page direction is localized; selected dashboard controls are deliberately LTR and labels align via %ALIGN% |
| Font | Base QSS 10 pt; dashboard uses explicit 11–28 px sizes as recorded above |
| Page scrolling | Responsive QScrollArea with horizontal/vertical scrollbars as needed; page widgets expand without fixed minimum widths where possible |

The code contains both fixed nominal sizes and resize-derived dimensions. A replacement must preserve the breakpoints, scroll behavior and the measured available-page width; scaling every element from full window width would be incorrect because global navigation also occupies width.

## 8. Icons and artwork

- Icon renderer: kira/ui_icons.py make_icon(); SVG assets live under assets/icons and are recolored for normal/hover/checked/disabled states.
- The current set includes chat/navigation, phone, mic/speaker, send/stop, attachment/image, settings/sliders, monitor/eye, mood/emotion and utility icons.
- Character face/emotion SVGs are converted by the icon helper into the cat-face presentation used in the Mood card.
- Dashboard uses dash_theme.set_icon()/set_pixmap() to preserve source icon specs for character retheme.
- Artwork assets are not UI screenshots:
  - assets/characters/{kira,ren,mika}_chat_background.jpg
  - assets/dashboard/{kira,ren,mika}_portrait.jpg/png as present in the repository.
- Kira's current right-side portrait uses assets/dashboard/kira_portrait.jpg. Per-character portrait PNGs can be used when present; otherwise the animated avatar remains according to the shell/portrait logic.

## 9. Responsive and interaction states requiring visual parity

The target review must cover:
- Full shell at wide desktop: all three columns, Quick People, conversations, centre history/composer, right portrait/mood/quote.
- Medium window: conversation/history widths clamp; cards do not clip; controls remain reachable.
- Narrow width: right portrait hidden at the documented breakpoint, compact nav heights, scrollable page and no horizontal clipping.
- Busy/streaming: typing box, stop state, stream text and progress.
- Empty/history-loaded chat: greeting, Today chip behavior, history bubbles without fabricated timestamps.
- Character switching: Kira/Ren/Mika palette, portrait, background, icon retheme, conversation list and mood state.
- Journal mode: chat card hidden, NewsFeedPanel shown in centre, character-specific content; switch back restores chat.
- Voice state: live Call toggle mirrors Voice page; Voice action mirrors speaker toggle; no duplicate event/control state.
- Hover/pressed/disabled/checked states for nav, composer, message actions, icons and settings controls.
- RTL Persian and LTR English, especially mixed Latin filenames/model IDs and composer alignment.
- Acrylic/Mica/off on supported and unsupported Windows systems.

## 10. Existing visual hand-off findings

docs/DASHBOARD_UI_HANDOFF.md records the existing reference-matching work and the following unresolved or not independently verified points:
- The target font is described as a rounded geometric sans (Poppins/Nunito-like); the current application uses the system font stack. A licensed/OFL font asset and owner approval are absent.
- Some reference cards were described as translucent glass over the background, while current dashboard surfaces have mixed opacity. Exact match is not established.
- Quick People character badges still have emoji/text badges in parts of the design hand-off; icon replacement must be visually checked against current code.
- Bubble corners and typing box have not been independently confirmed in a current target-machine render.
- The old hand-off says no pixel-by-pixel comparison was completed. Its offscreen Qt pass is historical and not a substitute for the owner's current Windows/DPI run.
- Dashboard reference size (1536×1024) is described in the hand-off; a screenshot comparison at that size and narrow widths remains outstanding.

This document does not resolve those differences. They require rendered screenshots and owner visual approval.

## 11. Required screenshot/approval set

**Status: UNKNOWN / NOT SUPPLIED.** The current repository tree contains portrait and chat-background artwork, but no owner-provided UI screenshot set. These are not interchangeable with screenshots of the rendered application.

Please attach the following before a pixel-parity task is accepted:

| Target | Theme | Language | Width class | Required evidence |
|---|---|---|---|---|
| Chat + shell | Dark | Persian | Wide | Full window, chat history, composer, all three columns |
| Chat + shell | Dark | English | Wide | Same layout with English labels |
| Chat + shell | Dark | Persian | Narrow | Compact/nav/scroll behavior |
| Chat + shell | Dark | English | Narrow | Compact/nav/scroll behavior |
| Settings pages | Dark | Persian | Wide | At least Voice, AI, Appearance and General |
| Settings pages | Dark | English | Wide | Same settings pages |
| Settings pages | Dark | Persian | Narrow | Labels, controls and scrolling |
| Settings pages | Dark | English | Narrow | Labels, controls and scrolling |
| Chat + shell | Light | Persian/English | Wide/narrow | Only if a supported light theme is intended; current source evidence for an approved light palette is absent |

For each capture include the app version/commit, Windows version, display scale/DPI, physical resolution and whether Acrylic/Mica is enabled. Include the reference image used for comparison and distinguish reference from actual-app screenshots.

## 12. Acceptance gate

Source inventory is complete, but visual acceptance is not. Do not mark the UI redesign pixel-matched until:
1. Owner supplies the screenshot set and confirms which reference is authoritative.
2. Target Windows renders are captured at wide and narrow widths, fa and en, with theme/effect metadata.
3. Chat/history/typing/composer/Journal/Voice/settings states are checked against the screenshots.
4. Any font/license and light-theme decision is explicit.
5. The relevant owner-run Qt/UI tests and runtime checks pass.
