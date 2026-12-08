# UI Task G0 — Platform Spike Decision Record

> **Superseded by owner direction on 2026-12-08:** This document records the historical QtWebEngine/Tauri comparison spike only. Tauri 2 + WebView2 is the selected final desktop host. The final product must remove Qt entirely and contain one complete React UI backed by the Rust Core; the old Qt host is not a permanent fallback. See [Platform Rebuild Architecture](PLATFORM_REBUILD_ARCHITECTURE.md) and [the active tracker](../rust/PROJECT_TRACKER.md).


**Branch:** new-main  
**Historical state at archive time:** PROTOTYPE SCAFFOLD READY — OWNER PROBE PENDING  
**Historical decision at archive time:** NOT DECIDED. This is superseded by the explicit owner direction dated 2026-12-08 selecting Tauri 2 + WebView2 as the target host. Runtime acceptance is still required.

## 1. Reference environment

| Item | Known value |
|---|---|
| CPU | Intel Core i5-12100F |
| GPU | AMD Radeon RX 6600 XT, 8 GB |
| RAM | 32 GB DDR5 |
| OS | Windows version/build not yet supplied |
| Current desktop host | PySide6 |
| Existing DWM support | kira/winfx.py; system backdrops require Windows 11 build 22621+ |

## 2. Prototype delivered

The isolated ui-spike workspace contains:
- React 19.3.0 + Vite 8.4.1.
- Glisse 1.0.1 Glass/Button/Switch primitives wrapped by a spike-only GlassSurface adapter.
- Eight visible glass surfaces, Kira violet/cyan palette, glow toggle, flat/frost/refraction tier selector.
- Persian RTL and English LTR toggle.
- Local streaming-text fixture and elapsed-time display.
- PySide6 QWebEngineView host harness.
- Tauri 2.13.0 / WebView2 host scaffold.
- Offline-only CSP and no production runtime dependency changes.

The prototype is intentionally disconnected from Kira Core and KiraBridge. It is not a production UI implementation.

## 3. Dependency and licensing record

| Direct dependency | Pinned version | License | Purpose |
|---|---:|---|---|
| react | 19.3.0 | MIT | UI runtime |
| react-dom | 19.3.0 | MIT | DOM renderer |
| vite | 8.4.1 | MIT | Dev server/bundler |
| @vitejs/plugin-react | 6.3.1 | MIT | React transform |
| glisse | 1.0.1 | MIT | Liquid-glass primitives |
| @tauri-apps/cli | 2.13.0 | Apache-2.0 OR MIT | Tauri CLI |
| tauri | 2.13.0 | Apache-2.0 OR MIT | WebView2 host |
| tauri-build | 2.8.0 | Apache-2.0 OR MIT | Tauri build integration |

All are isolated under ui-spike; no dependency was added to requirements.txt or production startup. Direct versions are pinned. package-lock.json and Cargo.lock are intentionally not fabricated: generate them from the package registries during the owner-run install and commit the resolved lockfiles before considering the spike reproducible.

## 4. Evidence and technical constraints

- Glisse documents that a backdrop must be marked with data-glisse-backdrop; its image/video backdrops must be same-origin or CORS-enabled. The prototype marks its local scene backdrop. A refraction-tier label is not evidence that refraction is active.
- Glisse documents Chromium's live-page refraction path and a fallback to frost/rim where that path is unavailable. Each host must be inspected separately.
- PySide6 currently declares a broad supported range (>=6.7,<7) in requirements.txt. The actual installed Qt/Chromium build and availability of QtWebEngineWidgets on the owner's machine are not yet verified.
- QWebEngineView is the Qt WebEngine widget; QWebChannel is the Qt transport exposed to the page. The Qt harness includes an isolated fixed-payload QWebChannel echo bridge and a 500-sample median/P95 benchmark; it is not connected to Kira Core.
- Tauri 2 on Windows uses the system WebView2 runtime. Its scaffold is separate from the PySide6 host; the same built frontend is intended to be loaded in both.
- DWM Mica/Acrylic support is already guarded by kira/winfx.py and Windows build 22621+. The Qt host exposes an off/Mica/Acrylic selector. The Tauri scaffold does not yet implement a custom DWM backdrop integration; record its native default window behavior separately. The owner must verify the actual OS build and visual result.

## 5. Owner-run commands

From repository root:

```powershell
cd ui-spike
npm install
npm run build
python qt_host.py
```

For the Tauri/WebView2 host:

```powershell
npm run tauri dev
```

The Qt host requires PySide6.QtWebEngineWidgets in the active environment. Tauri requires Rust stable, MSVC C++ build tools and WebView2. Do not run these commands against the production application; this is a standalone spike.

## 6. Required measurements — not yet performed

| Probe | QtWebEngine | Tauri/WebView2 |
|---|---|---|
| Live refraction visible over marked backdrop (not frost-only) | OWNER PENDING | OWNER PENDING |
| Persian RTL shaping and mixed-direction text | OWNER PENDING | OWNER PENDING |
| English LTR layout | OWNER PENDING | OWNER PENDING |
| Continuous typing and scroll smoothness | OWNER PENDING | OWNER PENDING |
| Streaming demo at 50 updates/sec; dropped frames/input lag | OWNER PENDING | OWNER PENDING |
| Idle / scroll / streaming working set | OWNER PENDING | OWNER PENDING |
| GPU engine utilization and sampling interval | OWNER PENDING | OWNER PENDING |
| Mica/Acrylic and window-frame behavior | OWNER PENDING | Native default only; OWNER PENDING |
| Black/white artifacts, flicker, hit testing | OWNER PENDING | OWNER PENDING |
| QWebChannel median/P95 over >=500 fixed-payload round trips | PROBE IMPLEMENTED; OWNER RUN PENDING | N/A |

Record Windows build, Qt version, WebView2 runtime version, Node version, GPU driver, measurement tool and sampling interval with the results. The Qt harness exposes a fixed-payload echo bridge and a 500-sample UI benchmark button; run it in the Qt host and record the displayed median/P95 values. Do not estimate latency from unrelated timings.

## 7. Decision thresholds

No numeric performance target is declared achieved. The owner should reject a host if:
- refraction is not active and only blur/frost is visible;
- Persian mixed-direction text is clipped, reordered incorrectly or unreadable;
- typing/scrolling has visible stutter under the stated workload;
- memory/GPU use is materially worse than the legacy Qt baseline;
- window composition causes flicker, artifacts or unreliable hit testing.

If neither host passes, retain the documented Qt Widgets + CPU-baked glass Plan B. If one host passes, record the measured reason for selecting it and keep the other as an optional future shell only if its maintenance cost is justified.

## 8. Current conclusion

**No-go / go decision is pending owner evidence.** The source scaffold is ready for the owner-run probe, but Task G0 remains open. UI Task 2 must remain blocked until the host decision and measurements are recorded.
