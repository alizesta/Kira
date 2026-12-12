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


/// Open a bounded-diagnostics JSONL file for append without following links.
/// Windows applies a protected owner-only DACL at creation and re-locks existing
/// files through the opened handle. Unix uses O_NOFOLLOW and mode 0600.
pub fn open_diagnostics_file(path: &Path) -> io::Result<std::fs::File> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "diagnostics file has no parent")
    })?;
    reject_linked_parent_components(parent)?;
    fs::create_dir_all(parent)?;
    reject_linked_parent_components(parent)?;
    #[cfg(windows)]
    reject_windows_reparse_parent_components(parent)?;
    open_diagnostics_file_impl(path)
}

fn reject_linked_parent_components(parent: &Path) -> io::Result<()> {
    let absolute = if parent.is_absolute() {
        parent.to_path_buf()
    } else {
        std::env::current_dir()?.join(parent)
    };
    let mut current = PathBuf::new();
    for component in absolute.components() {
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "diagnostics directory contains a symbolic-link component",
                ));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    "diagnostics parent component is not a directory",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn reject_windows_reparse_parent_components(parent: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let absolute = if parent.is_absolute() {
        parent.to_path_buf()
    } else {
        std::env::current_dir()?.join(parent)
    };
    let mut current = PathBuf::new();
    for component in absolute.components() {
        current.push(component.as_os_str());
        if matches!(component, std::path::Component::Prefix(_)) {
            continue;
        }
        let wide: Vec<u16> = current.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        let queried = unsafe { GetFileInformationByHandle(handle, &mut info) };
        let query_error = if queried == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        unsafe { CloseHandle(handle) };
        if let Some(error) = query_error {
            return Err(error);
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "diagnostics path contains a reparse point or non-directory component",
            ));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn open_diagnostics_file_impl(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    let mut options = OpenOptions::new();
    options.append(true).create(true).mode(0o600).custom_flags(libc::O_NOFOLLOW);
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "diagnostics target must be a single-link regular file",
        ));
    }
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(windows)]
fn open_diagnostics_file_impl(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, LocalFree, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SetSecurityInfo,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        EqualSid, GetSecurityDescriptorDacl, GetTokenInformation, ACL, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        PSID, SECURITY_ATTRIBUTES, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, GetFileType, BY_HANDLE_FILE_INFORMATION,
        FILE_APPEND_DATA, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_TYPE_DISK, OPEN_ALWAYS, READ_CONTROL, WRITE_DAC,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const OWNER_ONLY_SDDL: &str = "D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FA;;;BA)";

    struct LocalSecurityDescriptor(PSECURITY_DESCRIPTOR);
    impl Drop for LocalSecurityDescriptor {
        fn drop(&mut self) {
            unsafe { LocalFree(self.0 as _) };
        }
    }

    fn owner_only_descriptor() -> io::Result<LocalSecurityDescriptor> {
        let wide: Vec<u16> = OWNER_ONLY_SDDL.encode_utf16().chain(Some(0)).collect();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let result = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(LocalSecurityDescriptor(descriptor))
    }

    fn token_info(class: i32) -> io::Result<Vec<u64>> {
        struct TokenHandle(windows_sys::Win32::Foundation::HANDLE);
        impl Drop for TokenHandle {
            fn drop(&mut self) {
                unsafe { CloseHandle(self.0) };
            }
        }

        let mut raw = std::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = TokenHandle(raw);
        let mut bytes = 0u32;
        unsafe {
            GetTokenInformation(token.0, class, std::ptr::null_mut(), 0, &mut bytes);
        }
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0u64; (bytes as usize).div_ceil(8)];
        if unsafe {
            GetTokenInformation(
                token.0,
                class,
                storage.as_mut_ptr() as *mut _,
                bytes,
                &mut bytes,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(storage)
    }

    fn ensure_current_user_owns(handle: windows_sys::Win32::Foundation::HANDLE) -> io::Result<()> {
        let user = token_info(TokenUser as i32)?;
        let default_owner = token_info(TokenOwner as i32)?;
        let user_sid = unsafe { (*(user.as_ptr() as *const windows_sys::Win32::Security::TOKEN_USER)).User.Sid };
        let default_owner_sid = unsafe {
            (*(default_owner.as_ptr() as *const windows_sys::Win32::Security::TOKEN_OWNER)).Owner
        };

        let mut owner: PSID = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let status = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let _descriptor = LocalSecurityDescriptor(descriptor);
        let matches = !owner.is_null()
            && (unsafe { EqualSid(owner, user_sid) } != 0
                || unsafe { EqualSid(owner, default_owner_sid) } != 0);
        if !matches {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "refusing to change diagnostics ACL on a file owned by another account",
            ));
        }
        Ok(())
    }

    fn harden_dacl(file: &std::fs::File) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        let handle = file.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        ensure_current_user_owns(handle)?;
        let descriptor = owner_only_descriptor()?;
        let mut present = 0i32;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut defaulted = 0i32;
        if unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) } == 0
            || present == 0
            || dacl.is_null()
        {
            return Err(io::Error::other("owner-only diagnostics DACL could not be created"));
        }
        let status = unsafe {
            SetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }

    let descriptor = owner_only_descriptor()?;
    let security = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE | FILE_APPEND_DATA | FILE_READ_ATTRIBUTES | WRITE_DAC | READ_CONTROL,
            0,
            &security,
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { std::fs::File::from_raw_handle(handle as _) };

    if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "diagnostics target is not a disk-backed regular file",
        ));
    }
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_DEVICE != 0
        || info.nNumberOfLinks != 1
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "diagnostics target must be a single-link regular file, not a reparse point",
        ));
    }

    // SECURITY_ATTRIBUTES protects newly created files atomically. Existing files
    // retain their old ACL until this handle-based owner check and DACL replacement.
    harden_dacl(&file)?;
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_diagnostics_file_impl(_path: &Path) -> io::Result<std::fs::File> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "secure diagnostics files are unsupported on this platform",
    ))
}

