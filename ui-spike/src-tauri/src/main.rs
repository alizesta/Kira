#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kira_app::diagnostics::HealthStatus;
use kira_host::bootstrap::{iso_now, Host, HostConfig};
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

mod data_dir;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use serde_json::Value;
use tauri::{Emitter, Manager, State, WindowEvent};

const EVENT_CHANNEL: &str = "kira-ipc-event";
const EVENT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const EVENT_STOP_GRACE: Duration = Duration::from_millis(250);

#[tauri::command]
fn kira_host_dispatch(host: State<'_, Arc<Host>>, raw_json: String) -> String {
    host.handle(&raw_json)
}

fn write_redacted_panic_notice(output: &mut impl Write) -> io::Result<()> {
    writeln!(output, "Kira desktop host: panic captured; details redacted")
}

fn write_startup_failure_notice(output: &mut impl Write) -> io::Result<()> {
    writeln!(output, "Kira desktop host failed to start; details redacted")
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn close_to_tray_enabled(response: &str) -> bool {
    serde_json::from_str::<Value>(response)
        .ok()
        .filter(|envelope| envelope.get("ok").and_then(Value::as_bool) == Some(true))
        .and_then(|envelope| {
            envelope
                .pointer("/payload/values/close_to_tray")
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
}

fn start_event_forwarder(
    app: tauri::AppHandle,
    host: Arc<Host>,
) -> io::Result<(Arc<AtomicBool>, JoinHandle<()>, Receiver<bool>)> {
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let crash_evidence = host.crash_evidence_handle();
    let (done_tx, done_rx) = sync_channel(1);

    let worker = thread::Builder::new()
        .name("kira-tauri-event-drain".to_owned())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                while !worker_stop.load(Ordering::Acquire) {
                    for envelope in host.drain_events(&iso_now()) {
                        // The frontend receives the original versioned IPC envelope unchanged.
                        let _ = app.emit(EVENT_CHANNEL, envelope);
                    }
                    thread::sleep(EVENT_POLL_INTERVAL);
                }
            }));
            let worker_succeeded = outcome.is_ok();
            let exit_code = Some(if worker_succeeded { 0 } else { 1 });
            let _ = crash_evidence.try_record_worker_exit("tauri_event_drainer", exit_code);
            let _ = done_tx.send(worker_succeeded);
        })?;

    Ok((stop, worker, done_rx))
}

