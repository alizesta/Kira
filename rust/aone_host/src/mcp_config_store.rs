//! Host-owned filesystem access for the user-authored MCP configuration.
use aone_app::mcp_config::{self, McpConfig, MAX_FILE_BYTES};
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


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_a_valid_empty_configuration() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        let config = load(directory.path());
        assert!(config.error.is_empty());
        assert!(config.servers.is_empty());
    }

    #[test]
    fn oversized_configuration_fails_closed() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        fs::write(directory.path().join(FILE_NAME), vec![b' '; MAX_FILE_BYTES as usize + 1])
            .expect("write oversized configuration");
        let config = load(directory.path());
        assert!(config.servers.is_empty());
        assert!(config.error.contains("larger than 1 MiB"));
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_link_configuration_is_rejected() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().expect("temporary data directory");
        let target = directory.path().join("outside.json");
        fs::write(&target, r#"{"servers":{}}"#).expect("write target configuration");
        symlink(&target, directory.path().join(FILE_NAME)).expect("create config symlink");

        let config = load(directory.path());
        assert!(config.servers.is_empty());
        assert!(config.error.contains("symbolic link"));
    }
}
