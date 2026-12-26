fn main() {
    // App commands are explicitly allowlisted per window capability. The companion
    // gets only its own hide action and a route back to the main window.
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["aone_host_dispatch", "aone_companion_toggle", "aone_companion_hide", "aone_main_focus"]));
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build configuration failed: {error:#}");
        std::process::exit(1);
    }
}
