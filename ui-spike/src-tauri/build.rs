fn main() {
    // Only the single Host dispatch command is an app command. With an explicit app
    // manifest, a window may call it only if a capability grants `allow-kira-host-dispatch`
    // (see capabilities/main-window.json).
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["kira_host_dispatch"]));
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build configuration failed: {error:#}");
        std::process::exit(1);
    }
}