fn stop_event_forwarder(
    stop: &AtomicBool,
    worker: JoinHandle<()>,
    done: &Receiver<bool>,
) -> bool {
    stop.store(true, Ordering::Release);
    match done.recv_timeout(EVENT_STOP_GRACE) {
        Ok(worker_succeeded) => {
            let joined = worker.join().is_ok();
            worker_succeeded && joined
        },
        Err(_) => {
            // A blocked event sink must not keep Runtime shutdown waiting indefinitely.
            drop(worker);
            false
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    // Install a payload-free fallback before constructing the Host. The Runtime-owned
    // Crash Evidence hook replaces it only after its bounded queue has started.
    std::panic::set_hook(Box::new(|_| {
        let stderr = io::stderr();
        let mut output = stderr.lock();
        let _ = write_redacted_panic_notice(&mut output);
    }));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![kira_host_dispatch])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if let Some(host) = window.app_handle().try_state::<Arc<Host>>() {
                    let request = serde_json::json!({
                        "protocol_version": 1,
                        "request_id": "native-close-policy",
                        "command": "settings.get",
                        "payload": { "keys": ["close_to_tray"] }
                    }).to_string();
                    let response = host.handle(&request);
                    let enabled = close_to_tray_enabled(&response);
                    if enabled {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .setup(|app| {
            let icon = tauri::image::Image::from_bytes(include_bytes!("../../../assets/kira_icon.png"))?;
            let show_item = MenuItem::with_id(app, "show", "Show Kira", true, None::<&str>)?;
            let hide_item = MenuItem::with_id(app, "hide", "Hide Kira", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit Kira", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &hide_item, &quit_item])?;

            let tray = TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Kira")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            let _ = app.manage(tray);
            Ok(())
        })
        .build(tauri::generate_context!())?;

    let data_dir = data_dir::resolve_data_dir(app.path().app_data_dir()?)?;
    let (host, mut runtime) = Host::start(HostConfig::new(data_dir)).map_err(io::Error::other)?;
    let host = Arc::new(host);

    if host.install_crash_evidence_panic_hook().is_err() {
        host.close();
        runtime.shutdown();
        return Err(io::Error::other("Crash Evidence panic hook could not be installed").into());
    }

    // Only the thread-safe Host is managed by Tauri. Runtime stays owned by this
    // main-thread stack frame for its full lifetime; it is never sent to a worker.
    if !app.manage(Arc::clone(&host)) {
        host.close();
        runtime.shutdown();
        return Err(io::Error::other("Tauri Host state could not be registered").into());
    }

    let (stop, event_worker, event_done) =
        match start_event_forwarder(app.handle().clone(), Arc::clone(&host)) {
            Ok(worker) => worker,
            Err(error) => {
                host.close();
                runtime.shutdown();
                return Err(error.into());
            }
        };

    let startup_health = host.startup_health_handle();
    let startup_health_for_events = startup_health.clone();
    let diagnostics = host.diagnostics_handle();
    let mut startup_ack_attempted = false;
    let exit_code = app.run_return(move |app_handle, event| {
        if matches!(event, tauri::RunEvent::Ready) && !startup_ack_attempted {
            startup_ack_attempted = true;
            let healthy = diagnostics
                .check_health(Some("tauri-startup"))
                .is_ok_and(|run| {
                    run.snapshot.complete && run.snapshot.overall == HealthStatus::Healthy
                });
            if !healthy || startup_health_for_events.mark_healthy().is_err() {
                app_handle.exit(1);
            }
        }
    });

    let event_worker_stopped = stop_event_forwarder(&stop, event_worker, &event_done);
    host.close();
    runtime.shutdown();
    if !event_worker_stopped || startup_health.mark_clean_shutdown().is_err() {
        if exit_code == 0 {
            return Ok(1);
        }
    }

    Ok(exit_code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => match u8::try_from(code) {
            Ok(code) => ExitCode::from(code),
            Err(_) => ExitCode::FAILURE,
        },
        Err(_) => {
            let stderr = io::stderr();
            let mut output = stderr.lock();
            let _ = write_startup_failure_notice(&mut output);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{write_redacted_panic_notice, write_startup_failure_notice};
    use std::io::{self, Write};

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }
    }

    #[test]
    fn redacted_panic_fallback_emits_only_a_fixed_payload_free_notice() {
        let mut output = Vec::new();
        write_redacted_panic_notice(&mut output).expect("write fixed notice");
        let notice = String::from_utf8(output).expect("UTF-8 notice");
        assert_eq!(
            notice,
            "Kira desktop host: panic captured; details redacted\n"
        );
        assert!(!notice.contains("secret panic payload"));
    }

    #[test]
    fn startup_failure_notice_never_includes_error_details() {
        let mut output = Vec::new();
        write_startup_failure_notice(&mut output).expect("write fixed notice");
        assert_eq!(
            String::from_utf8(output).expect("UTF-8 notice"),
            "Kira desktop host failed to start; details redacted\n"
        );
    }

    #[test]
    fn redacted_panic_fallback_returns_io_errors_without_panicking() {
        assert!(write_redacted_panic_notice(&mut FailingWriter).is_err());
        assert!(write_startup_failure_notice(&mut FailingWriter).is_err());
    }

    #[test]
    fn close_policy_hides_only_when_host_explicitly_enables_close_to_tray() {
        assert!(super::close_to_tray_enabled(
            r#"{"ok":true,"payload":{"values":{"close_to_tray":true}}}"#
        ));
        assert!(!super::close_to_tray_enabled(
            r#"{"ok":true,"payload":{"values":{"close_to_tray":false}}}"#
        ));
        assert!(!super::close_to_tray_enabled(
            r#"{"ok":false,"payload":{"values":{"close_to_tray":true}}}"#
        ));
        assert!(!super::close_to_tray_enabled(
            r#"{"ok":true,"payload":{"values":{"close_to_tray":"true"}}}"#
        ));
        assert!(!super::close_to_tray_enabled("not-json"));
        assert!(!super::close_to_tray_enabled("{}"));
    }
}
