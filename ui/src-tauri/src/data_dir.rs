use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const INSTALL_PATH_RELATIVE: &str = "ProjectKira/install_path.txt";
const DRIVE_A_DATA_DIR: &str = "A:/Project KIRA/Kira Attachments";

/// Where the chosen data root came from. Shown to the user so a silent change is never possible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataRootSource {
    Explicit,
    Installer,
    DriveA,
    LocalAppData,
    AppDataFallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRoot {
    pub path: PathBuf,
    pub source: DataRootSource,
}

/// Chooses the data root in priority order. A root the user selected explicitly (environment
/// variable, installer file, or the default drive folder) is never replaced by another root:
/// if it is missing or unwritable, this returns an error that names the path.
/// Only when no choice was made does it use LocalAppData, then the app-data fallback.
pub fn choose_data_root(
    explicit: Option<PathBuf>,
    installer: Option<PathBuf>,
    drive_a: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
    app_data_fallback: PathBuf,
    is_writable: &dyn Fn(&Path) -> bool,
) -> io::Result<DataRoot> {
    if let Some(path) = explicit {
        return require_writable(DataRootSource::Explicit, path, is_writable);
    }
    if let Some(path) = installer {
        return require_writable(DataRootSource::Installer, path, is_writable);
    }
    if let Some(path) = drive_a {
        return require_writable(DataRootSource::DriveA, path, is_writable);
    }
    let defaults = local_app_data
        .map(|local| (DataRootSource::LocalAppData, local.join("Kira")))
        .into_iter()
        .chain(std::iter::once((
            DataRootSource::AppDataFallback,
            app_data_fallback,
        )));
    for (source, path) in defaults {
        if is_writable(&path) {
            return Ok(DataRoot { path, source });
        }
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "No writable AOne data directory is available",
    ))
}

fn require_writable(
    source: DataRootSource,
    path: PathBuf,
    is_writable: &dyn Fn(&Path) -> bool,
) -> io::Result<DataRoot> {
    if is_writable(&path) {
        Ok(DataRoot { path, source })
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "AOne data folder is unavailable or not writable: {}. AOne did not switch to another folder.",
                path.display()
            ),
        ))
    }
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
    let installer = installer_data_dir(local_app_data.as_deref());
    let drive_a = (cfg!(windows) && Path::new(DRIVE_A_DATA_DIR).is_dir())
        .then(|| PathBuf::from(DRIVE_A_DATA_DIR));

    let root = choose_data_root(
        explicit,
        installer,
        drive_a,
        local_app_data,
        app_data_fallback,
        &writable_directory,
    )?;
    configure_cache_environment(&root.path);
    Ok(root.path)
}

#[cfg(test)]
mod tests {
    use super::{choose_data_root, DataRootSource};
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    fn writable(paths: &[&str]) -> impl Fn(&Path) -> bool {
        let set: HashSet<PathBuf> = paths.iter().map(PathBuf::from).collect();
        move |path: &Path| set.contains(path)
    }

    const LOCAL: &str = "C:/Users/Test/AppData/Local";
    const ROAMING: &str = "C:/Users/Test/AppData/Roaming/Kira";
    const DRIVE_A: &str = "A:/Project KIRA/Kira Attachments";

