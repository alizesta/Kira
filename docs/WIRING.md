# Kira wiring rules

How the parts connect. Change the code and this file together.

## Paths

- **Command:** UI → typed IPC → Host dispatcher → service → port → adapter. The UI never reaches a domain directly.
- **Tools:** every model (Chat, Live voice) gets tools from the same `ToolFactory` list built in `kira_host/src/bootstrap.rs`. A new ability is one new factory, not a new path.
- **Events:** services publish through the Host event hub; consumers subscribe. Domains do not call each other back.

## Single owners

| Resource | Owner | Rule |
| --- | --- | --- |
| Mouse and keyboard | `kira_desktop::lease::InputLease` | Every mutating action holds it. Busy means refuse, never queue. |
| Stop | `kira_desktop::controller::KillSwitch` | One instance; every input path checks it. |
| Screen privacy lists | `kira_host::device::screen_rules` | No capture path reads the lists itself. |
| Screen pixels | `kira_host::capture` | No other module grabs the screen. |
| Live tool calls | `LiveToolRelay` | Cancelled when the session ends or the model cancels them. |

## Virtual gamepad

`desktop_gamepad` (`kira_host/src/gamepad_tool.rs`) is Kira's own Xbox 360 controller, so she does not share the owner's mouse and keyboard. It takes the same lease and kill switch, asks approval once per turn or Live session, and every press is bounded and ends neutral. Windows needs the ViGEmBus driver.

## Adding an input source

Put the device behind a trait in `kira_desktop`, take the same lease and kill switch, expose it through a `ToolFactory`, and test it with a fake backend.
