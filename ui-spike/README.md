# Kira UI platform spike

This workspace is isolated from production. It does not alter Kira startup, runtime requirements, settings, or the legacy Qt UI.

## Included
- React + Vite page with 8 Glisse-backed glass surfaces.
- Persian RTL / English LTR toggle.
- Flat, frost and refraction-tier controls; the actual refraction effect must be confirmed on each host.
- Local streaming-text fixture and elapsed-time display.
- PySide6 QtWebEngine host and Tauri 2 / WebView2 scaffold.
- QWebChannel `kiraBridge` endpoint backed by `FakeCore`, exposing the same versioned command/event contract without hardware or production services.

The sample reply is local fixture text. The standalone spike still uses local fixture content. Production PySide6 startup can opt into `ui_engine=web` (or `KIRA_UI_ENGINE=web`) to load the built offline bundle through `kira/ui/web_shell.py`, with the production QWebChannel bridge. Chat is the only ready page; other registered destinations explicitly render Preview states.

## Pinned direct JavaScript dependencies

| Package | Version | License | Purpose |
|---|---:|---|---|
| react | 19.3.0 | MIT | UI runtime |
| react-dom | 19.3.0 | MIT | DOM renderer |
| vite | 8.4.1 | MIT | Dev server and bundler |
| @vitejs/plugin-react | 6.3.1 | MIT | React transform |
| glisse | 1.0.1 | MIT | Liquid-glass primitives |
| @tauri-apps/cli | 2.13.0 | Apache-2.0 OR MIT | Tauri dev/build CLI |

Tauri 2.13.0 and tauri-build 2.8.0 use Apache-2.0 OR MIT. No production dependency was added. All direct JavaScript and Rust crate versions are pinned. package-lock.json and Cargo.lock must be generated during the owner-run install so the resolved transitive graph is captured.

## Prerequisites
- Node.js 22.12+ for Vite 8.
- Python environment with PySide6 and QtWebEngineWidgets for the Qt host.
- Rust stable and MSVC C++ build tools for Tauri.
- Windows 11 22H2+ (build 22621) only for the DWM Mica/Acrylic check.

## Owner-run commands

In this directory:
    npm install
    npm run build
    python qt_host.py

For Tauri/WebView2, after the frontend install, run:
    npm run tauri dev
The Tauri scaffold is intentionally not wired into the production app. The standalone `qt_host.py` remains a FakeCore demonstration; the production host is composed by application bootstrap and binds the real `UIBridgeRuntime`.

## Measurements to record in docs/UI_PLATFORM_DECISION.md
1. Confirm live refraction over the marked backdrop in each host; frost-only is not a pass.
2. Check Persian shaping and mixed-direction text such as: مدل GPT-5 / C:\models\voice.onnx; repeat in English.
3. Scroll, type continuously, and trigger streaming; record dropped frames and input lag.
4. Record working set and GPU engine utilization at idle, scrolling, and streaming, including tool and sample interval.
5. Check Mica/Acrylic, frameless behavior, black/white surfaces, flicker and hit-testing.
6. If QWebChannel is evaluated, record median and P95 round-trip latency over at least 500 fixed-payload samples.

Do not infer results from browser-only rendering. Record both hosts independently.
