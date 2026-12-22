//! Characterization of Host startup phase failures (OPT-077). A mandatory startup phase that
//! fails must abort `Host::start`; the process must not continue with a half-built Host.
use kira_host::bootstrap::{Host, HostConfig};

fn headless_config(data_dir: std::path::PathBuf) -> HostConfig {
    let mut config = HostConfig::new(data_dir);
    config.device_inventory_enabled = false;
    config
}

#[test]
fn start_aborts_when_the_data_directory_cannot_be_created() {
    let directory = tempfile::tempdir().expect("temporary directory");
    // A regular file where a directory is required makes the first startup phase fail.
    let blocker = directory.path().join("not-a-directory");
    std::fs::write(&blocker, b"file").expect("blocking file");
    let config = headless_config(blocker.join("data"));
    let Err(message) = Host::start(config) else {
        panic!("Host must not start without a usable data directory");
    };
    assert!(!message.is_empty());
}

#[test]
fn start_aborts_when_the_chat_database_has_an_unknown_layout() {
    let directory = tempfile::tempdir().expect("temporary directory");
    // The chat store opens after the Runtime has started; an unknown legacy layout fails closed
    // and must abort startup without touching the file.
    let database = directory.path().join("kira_memory.sqlite3");
    {
        let connection = rusqlite::Connection::open(&database).expect("legacy database");
        connection
            .execute_batch("CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT); PRAGMA user_version=0;")
            .expect("unknown layout");
    }
    let Err(message) = Host::start(headless_config(directory.path().to_path_buf())) else {
        panic!("Host must not start with an unusable chat database");
    };
    assert!(message.contains("messages.role"), "unexpected error: {message}");
    let connection = rusqlite::Connection::open(&database).expect("reopen untouched database");
    let columns: i64 = connection
        .query_row("SELECT count(*) FROM pragma_table_info('messages')", [], |row| row.get(0))
        .expect("column count");
    assert_eq!(columns, 2, "the unusable database must stay untouched");
}

#[test]
fn startup_runs_every_phase_in_the_load_bearing_order() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let mut config = headless_config(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("headless start");
    // Settings secret recovery stays before provider reconciliation (SEC-003/SEC-014), and the
    // Runtime starts before the chat store opens.
    assert_eq!(
        host.startup_phases(),
        [
            "open_credential_vault",
            "open_research_store",
            "create_safety_services",
            "create_profile_session_diagnostics",
            "create_settings_service",
            "create_media_services",
            "create_memory_emotion_domain",
            "build_and_start_runtime",
            "recover_settings_secrets",
            "open_chat_store",
            "load_provider_routing",
            "build_gateway_and_planner",
            "create_presence_prompt_news",
            "open_kode",
            "install_live_memory_provider",
            "open_projects",
            "create_chat_service",
            "create_tool_setup",
            "attach_chat_runtime",
            "register_host_ipc",
            "register_skills_and_mcp",
            "install_composite_tools",
            "register_settings_and_brain_ipc",
        ]
    );
    host.close();
    runtime.shutdown();
}
