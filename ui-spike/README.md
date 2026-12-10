# Kira Tauri desktop host

The production React application and its dependency graph are owned by the canonical `ui/` npm workspace. This directory retains only the Tauri 2 native host scaffold and its Rust integration.

## Setup and commands

Run commands from the repository root:

- Install the single frontend dependency graph: `npm --prefix ui ci`
- Start the Tauri desktop app: `npm --prefix ui run tauri:dev`
- Build the frontend: `npm --prefix ui run build`
- Build the desktop bundle: `npm --prefix ui run tauri:build`
- Run frontend type checks: `npm --prefix ui run typecheck`

The Tauri configuration points Vite at `ui/` for both development and production assets. Do not add a second package manifest, lockfile, Vite root or React application under this directory.

`qt_host.py` is retained only as historical migration material while the remaining Qt host responsibilities are retired by their owning tracker tasks. It is not the canonical desktop entry point.
