use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const INSTALL_PATH_RELATIVE: &str = "ProjectKira/install_path.txt";

pub fn candidate_data_dirs(
    explicit: Option<PathBuf>,
    installer_path: Option<PathBuf>,
    a_drive_available: bool,
    local_app_data: Option<PathBuf>,
    app_data_fallback: PathBuf,
) -> Vec<PathBuf> {
    let primary = if let Some(path) = explicit {
        path
    } else if let Some(path) = installer_path {
        path
    } else if cfg!(windows) && a_drive_available {
        PathBuf::from("A:/Project KIRA/Kira Attachments")
    } else if let Some(local) = local_app_data.as_ref() {
        local.join("Kira")
    } else {
        app_data_fallback.clone()
    };

    let mut candidates = vec![primary];
    if let Some(local) = local_app_data {
        candidates.push(local.join("Kira"));
    }
    candidates.push(app_data_fallback);

    let mut unique = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if !unique.iter().any(|existing: &PathBuf| existing == &candidate) {
            unique.push(candidate);
        }
    }
    unique
}

fn installer_data_dir(local_app_data: Option<&Path>) -> Option<PathBuf> {
    let local = local_app_data?;
    let path = local.join(INSTALL_PATH_RELATIVE);
    let value = fs::read_to_string(path).ok()?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(PathBuf::from(value))
}

fn writable_directory(path: &Path) -> bool {
    if fs::create_dir_all(path).is_err() {
        return false;
    }
    for attempt in 0..16_u8 {
        let probe = path.join(format!(
            ".kira-write-probe-{}-{attempt}.tmp",
            std::process::id()
        ));
        let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(&probe) else {
            continue;
        };
        let write_ok = file.write_all(b"kira").is_ok() && file.sync_all().is_ok();
        drop(file);
        let remove_ok = fs::remove_file(&probe).is_ok();
        return write_ok && remove_ok;
    }
    false
}

fn configure_cache_environment(data_dir: &Path) {
    let hub_cache = data_dir.join("huggingface").join("hub");
    let variables = [
        ("KIRA_DATA_DIR", data_dir.to_path_buf()),
        ("HF_HOME", data_dir.join("huggingface")),
        ("HUGGINGFACE_HUB_CACHE", hub_cache.clone()),
        ("HF_HUB_CACHE", hub_cache),
        ("TORCH_HOME", data_dir.join("cache").join("torch")),
        ("XDG_CACHE_HOME", data_dir.join("cache")),
        ("PIP_CACHE_DIR", data_dir.join("cache").join("pip")),
    ];
    for (name, value) in variables {
        env::set_var(name, value);
    }
}

pub fn resolve_data_dir(app_data_fallback: PathBuf) -> io::Result<PathBuf> {
    let explicit = env::var_os("KIRA_DATA_DIR")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty());
    let local_app_data = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let installer_path = installer_data_dir(local_app_data.as_deref());
    let a_drive_available = cfg!(windows) && Path::new("A:/Project KIRA/Kira Attachments").is_dir();

    for candidate in candidate_data_dirs(
        explicit,
        installer_path,
        a_drive_available,
        local_app_data,
        app_data_fallback,
    ) {
        if writable_directory(&candidate) {
            configure_cache_environment(&candidate);
            return Ok(candidate);
        }
    }

    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "No writable Kira data directory is available",
    ))
}

#[cfg(test)]
mod tests {
    use super::candidate_data_dirs;
    use std::path::PathBuf;

    #[test]
    fn explicit_environment_path_has_priority_over_installer_and_fallbacks() {
        let paths = candidate_data_dirs(
            Some(PathBuf::from("E:/KiraData")),
            Some(PathBuf::from("D:/InstalledData")),
            true,
            Some(PathBuf::from("C:/Users/Test/AppData/Local")),
            PathBuf::from("C:/Users/Test/AppData/Roaming/Kira"),
        );
        assert_eq!(paths[0], PathBuf::from("E:/KiraData"));
        assert_eq!(paths[1], PathBuf::from("C:/Users/Test/AppData/Local/Kira"));
    }

    #[test]
    fn installer_selected_path_precedes_drive_default() {
        let paths = candidate_data_dirs(
            None,
            Some(PathBuf::from("E:/ChosenData")),
            true,
            Some(PathBuf::from("C:/Users/Test/AppData/Local")),
            PathBuf::from("C:/Users/Test/AppData/Roaming/Kira"),
        );
        assert_eq!(paths[0], PathBuf::from("E:/ChosenData"));
    }

    #[test]
    fn missing_preferred_drive_folder_falls_back_to_local_app_data() {
        let paths = candidate_data_dirs(
            None,
            None,
            false,
            Some(PathBuf::from("C:/Users/Test/AppData/Local")),
            PathBuf::from("C:/Users/Test/AppData/Roaming/Kira"),
        );
        assert_eq!(paths[0], PathBuf::from("C:/Users/Test/AppData/Local/Kira"));
    }

    #[test]
    fn default_data_path_prefers_existing_windows_drive_before_local_app_data() {
        let paths = candidate_data_dirs(
            None,
            None,
            true,
            Some(PathBuf::from("C:/Users/Test/AppData/Local")),
            PathBuf::from("C:/Users/Test/AppData/Roaming/Kira"),
        );
        if cfg!(windows) {
            assert_eq!(paths[0], PathBuf::from("A:/Project KIRA/Kira Attachments"));
        } else {
            assert_eq!(paths[0], PathBuf::from("C:/Users/Test/AppData/Local/Kira"));
        }
    }
}