    #[test]
    fn explicit_choice_wins_over_everything() {
        let is_writable = writable(&["E:/KiraData", DRIVE_A, "C:/Users/Test/AppData/Local/Kira"]);
        let root = choose_data_root(
            Some(PathBuf::from("E:/KiraData")),
            Some(PathBuf::from("D:/Installed")),
            Some(PathBuf::from(DRIVE_A)),
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap();
        assert_eq!(root.path, PathBuf::from("E:/KiraData"));
        assert_eq!(root.source, DataRootSource::Explicit);
    }

    #[test]
    fn unavailable_explicit_choice_is_an_error_not_a_fallback() {
        let is_writable = writable(&["C:/Users/Test/AppData/Local/Kira", ROAMING]);
        let error = choose_data_root(
            Some(PathBuf::from("E:/KiraData")),
            None,
            None,
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(error.to_string().contains("E:/KiraData"));
        assert!(error.to_string().contains("did not switch"));
    }

    #[test]
    fn installer_choice_wins_over_drive_a_and_fails_closed() {
        let is_writable = writable(&[DRIVE_A]);
        let error = choose_data_root(
            None,
            Some(PathBuf::from("D:/Installed")),
            Some(PathBuf::from(DRIVE_A)),
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap_err();
        assert!(error.to_string().contains("D:/Installed"));
    }

    #[test]
    fn writable_drive_a_is_used_without_any_explicit_choice() {
        let is_writable = writable(&[DRIVE_A, "C:/Users/Test/AppData/Local/Kira"]);
        let root = choose_data_root(
            None,
            None,
            Some(PathBuf::from(DRIVE_A)),
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap();
        assert_eq!(root.path, PathBuf::from(DRIVE_A));
        assert_eq!(root.source, DataRootSource::DriveA);
    }

    #[test]
    fn unwritable_drive_a_does_not_silently_switch_to_local_app_data() {
        let is_writable = writable(&["C:/Users/Test/AppData/Local/Kira"]);
        let error = choose_data_root(
            None,
            None,
            Some(PathBuf::from(DRIVE_A)),
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap_err();
        assert!(error.to_string().contains(DRIVE_A));
    }

    #[test]
    fn with_no_choice_and_no_drive_the_local_default_is_used_and_reported() {
        let is_writable = writable(&["C:/Users/Test/AppData/Local/Kira"]);
        let root = choose_data_root(
            None,
            None,
            None,
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .unwrap();
        assert_eq!(root.path, PathBuf::from("C:/Users/Test/AppData/Local/Kira"));
        assert_eq!(root.source, DataRootSource::LocalAppData);
    }

    #[test]
    fn nothing_writable_is_an_error() {
        let is_writable = writable(&[]);
        assert!(choose_data_root(
            None,
            None,
            None,
            Some(PathBuf::from(LOCAL)),
            PathBuf::from(ROAMING),
            &is_writable,
        )
        .is_err());
    }
}

/// Open a bounded-diagnostics file for secure read/append without following links.
/// Windows applies a protected owner-only DACL at creation and re-locks existing
/// files through the opened handle. Unix uses O_NOFOLLOW and mode 0600.
pub fn open_diagnostics_file(path: &Path) -> io::Result<std::fs::File> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "diagnostics file has no parent",
        )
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
    options
        .read(true)
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW);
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
        EqualSid, GetSecurityDescriptorDacl, GetTokenInformation, TokenOwner, TokenUser, ACL,
        DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, GetFileType, BY_HANDLE_FILE_INFORMATION,
        FILE_APPEND_DATA, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, FILE_TYPE_DISK, OPEN_ALWAYS, READ_CONTROL, WRITE_DAC,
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
        let user_sid = unsafe {
            (*(user.as_ptr() as *const windows_sys::Win32::Security::TOKEN_USER))
                .User
                .Sid
        };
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
        if unsafe {
            GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted)
        } == 0
            || present == 0
            || dacl.is_null()
        {
            return Err(io::Error::other(
                "owner-only diagnostics DACL could not be created",
            ));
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
            GENERIC_READ
                | GENERIC_WRITE
                | FILE_APPEND_DATA
                | FILE_READ_ATTRIBUTES
                | WRITE_DAC
                | READ_CONTROL,
            // Other processes (Notepad, PowerShell, AOne's own tools) may read the file while
            // the app runs. Write and delete stay exclusive so nobody can alter or swap it.
            FILE_SHARE_READ,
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
    // CreateFileW does not move the file pointer for FILE_APPEND_DATA; std::fs::File
    // writes through the handle position, so seek to EOF to append instead of overwriting.
    use std::io::{Seek, SeekFrom};
    let mut file = file;
    file.seek(SeekFrom::End(0))?;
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

        use std::io::{Read, Seek, SeekFrom};
        second.seek(SeekFrom::Start(0)).unwrap();
        let mut from_handle = String::new();
        second.read_to_string(&mut from_handle).unwrap();
        assert_eq!(
            from_handle,
            concat!(r#"{"event":1}"#, "\n", r#"{"event":2}"#, "\n")
        );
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
}

#[cfg(all(test, windows))]
mod windows_diagnostics_tests {
    use super::open_diagnostics_file;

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
}

#[cfg(all(test, windows))]
mod windows_acl_tests {
    use super::open_diagnostics_file;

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
    }
}
