fn main() {
    // App commands are explicitly allowlisted per window capability. The companion
    // gets only its own hide action and a route back to the main window.
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["kira_host_dispatch", "kira_companion_toggle", "kira_companion_hide", "kira_main_focus"]));
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build configuration failed: {error:#}");
        std::process::exit(1);
    }
}