#[cfg(test)]
mod diagnostics_file_tests {
    use super::open_diagnostics_file;
    use std::io::Write;

    #[test]
    fn diagnostics_file_reopens_and_appends_without_truncating_history() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("diagnostics").join("events.jsonl");
        let mut first = open_diagnostics_file(&path).unwrap();
        first.write_all(br#"{"event":1}"#).unwrap();
        first.write_all(b"\n").unwrap();
        drop(first);

        let mut second = open_diagnostics_file(&path).unwrap();
        second.write_all(br#"{"event":2}"#).unwrap();
        second.write_all(b"\n").unwrap();
        drop(second);

        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            concat!(r#"{"event":1}"#, "\n", r#"{"event":2}"#, "\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn diagnostics_file_refuses_symlinks_and_hard_links() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("target.jsonl");
        std::fs::write(&target, b"keep").unwrap();

        let symlink = directory.path().join("symlink.jsonl");
        std::os::unix::fs::symlink(&target, &symlink).unwrap();
        assert!(open_diagnostics_file(&symlink).is_err());

        let hardlink = directory.path().join("hardlink.jsonl");
        std::fs::hard_link(&target, &hardlink).unwrap();
        assert!(open_diagnostics_file(&hardlink).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn windows_diagnostics_file_refuses_reparse_points_and_hard_links() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("target.jsonl");
        std::fs::write(&target, b"keep").unwrap();

        let hardlink = directory.path().join("hardlink.jsonl");
        std::fs::hard_link(&target, &hardlink).unwrap();
        assert!(open_diagnostics_file(&hardlink).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");

        let symlink = directory.path().join("symlink.jsonl");
        if std::os::windows::fs::symlink_file(&target, &symlink).is_ok() {
            assert!(open_diagnostics_file(&symlink).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_diagnostics_file_dacl_excludes_other_local_users() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("events.jsonl");
        drop(open_diagnostics_file(&path).unwrap());

        let output = std::process::Command::new("icacls")
            .arg(&path)
            .output()
            .expect("icacls is available on Windows");
        assert!(output.status.success());
        let acl = String::from_utf8_lossy(&output.stdout);
        assert!(acl.contains("OWNER RIGHTS:(F)"), "{acl}");
        assert!(acl.contains("NT AUTHORITY\\SYSTEM:(F)"), "{acl}");
        assert!(acl.contains("BUILTIN\\Administrators:(F)"), "{acl}");
        assert!(!acl.contains("Users:"), "{acl}");
        assert!(!acl.contains("Everyone:"), "{acl}");
        assert!(!acl.contains("(I)"), "{acl}");

        let existing = directory.path().join("existing.jsonl");
        std::fs::write(&existing, b"previous\\n").unwrap();
        drop(open_diagnostics_file(&existing).unwrap());
        let existing_acl = std::process::Command::new("icacls")
            .arg(&existing)
            .output()
            .expect("icacls is available on Windows");
        assert!(existing_acl.status.success());
        let existing_acl = String::from_utf8_lossy(&existing_acl.stdout);
        assert!(!existing_acl.contains("Users:"), "{existing_acl}");
        assert!(!existing_acl.contains("Everyone:"), "{existing_acl}");
    }
}
