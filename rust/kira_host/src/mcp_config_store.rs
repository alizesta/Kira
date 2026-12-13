//! Host-owned filesystem access for the user-authored MCP configuration.
use kira_app::mcp_config::{self, McpConfig, MAX_FILE_BYTES};
use std::fs;
use std::path::Path;

pub const FILE_NAME: &str = mcp_config::FILE_NAME;

/// Load the configuration without following symlinks or accepting oversized/non-UTF-8 files.
pub fn load(data_dir: &Path) -> McpConfig {
    let path = data_dir.join(FILE_NAME);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return McpConfig::default();
        }
        Err(error) => return fail_closed(error.kind().to_string()),
    };
    if meta.file_type().is_symlink() {
        return fail_closed("configuration path must not be a symbolic link".into());
    }
    if !meta.is_file() {
        return fail_closed("configuration path is not a regular file".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return fail_closed("file is larger than 1 MiB".into());
    }
    match fs::read(&path).map(String::from_utf8) {
        Ok(Ok(text)) => mcp_config::parse(&text),
        Ok(Err(_)) => fail_closed("file is not valid UTF-8".into()),
        Err(error) => fail_closed(error.kind().to_string()),
    }
}

fn fail_closed(error: String) -> McpConfig {
    McpConfig {
        error: format!("{FILE_NAME}: {error}"),
        ..Default::default()
    }
}
