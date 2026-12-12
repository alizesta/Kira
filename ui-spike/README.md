# Kira Windows host measurement utility

The production desktop application is owned by the canonical `ui/` React workspace and `ui/src-tauri/` Rust/Tauri host. There is no Tauri crate, frontend application, or bridge-contract source under this directory.

This directory retains only `Measure-WindowsHost.ps1`, an owner-run Windows sampler for recording Kira process, WebView2, system, GPU, DPI and resource measurements. Run it from the repository root on Windows PowerShell; see the script parameters for duration, sampling interval, process selection and output location.

The canonical versioned IPC schema remains `kira/ui_bridge/ui-bridge-v1.schema.json`; its generated TypeScript contract lives only at `ui/src/bridge/contracts.ts`. Do not add a second frontend, Tauri host, package manifest, lockfile or generated contract here.
