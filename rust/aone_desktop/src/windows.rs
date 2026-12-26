//! Windows backend: foreground identity, bounded UIA snapshot, SendInput. UNVERIFIED on Windows.
//! Element ids are opaque snapshot-generation tokens backed by exact UIA runtime identities;
//! revalidation is point- and HWND-bound, without retaining COM pointers across threads. Text is never logged.
use crate::backend::*;
use crate::controller::KillSwitch;
use crate::raw::{
    trajectory_point, trajectory_steps, DEFAULT_DRAG_DURATION_MS, DEFAULT_MOVE_DURATION_MS,
};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::HSTRING;
use windows::ApplicationModel::Core::AppListEntry;
use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::{
    CloseHandle, BOOL, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, SAFEARRAY,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SAM_FLAGS, REG_SZ,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetProcessTimes, OpenProcess, WaitForSingleObject,
    PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement,
    IUIAutomationInvokePattern, IUIAutomationTogglePattern, IUIAutomationTreeWalker,
    TreeScope_Element, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId,
    UIA_InvokePatternId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_ProcessIdPropertyId, UIA_TogglePatternId,
    UIA_E_NOTSUPPORTED,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW, SetCursorPos,
    SetForegroundWindow, ShowWindow, WindowFromPoint, GA_ROOT, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE,
};

static APPX_OPERATION_ACTIVE: AtomicBool = AtomicBool::new(false);

struct AppxBusyGuard;

impl Drop for AppxBusyGuard {
    fn drop(&mut self) {
        APPX_OPERATION_ACTIVE.store(false, Ordering::SeqCst);
    }
}

fn run_appx_worker<T, F>(timeout: Duration, work: F) -> Result<T, BackendError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BackendError> + Send + 'static,
{
    if APPX_OPERATION_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(BackendError::Failed(
            "Windows package catalog is already busy".into(),
        ));
    }
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("aone-appx-worker".into())
        .spawn(move || {
            let guard = AppxBusyGuard;
            let result = work();
            drop(guard);
            let _ = sender.send(result);
        });
    if spawned.is_err() {
        APPX_OPERATION_ACTIVE.store(false, Ordering::SeqCst);
        return Err(BackendError::Failed(
            "Windows package worker could not start".into(),
        ));
    }
    match receiver.recv_timeout(timeout) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(BackendError::Failed(
            "Windows package operation timed out".into(),
        )),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(BackendError::Failed(
            "Windows package worker stopped unexpectedly".into(),
        )),
    }
}

struct WinRtMta;

impl Drop for WinRtMta {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

thread_local! {
    static WINRT_MTA: OnceCell<Option<WinRtMta>> = const { OnceCell::new() };
}

fn ensure_winrt_mta() -> bool {
    WINRT_MTA.with(|state| {
        state
            .get_or_init(|| unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok().map(|_| WinRtMta) })
            .is_some()
    })
}

const MAX_APP_SCAN_VISITED: usize = 4096;
const MAX_APP_SCAN_DEPTH: usize = 6;
const MAX_PORTABLE_SCAN_VISITED: usize = 8_192;
const MAX_PORTABLE_DIRECTORY_ENTRIES: usize = 2_048;
const MAX_PORTABLE_SCAN_DEPTH: usize = 4;
const MAX_PACKAGED_APP_RECORDS: usize = 1_024;
const PORTABLE_SCAN_BUDGET: Duration = Duration::from_millis(650);
const MAX_PORTABLE_APPS: usize = 512;
const EXCLUDED_PORTABLE_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "windowsapps",
    "programdata",
    "users",
    "appdata",
    "node_modules",
    ".git",
    "temp",
    "cache",
    "recovery",
    "common files",
    "drivers",
    "winsxs",
    "installer",
];
const GENERIC_PORTABLE_EXE_NAMES: &[&str] = &[
    "app",
    "launcher",
    "start",
    "setup",
    "install",
    "uninstall",
    "update",
    "unins000",
    "crashpad_handler",
];

fn start_menu_roots() -> Vec<PathBuf> {
    ["APPDATA", "PROGRAMDATA"]
        .into_iter()
        .filter_map(|key| std::env::var_os(key))
        .map(PathBuf::from)
        .map(|base| {
            base.join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
        })
        .collect()
}

fn collect_shortcuts(
    directory: &Path,
    root: &Path,
    depth: usize,
    visited: &mut usize,
    output: &mut Vec<AppLaunchTarget>,
    max: usize,
    query: Option<&str>,
) {
    if depth > MAX_APP_SCAN_DEPTH || *visited >= MAX_APP_SCAN_VISITED || output.len() >= max {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries {
        if *visited >= MAX_APP_SCAN_VISITED || output.len() >= max {
            break;
        }
        *visited += 1;
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_shortcuts(&path, root, depth + 1, visited, output, max, query);
            continue;
        }
        if !kind.is_file()
            || !path
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(root) {
            continue;
        }
        let Some(stem) = canonical.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let display_name: String = stem
            .chars()
            .filter(|ch| !ch.is_control() && *ch != '|' && *ch != '\n')
            .take(100)
            .collect();
        if display_name.is_empty() || !app_name_matches(&display_name, query) {
            continue;
        }
        output.push(AppLaunchTarget {
            display_name,
            locator: canonical.to_string_lossy().into_owned(),
        });
    }
}

const MAX_START_MENU_APPS: usize = 2_048;
const MAX_REGISTERED_APP_PATH_KEYS: u32 = 512;
const MAX_REGISTRY_VALUE_BYTES: u32 = 32 * 1024;

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the key returned by RegOpenKeyExW.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_registry_key(hive: HKEY, path: &str, view: REG_SAM_FLAGS) -> Option<RegistryKey> {
    let wide = wide_null(path);
    let mut key = HKEY::default();
    let access = REG_SAM_FLAGS(KEY_READ.0 | view.0);
    // SAFETY: the path is NUL-terminated and the output handle is writable.
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            windows::core::PCWSTR::from_raw(wide.as_ptr()),
            0,
            access,
            &mut key,
        )
    };
    if status.0 == 0 {
        Some(RegistryKey(key))
    } else {
        None
    }
}

fn registry_default_string(hive: HKEY, path: &str, view: REG_SAM_FLAGS) -> Option<String> {
    let key = open_registry_key(hive, path, view)?;
    let mut kind = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    // SAFETY: null data asks Windows for the bounded byte count only.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            windows::core::PCWSTR::null(),
            None,
            Some(&mut kind),
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 != 0
        || kind != REG_SZ
        || byte_count < 2
        || byte_count > MAX_REGISTRY_VALUE_BYTES
        || byte_count % 2 != 0
    {
        return None;
    }
    let mut words = vec![0u16; byte_count as usize / 2];
    let mut actual = byte_count;
    // SAFETY: words is u16-aligned and writable for byte_count bytes.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            windows::core::PCWSTR::null(),
            None,
            Some(&mut kind),
            Some(words.as_mut_ptr().cast::<u8>()),
            Some(&mut actual),
        )
    };
    if status.0 != 0 || actual > byte_count || actual < 2 || actual % 2 != 0 {
        return None;
    }
    words.truncate(actual as usize / 2);
    let value = String::from_utf16_lossy(&words);
    let value = value.trim_end_matches('\0').trim().to_owned();
    (!value.is_empty() && !value.chars().any(char::is_control)).then_some(value)
}

fn registered_executable_candidates(value: &str) -> Vec<&str> {
    let value = value.trim();
    if let Some(quoted) = value.strip_prefix('"') {
        return quoted
            .split_once('"')
            .map(|(path, _)| vec![path])
            .filter(|paths| !paths[0].is_empty() && !paths[0].contains('%'))
            .unwrap_or_default();
    }
    if value.contains('%') {
        return Vec::new();
    }
    let mut candidates = vec![value];
    for (index, _) in value.match_indices(char::is_whitespace).rev() {
        let candidate = value[..index].trim_end();
        if !candidate.is_empty() && !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn canonical_registered_executable(value: &str) -> Option<PathBuf> {
    for candidate in registered_executable_candidates(value) {
        let path = PathBuf::from(candidate);
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if canonical.is_file() {
            return Some(canonical);
        }
    }
    None
}

fn registered_locator(
    hive_name: &str,
    view_name: &str,
    key_name: &str,
    executable: &Path,
) -> Option<String> {
    if key_name.is_empty() || key_name.contains('|') || key_name.chars().any(char::is_control) {
        return None;
    }
    let path = executable.to_str()?;
    (!path.contains('|')).then(|| format!("app-paths|{hive_name}|{view_name}|{key_name}|{path}"))
}

fn registered_locator_parts(locator: &str) -> Option<(&str, &str, &str, &str)> {
    let mut parts = locator.splitn(5, '|');
    if parts.next()? != "app-paths" {
        return None;
    }
    let hive = parts.next()?;
    let view = parts.next()?;
    let key = parts.next()?;
    let path = parts.next()?;
    if !matches!(hive, "HKCU" | "HKLM")
        || !matches!(view, "32" | "64")
        || key.is_empty()
        || path.is_empty()
    {
        return None;
    }
    Some((hive, view, key, path))
}

fn validate_registered_app_locator(locator: &str) -> Result<PathBuf, BackendError> {
    let (hive_name, view_name, key_name, expected_path) = registered_locator_parts(locator)
        .ok_or_else(|| BackendError::Failed("registered application target is invalid".into()))?;
    let hive = if hive_name == "HKCU" {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    };
    let view = if view_name == "32" {
        KEY_WOW64_32KEY
    } else {
        KEY_WOW64_64KEY
    };
    let key_path = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{key_name}");
    let raw = registry_default_string(hive, &key_path, view).ok_or_else(|| {
        BackendError::Failed("registered application is no longer available".into())
    })?;
    let executable = canonical_registered_executable(&raw).ok_or_else(|| {
        BackendError::Failed("registered application executable is invalid".into())
    })?;
    if !executable
        .to_string_lossy()
        .eq_ignore_ascii_case(expected_path)
    {
        return Err(BackendError::Failed(
            "registered application target changed after discovery".into(),
        ));
    }
    Ok(executable)
}

fn has_start_menu_entry(output: &[AppLaunchTarget], display_name: &str) -> bool {
    output.iter().any(|target| {
        !target.locator.starts_with("app-paths|")
            && !target.locator.starts_with("appx|")
            && !target.locator.starts_with("portable|")
            && target.display_name.eq_ignore_ascii_case(display_name)
    })
}

fn collect_registered_app_paths(
    hive: HKEY,
    hive_name: &str,
    view: REG_SAM_FLAGS,
    view_name: &str,
    output: &mut Vec<AppLaunchTarget>,
    query: Option<&str>,
) {
    let root = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
    let Some(key) = open_registry_key(hive, root, view) else {
        return;
    };
    for index in 0..MAX_REGISTERED_APP_PATH_KEYS {
        let mut name = [0u16; 260];
        let mut length = name.len() as u32;
        // SAFETY: name is a writable UTF-16 buffer and length describes its capacity.
        let status = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                windows::core::PWSTR::from_raw(name.as_mut_ptr()),
                &mut length,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 != 0 {
            break;
        }
        let key_name = String::from_utf16_lossy(&name[..(length as usize).min(name.len())]);
        if key_name.is_empty() || key_name.contains('|') || key_name.chars().any(char::is_control) {
            continue;
        }
        let key_path = format!("{root}\\{key_name}");
        let Some(raw) = registry_default_string(hive, &key_path, view) else {
            continue;
        };
        let Some(executable) = canonical_registered_executable(&raw) else {
            continue;
        };
        let Some(locator) = registered_locator(hive_name, view_name, &key_name, &executable) else {
            continue;
        };
        let display_name = key_name
            .strip_suffix(".exe")
            .or_else(|| key_name.strip_suffix(".EXE"))
            .unwrap_or(&key_name)
            .trim()
            .to_owned();
        if display_name.is_empty()
            || !app_name_matches(&display_name, query)
            || has_start_menu_entry(output, &display_name)
        {
            continue;
        }
        output.push(AppLaunchTarget {
            display_name,
            locator,
        });
    }
}

fn launch_registered_app(path: &Path) -> Result<(), BackendError> {
    use windows::core::PCWSTR;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the absolute executable path is NUL-terminated and lives through ShellExecuteW.
    let result = unsafe {
        ShellExecuteW(
            HWND(0),
            PCWSTR::null(),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(BackendError::Failed(
            "Windows could not launch the registered application".into(),
        ));
    }
    Ok(())
}

fn same_discovered_app(a: &AppLaunchTarget, b: &AppLaunchTarget) -> bool {
    if a.locator.eq_ignore_ascii_case(&b.locator) {
        return true;
    }
    if !a.display_name.eq_ignore_ascii_case(&b.display_name) {
        return false;
    }
    match (
        registered_locator_parts(&a.locator),
        registered_locator_parts(&b.locator),
    ) {
        (Some((_, _, _, left)), Some((_, _, _, right))) => left.eq_ignore_ascii_case(right),
        _ if a.locator.starts_with("appx|") && b.locator.starts_with("appx|") => {
            a.locator.eq_ignore_ascii_case(&b.locator)
        }
        _ if a.locator.starts_with("portable|") && b.locator.starts_with("portable|") => {
            a.locator.eq_ignore_ascii_case(&b.locator)
        }
        _ => false,
    }
}

fn app_name_matches(name: &str, query: Option<&str>) -> bool {
    query.map_or(true, |needle| {
        name.to_lowercase().contains(&needle.trim().to_lowercase())
    })
}

fn valid_aumid(value: &str) -> bool {
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return false;
    }
    let Some((family, app)) = value.split_once('!') else {
        return false;
    };
    !family.is_empty()
        && !app.is_empty()
        && !app.contains('!')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '!'))
}

fn discover_packaged_apps(query: Option<&str>) -> Vec<AppLaunchTarget> {
    let query = query.map(str::to_owned);
    run_appx_worker(Duration::from_secs(3), move || {
        discover_packaged_apps_inner(query.as_deref())
    })
    .unwrap_or_default()
}

fn discover_packaged_apps_inner(query: Option<&str>) -> Result<Vec<AppLaunchTarget>, BackendError> {
    if !ensure_winrt_mta() {
        return Err(BackendError::Failed(
            "Windows Runtime initialization is unavailable".into(),
        ));
    }
    let manager = PackageManager::new().map_err(fail)?;
    let packages = manager
        .FindPackagesByUserSecurityId(&HSTRING::new())
        .map_err(fail)?;
    let mut output = Vec::new();
    let mut visited_packages = 0usize;
    for package in packages {
        if visited_packages >= MAX_PACKAGED_APP_RECORDS {
            break;
        }
        visited_packages += 1;
        if package.IsFramework().unwrap_or(true) || package.IsResourcePackage().unwrap_or(true) {
            continue;
        }
        let Ok(entries) = package
            .GetAppListEntriesAsync()
            .and_then(|operation| operation.get())
        else {
            continue;
        };
        for entry in entries {
            let Ok(display_name) = entry.DisplayInfo().and_then(|info| info.DisplayName()) else {
                continue;
            };
            let display_name = display_name.to_string();
            let Ok(aumid) = entry.AppUserModelId() else {
                continue;
            };
            let aumid = aumid.to_string();
            if display_name.trim().is_empty()
                || !app_name_matches(&display_name, query)
                || !valid_aumid(&aumid)
            {
                continue;
            }
            output.push(AppLaunchTarget {
                display_name: display_name
                    .trim()
                    .chars()
                    .filter(|ch| !ch.is_control() && *ch != '|')
                    .take(100)
                    .collect(),
                locator: format!("appx|{aumid}"),
            });
            if output.len() >= MAX_PORTABLE_APPS {
                return Ok(output);
            }
        }
    }
    Ok(output)
}

fn find_packaged_entry(aumid: &str) -> Result<AppListEntry, BackendError> {
    if !valid_aumid(aumid) {
        return Err(BackendError::Failed(
            "packaged application identity is invalid".into(),
        ));
    }
    if !ensure_winrt_mta() {
        return Err(BackendError::Failed(
            "Windows Runtime initialization is unavailable".into(),
        ));
    }
    let manager = PackageManager::new().map_err(fail)?;
    let packages = manager
        .FindPackagesByUserSecurityId(&HSTRING::new())
        .map_err(fail)?;
    let mut visited_packages = 0usize;
    for package in packages {
        if visited_packages >= MAX_PACKAGED_APP_RECORDS {
            break;
        }
        visited_packages += 1;
        if package.IsFramework().unwrap_or(true) || package.IsResourcePackage().unwrap_or(true) {
            continue;
        }
        let Ok(entries) = package
            .GetAppListEntriesAsync()
            .and_then(|operation| operation.get())
        else {
            continue;
        };
        for entry in entries {
            if entry
                .AppUserModelId()
                .is_ok_and(|candidate| candidate.to_string() == aumid)
            {
                return Ok(entry);
            }
        }
    }
    Err(BackendError::Failed(
        "packaged application is no longer installed for this user".into(),
    ))
}

fn launch_packaged_app(aumid: &str) -> Result<(), BackendError> {
    let aumid = aumid.to_owned();
    run_appx_worker(Duration::from_secs(5), move || {
        let entry = find_packaged_entry(&aumid)?;
        let launched = entry
            .LaunchAsync()
            .and_then(|operation| operation.get())
            .map_err(fail)?;
        if !launched {
            return Err(BackendError::Failed(
                "Windows declined to activate the packaged application".into(),
            ));
        }
        Ok(())
    })
}

fn portable_file_stamp(path: &Path) -> Option<(u64, u128)> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((metadata.len(), modified))
}

fn portable_locator(path: &Path) -> Option<String> {
    let canonical = path.canonicalize().ok()?;
    let value = canonical.to_str()?;
    if !canonical.is_file() || value.contains('|') || value.chars().any(char::is_control) {
        return None;
    }
    let (length, modified) = portable_file_stamp(&canonical)?;
    Some(format!("portable|{length}|{modified}|{value}"))
}

fn portable_locator_parts(locator: &str) -> Option<(u64, u128, &str)> {
    let mut parts = locator.splitn(4, '|');
    if parts.next()? != "portable" {
        return None;
    }
    let length = parts.next()?.parse().ok()?;
    let modified = parts.next()?.parse().ok()?;
    let path = parts.next()?;
    (!path.is_empty()).then_some((length, modified, path))
}

fn portable_display_name(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?.trim();
    let selected = if GENERIC_PORTABLE_EXE_NAMES
        .iter()
        .any(|name| stem.eq_ignore_ascii_case(name))
    {
        path.parent()?.file_name()?.to_str()?.trim()
    } else {
        stem
    };
    let name: String = selected
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '|')
        .take(100)
        .collect();
    (!name.is_empty()).then_some(name)
}

fn portable_display_name_for_query(path: &Path, query: Option<&str>) -> Option<String> {
    let name = portable_display_name(path)?;
    let Some(needle) = query.map(str::trim).filter(|value| !value.is_empty()) else {
        return Some(name);
    };
    if name.to_lowercase().contains(&needle.to_lowercase()) {
        return Some(name);
    }
    let parent = path.parent()?.file_name()?.to_str()?.trim();
    if parent.to_lowercase().contains(&needle.to_lowercase()) {
        let display: String = parent
            .chars()
            .filter(|ch| !ch.is_control() && *ch != '|')
            .take(100)
            .collect();
        return (!display.is_empty()).then_some(display);
    }
    Some(name)
}

fn excluded_portable_directory(name: &str) -> bool {
    EXCLUDED_PORTABLE_DIRS
        .iter()
        .any(|excluded| name.eq_ignore_ascii_case(excluded))
}

fn push_portable_root(roots: &mut Vec<(PathBuf, usize)>, path: PathBuf, depth: usize) {
    let Ok(canonical) = path.canonicalize() else {
        return;
    };
    if !canonical.is_dir() {
        return;
    }
    if let Some(windows_dir) =
        std::env::var_os("WINDIR").and_then(|value| PathBuf::from(value).canonicalize().ok())
    {
        if canonical.starts_with(windows_dir) {
            return;
        }
    }
    if roots.iter().any(|(existing, _)| existing == &canonical) {
        return;
    }
    roots.push((canonical, depth));
}

fn portable_scan_roots() -> Vec<(PathBuf, usize)> {
    let mut roots = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for folder in [
            "Desktop",
            "Downloads",
            "Documents",
            "PortableApps",
            "Portable Apps",
            "Apps",
            "Applications",
            "Programs",
            "Tools",
            "Games",
            "Software",
        ] {
            push_portable_root(&mut roots, profile.join(folder), MAX_PORTABLE_SCAN_DEPTH);
        }
        // Also cover user-created folders outside the conventional portable-app locations.
        // AppData is skipped during recursion; LocalAppData\Programs is scanned separately.
        push_portable_root(&mut roots, profile, MAX_PORTABLE_SCAN_DEPTH);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        push_portable_root(&mut roots, local.join("Programs"), MAX_PORTABLE_SCAN_DEPTH);
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(value) = std::env::var_os(key) {
            push_portable_root(&mut roots, PathBuf::from(value), 3);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            push_portable_root(&mut roots, directory, 0);
        }
    }
    // Query across local fixed volumes, not network shares or removable media. The
    // global 8,192-entry / depth-4 budget keeps arbitrary unregistered scans bounded.
    for letter in b'A'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let wide = wide_null(&root);
        if unsafe { GetDriveTypeW(windows::core::PCWSTR(wide.as_ptr())) } != 3 {
            continue;
        }
        push_portable_root(&mut roots, PathBuf::from(root), MAX_PORTABLE_SCAN_DEPTH);
    }
    roots
}

fn collect_portable_executables(
    directory: &Path,
    root: &Path,
    depth: usize,
    max_depth: usize,
    visited: &mut usize,
    seen_directories: &mut std::collections::HashSet<PathBuf>,
    output: &mut Vec<AppLaunchTarget>,
    query: Option<&str>,
    deadline: Instant,
) {
    if Instant::now() >= deadline
        || depth > max_depth
        || *visited >= MAX_PORTABLE_SCAN_VISITED
        || output.len() >= MAX_PORTABLE_APPS
    {
        return;
    }
    let Ok(canonical_directory) = directory.canonicalize() else {
        return;
    };
    if !canonical_directory.starts_with(root)
        || !seen_directories.insert(canonical_directory.clone())
    {
        return;
    }
    let Ok(directory_entries) = std::fs::read_dir(&canonical_directory) else {
        return;
    };
    let remaining = MAX_PORTABLE_SCAN_VISITED.saturating_sub(*visited);
    let per_directory_limit = remaining.min(MAX_PORTABLE_DIRECTORY_ENTRIES);
    let mut entries = Vec::new();
    for entry in directory_entries {
        if Instant::now() >= deadline || entries.len() >= per_directory_limit {
            break;
        }
        if let Ok(entry) = entry {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let query_match = query.map_or(false, |needle| name.contains(&needle.to_lowercase()));
        let preferred = [
            "portableapps",
            "apps",
            "applications",
            "programs",
            "tools",
            "games",
            "software",
        ]
        .iter()
        .any(|value| name == *value);
        (!query_match, !preferred, name)
    });
    for entry in entries {
        if Instant::now() >= deadline
            || *visited >= MAX_PORTABLE_SCAN_VISITED
            || output.len() >= MAX_PORTABLE_APPS
        {
            break;
        }
        *visited += 1;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if depth < max_depth && !excluded_portable_directory(&name) {
                collect_portable_executables(
                    &path,
                    root,
                    depth + 1,
                    max_depth,
                    visited,
                    seen_directories,
                    output,
                    query,
                    deadline,
                );
            }
            continue;
        }
        if !kind.is_file()
            || !path
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(root) {
            continue;
        }
        let Some(display_name) = portable_display_name_for_query(&canonical, query) else {
            continue;
        };
        if !app_name_matches(&display_name, query) {
            continue;
        }
        let Some(locator) = portable_locator(&canonical) else {
            continue;
        };
        output.push(AppLaunchTarget {
            display_name,
            locator,
        });
    }
}

fn discover_portable_apps(query: Option<&str>) -> Vec<AppLaunchTarget> {
    let mut output = Vec::new();
    let mut visited = 0usize;
    let mut seen_directories = std::collections::HashSet::new();
    let deadline = Instant::now() + PORTABLE_SCAN_BUDGET;
    for (root, depth) in portable_scan_roots() {
        if Instant::now() >= deadline
            || visited >= MAX_PORTABLE_SCAN_VISITED
            || output.len() >= MAX_PORTABLE_APPS
        {
            break;
        }
        collect_portable_executables(
            &root,
            &root,
            0,
            depth,
            &mut visited,
            &mut seen_directories,
            &mut output,
            query,
            deadline,
        );
    }
    output
}

fn validate_portable_locator(locator: &str) -> Result<PathBuf, BackendError> {
    let (expected_length, expected_modified, raw_path) = portable_locator_parts(locator)
        .ok_or_else(|| BackendError::Failed("portable application target is invalid".into()))?;
    let canonical = PathBuf::from(raw_path)
        .canonicalize()
        .map_err(|_| BackendError::Failed("portable application is no longer available".into()))?;
    let inside_discovery_root = portable_scan_roots()
        .iter()
        .any(|(root, _)| canonical.starts_with(root));
    let inside_windows_directory = std::env::var_os("WINDIR")
        .and_then(|value| PathBuf::from(value).canonicalize().ok())
        .is_some_and(|root| canonical.starts_with(root));
    if !canonical.is_file()
        || !canonical
            .extension()
            .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
        || !inside_discovery_root
        || inside_windows_directory
    {
        return Err(BackendError::Failed(
            "portable application is outside supported discovery roots".into(),
        ));
    }
    if portable_file_stamp(&canonical) != Some((expected_length, expected_modified)) {
        return Err(BackendError::Failed(
            "portable application changed after discovery".into(),
        ));
    }
    Ok(canonical)
}

fn launch_portable_app(path: &Path) -> Result<(), BackendError> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = unsafe {
        ShellExecuteW(
            HWND(0),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR(wide.as_ptr()),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(BackendError::Failed(
            "Windows could not launch the discovered portable application".into(),
        ));
    }
    Ok(())
}

fn discover_start_menu_apps(
    max: usize,
    query: Option<&str>,
) -> Result<Vec<AppLaunchTarget>, BackendError> {
    let mut output = Vec::new();
    let mut visited = 0usize;
    for root in start_menu_roots() {
        if visited >= MAX_APP_SCAN_VISITED {
            break;
        }
        let Ok(canonical_root) = root.canonicalize() else {
            continue;
        };
        if !canonical_root.is_dir() {
            continue;
        }
        collect_shortcuts(
            &canonical_root,
            &canonical_root,
            0,
            &mut visited,
            &mut output,
            MAX_START_MENU_APPS,
            query,
        );
    }
    for (hive, hive_name) in [(HKEY_CURRENT_USER, "HKCU"), (HKEY_LOCAL_MACHINE, "HKLM")] {
        collect_registered_app_paths(hive, hive_name, KEY_WOW64_64KEY, "64", &mut output, query);
        collect_registered_app_paths(hive, hive_name, KEY_WOW64_32KEY, "32", &mut output, query);
    }
    output.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.locator.cmp(&b.locator))
    });
    output.dedup_by(|a, b| same_discovered_app(a, b));
    output.truncate(max);
    Ok(output)
}

fn validate_shortcut_locator(locator: &str) -> Result<PathBuf, BackendError> {
    let path = PathBuf::from(locator);
    let canonical = path.canonicalize().map_err(fail)?;
    if !canonical.is_file()
        || !canonical
            .extension()
            .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("lnk"))
    {
        return Err(BackendError::Failed(
            "application shortcut is no longer valid".into(),
        ));
    }
    let trusted = start_menu_roots()
        .into_iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| canonical.starts_with(root));
    if !trusted {
        return Err(BackendError::Failed(
            "application shortcut is outside trusted Start Menu roots".into(),
        ));
    }
    Ok(canonical)
}

fn launch_shortcut(path: &Path) -> Result<(), BackendError> {
    use windows::core::PCWSTR;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: both strings are NUL-terminated and remain alive for the synchronous ShellExecuteW call.
    let result = unsafe {
        ShellExecuteW(
            HWND(0),
            PCWSTR::null(),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(BackendError::Failed(
            "Windows could not launch the discovered application shortcut".into(),
        ));
    }
    Ok(())
}

const UIA_EDIT_CONTROL_TYPE: i32 = 50004;

/// How far (px) the pointer may differ from where AOne last put it before it counts as the user
/// moving it. Absorbs rounding from DPI scaling; a safe default, not yet a setting.
/// A baseline older than this is ignored: between separate commands the user may legitimately
/// use the mouse, so only movement inside one action sequence counts as a takeover.
const BASELINE_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone)]
struct SnapshotIdentity {
    runtime_id: Vec<i32>,
    rect: Rect,
}

#[derive(Default)]
struct SnapshotCache {
    generation: u64,
    window_handle: u64,
    process_id: u32,
    elements: HashMap<String, SnapshotIdentity>,
}

pub struct WindowsBackend {
    kill: KillSwitch,
    pointer_tolerance: PointerToleranceProvider,
    /// Where AOne last placed the pointer; `None` until AOne has moved it (OPT-056).
    expected: Mutex<Option<((i32, i32), std::time::Instant)>>,
    /// True only while AOne itself holds the left button (inside click/drag).
    aone_button_down: AtomicBool,
    /// Inputs AOne may have partially pressed; retained until the matching key-up is sent.
    held_keys: Mutex<Vec<u16>>,
    held_text_units: Mutex<Vec<u16>>,
    /// One bounded snapshot's portable UIA runtime identities; no COM interfaces cross threads.
    snapshot_cache: Mutex<SnapshotCache>,
    next_snapshot_generation: AtomicU64,
}

impl WindowsBackend {
    pub fn new(kill: KillSwitch) -> Self {
        Self::with_tolerance_provider(kill, Arc::new(|| DEFAULT_POINTER_TOLERANCE_PX))
    }

    pub fn with_tolerance_provider(
        kill: KillSwitch,
        pointer_tolerance: PointerToleranceProvider,
    ) -> Self {
        Self {
            kill,
            pointer_tolerance,
            expected: Mutex::new(None),
            aone_button_down: AtomicBool::new(false),
            held_keys: Mutex::new(Vec::new()),
            held_text_units: Mutex::new(Vec::new()),
            snapshot_cache: Mutex::new(SnapshotCache::default()),
            next_snapshot_generation: AtomicU64::new(1),
        }
    }

    fn ensure_foreground(&self, window: &WindowId) -> Result<(), BackendError> {
        let current = self.foreground()?;
        if current.handle != window.handle || current.pid != window.pid {
            return Err(BackendError::Failed("foreground window changed".into()));
        }
        Ok(())
    }

    fn snapshot_identity(&self, window: &WindowId, id: &str) -> Option<SnapshotIdentity> {
        let cache = self
            .snapshot_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cache.window_handle != window.handle || cache.process_id != window.pid {
            return None;
        }
        cache.elements.get(id).cloned()
    }

    /// Return a fresh, visible UIA element only when it still matches the exact model-visible target.
    fn revalidated_live_element(
        &self,
        window: &WindowId,
        expected: &Element,
    ) -> Result<IUIAutomationElement, BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        self.ensure_foreground(window)?;
        let identity = self
            .snapshot_identity(window, &expected.id)
            .ok_or_else(|| BackendError::Failed("element snapshot is stale".into()))?;
        let live = resolve_live_element(window, &identity)?
            .ok_or_else(|| BackendError::Failed("element is no longer visible".into()))?;
        let fresh = cached_element(&live, &expected.id)
            .ok_or_else(|| BackendError::Failed("element is no longer actionable".into()))?;
        if &fresh != expected || !fresh.enabled || fresh.secure {
            return Err(BackendError::Failed(
                "element changed since the snapshot".into(),
            ));
        }
        // A foreground application can still contain a popup owned by another top-level HWND.
        // Refuse the action if the element centre is currently covered by a different root window.
        let (x, y) = fresh.rect.center();
        // SAFETY: WindowFromPoint and GetAncestor only inspect the current desktop window tree.
        // The POINT is a plain value and the returned HWNDs are compared, never dereferenced.
        unsafe {
            let hit = WindowFromPoint(POINT { x, y });
            if hit.0 == 0 || GetAncestor(hit, GA_ROOT).0 as usize != window.handle as usize {
                return Err(BackendError::Failed(
                    "element is covered by another window".into(),
                ));
            }
        }
        self.ensure_foreground(window)?;
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        Ok(live)
    }

    fn type_text_checked(&self, text: &str, window: Option<&WindowId>) -> Result<(), BackendError> {
        for unit_value in text.encode_utf16() {
            if self.kill.tripped() {
                let _ = self.release_all();
                return Err(BackendError::Failed("interrupted".into()));
            }
            if let Some(window) = window {
                if let Err(error) = self.ensure_foreground(window) {
                    let _ = self.release_all();
                    return Err(error);
                }
            }
            if self.user_takeover_detected(&[]) {
                let _ = self.release_all();
                return Err(BackendError::UserTookControl);
            }
            self.held_text_units
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(unit_value);
            if let Err(error) = send(&[unit(unit_value, false)]) {
                let _ = self.release_all();
                return Err(error);
            }
            // KEYEVENTF_UNICODE is represented by VK_PACKET in keyboard state queries.
            if self.user_takeover_detected(&[0xE7]) {
                let _ = self.release_all();
                return Err(BackendError::UserTookControl);
            }
            if let Err(error) = send(&[unit(unit_value, true)]) {
                let _ = self.release_all();
                return Err(error);
            }
            let mut held = self
                .held_text_units
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(index) = held.iter().rposition(|value| *value == unit_value) {
                held.remove(index);
            }
        }
        Ok(())
    }

    fn set_expected(&self, x: i32, y: i32) {
        *self.expected.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(((x, y), std::time::Instant::now()));
    }

    /// Move from the actual cursor position to a point with a bounded ease-in/ease-out path.
    /// The takeover check runs before each sample so a manual intervention stops the transition.
    fn move_smooth_to(&self, x: i32, y: i32, duration_ms: u64) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let mut cursor = POINT::default();
        // SAFETY: GetCursorPos writes one POINT through a valid pointer to a local we own.
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            let _ = self.release_all();
            return Err(BackendError::UserTookControl);
        }
        let from = (cursor.x, cursor.y);
        let to = (x, y);
        if from == to {
            self.set_expected(x, y);
            return Ok(());
        }

        let steps = trajectory_steps(duration_ms);
        let duration = Duration::from_millis(duration_ms);
        let started = Instant::now();
        for step in 1..=steps {
            if self.kill.tripped() {
                return Err(BackendError::Failed("interrupted".into()));
            }
            if self.user_takeover_detected(&[]) {
                let _ = self.release_all();
                return Err(BackendError::UserTookControl);
            }
            let (next_x, next_y) = trajectory_point(from, to, step, steps);
            // SAFETY: SetCursorPos accepts plain virtual-screen pixel coordinates.
            unsafe { SetCursorPos(next_x, next_y).map_err(fail)? };
            self.set_expected(next_x, next_y);
            let due = duration.mul_f64(step as f64 / steps as f64);
            if let Some(remaining) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
        Ok(())
    }

    fn pointer_moved_by_user(&self) -> Result<bool, BackendError> {
        let baseline = *self.expected.lock().unwrap_or_else(|e| e.into_inner());
        let Some(((ex, ey), at)) = baseline else {
            let mut point = POINT::default();
            // SAFETY: `GetCursorPos` writes one POINT through a valid pointer to a local we own.
            unsafe { GetCursorPos(&mut point).map_err(fail)? };
            self.set_expected(point.x, point.y);
            return Ok(false);
        };
        let mut point = POINT::default();
        // SAFETY: `GetCursorPos` writes one POINT through a valid pointer to a local we own.
        unsafe { GetCursorPos(&mut point).map_err(fail)? };
        if at.elapsed() > BASELINE_WINDOW {
            // Expire idle baselines rather than attributing old pointer movement to a new action.
            self.set_expected(point.x, point.y);
            return Ok(false);
        }
        let tolerance = clamp_pointer_tolerance_px(i64::from((self.pointer_tolerance)()));
        let moved =
            point.x.abs_diff(ex) > tolerance as u32 || point.y.abs_diff(ey) > tolerance as u32;
        if !moved {
            // Keep the same coordinates, but extend the observation window while an action polls.
            let mut expected = self.expected.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(((current_x, current_y), _)) = *expected {
                if current_x == ex && current_y == ey {
                    *expected = Some(((ex, ey), std::time::Instant::now()));
                }
            }
        }
        Ok(moved)
    }

    /// Fail closed if the cursor probe fails; ignore only buttons/keys AOne currently owns.
    fn user_takeover_detected(&self, aone_pressed_keys: &[u16]) -> bool {
        if self.pointer_moved_by_user().unwrap_or(true) {
            return true;
        }
        for key in [0x01_i32, 0x02, 0x04, 0x05, 0x06] {
            if unsafe { GetAsyncKeyState(key) } < 0 {
                if key == 0x01 && self.aone_button_down.load(Ordering::SeqCst) {
                    continue;
                }
                return true;
            }
        }
        let pressed: Vec<u16> = (0x08_u16..=0xFE)
            .filter(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
            .collect();
        has_unowned_pressed_key(&pressed, aone_pressed_keys)
    }
}

fn fail<E>(_: E) -> BackendError {
    BackendError::Failed("windows automation call failed".into())
}

fn role(t: i32) -> &'static str {
    match t {
        50000 => "button",
        50004 => "edit",
        50005 => "link",
        50011 => "menuitem",
        50002 => "checkbox",
        50013 => "radiobutton",
        50003 => "combobox",
        50020 => "text",
        _ => "other",
    }
}

fn automation() -> Result<IUIAutomation, BackendError> {
    // SAFETY: COM init is per-thread and idempotent for our purposes; a mode mismatch error is fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(fail)
    }
}

/// Time budget for one snapshot walk. A big browser tree must not stall the turn.
const SNAPSHOT_BUDGET: std::time::Duration = std::time::Duration::from_millis(600);
/// Deepest level followed; real UIs are far shallower and this stops runaway trees.
const MAX_DEPTH: usize = 40;
/// Elements visited (kept or skipped) per walk, so a tree of hidden nodes cannot spin forever.
const MAX_VISITED: usize = 4000;
/// Runtime IDs are small SAFEARRAYs; reject malformed or unexpectedly large provider values.
const MAX_RUNTIME_ID_PARTS: usize = 64;

struct Walk<'a> {
    auto: &'a IUIAutomation,
    walker: &'a IUIAutomationTreeWalker,
    cache_request: &'a IUIAutomationCacheRequest,
    deadline: std::time::Instant,
    max: usize,
    visited: usize,
    generation: u64,
    out: Vec<Element>,
    identities: HashMap<String, SnapshotIdentity>,
}

fn interactive(role: &str) -> bool {
    !matches!(role, "text" | "other")
}

/// True only when the element at its centre is the candidate or a descendant.
/// UIA failures fail closed: an interactive target is omitted unless hit-testing proves visibility.
fn on_top(w: &Walk<'_>, el: &IUIAutomationElement, r: &RECT) -> bool {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    // SAFETY: plain COM calls on interfaces we own; every failed lookup rejects the target.
    unsafe {
        let Ok(mut hit) = w
            .auto
            .ElementFromPointBuildCache(POINT { x: cx, y: cy }, w.cache_request)
        else {
            return false;
        };
        for _ in 0..=MAX_DEPTH {
            match w.auto.CompareElements(&hit, el) {
                Ok(equal) if equal.as_bool() => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
            let Ok(parent) = w.walker.GetParentElementBuildCache(&hit, w.cache_request) else {
                return false;
            };
            hit = parent;
        }
        false
    }
}

/// Create one element-scoped property cache used by every UIA traversal and point lookup.
fn create_cache_request(auto: &IUIAutomation) -> Result<IUIAutomationCacheRequest, BackendError> {
    // SAFETY: the request is configured before it is passed to UI Automation.
    unsafe {
        let request = auto.CreateCacheRequest().map_err(fail)?;
        request.SetTreeScope(TreeScope_Element).map_err(fail)?;
        for property in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_NamePropertyId,
            UIA_ProcessIdPropertyId,
        ] {
            request.AddProperty(property).map_err(fail)?;
        }
        Ok(request)
    }
}

struct SafeArrayGuard(*const SAFEARRAY);

impl Drop for SafeArrayGuard {
    fn drop(&mut self) {
        // SAFETY: `GetRuntimeId` transfers ownership of this SAFEARRAY to the caller.
        unsafe {
            let _ = SafeArrayDestroy(self.0);
        }
    }
}

/// Copy the UIA runtime identity into process-local memory and always release the SAFEARRAY.
fn runtime_id(element: &IUIAutomationElement) -> Result<Vec<i32>, BackendError> {
    // SAFETY: the returned SAFEARRAY is owned by this function and checked before access.
    unsafe {
        let raw = element.GetRuntimeId().map_err(fail)?;
        if raw.is_null() {
            return Err(BackendError::Failed(
                "UI Automation returned an empty runtime identity".into(),
            ));
        }
        let _guard = SafeArrayGuard(raw);
        if SafeArrayGetDim(raw) != 1 {
            return Err(BackendError::Failed(
                "UI Automation returned an invalid runtime identity".into(),
            ));
        }
        let lower = SafeArrayGetLBound(raw, 1).map_err(fail)?;
        let upper = SafeArrayGetUBound(raw, 1).map_err(fail)?;
        let length = upper
            .checked_sub(lower)
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| n.checked_add(1))
            .filter(|n| (1..=MAX_RUNTIME_ID_PARTS).contains(n))
            .ok_or_else(|| {
                BackendError::Failed("UI Automation runtime identity size is invalid".into())
            })?;
        let mut data = std::ptr::null_mut();
        SafeArrayAccessData(raw, &mut data).map_err(fail)?;
        if data.is_null() {
            let _ = SafeArrayUnaccessData(raw);
            return Err(BackendError::Failed(
                "UI Automation runtime identity data is unavailable".into(),
            ));
        }
        let values = std::slice::from_raw_parts(data.cast::<i32>(), length).to_vec();
        SafeArrayUnaccessData(raw).map_err(fail)?;
        Ok(values)
    }
}

/// Re-resolve a generation-scoped UIA identity from its saved centre point and exact HWND root.
/// The returned COM interface is local to the current operation and is never retained across threads.
fn resolve_live_element(
    window: &WindowId,
    identity: &SnapshotIdentity,
) -> Result<Option<IUIAutomationElement>, BackendError> {
    let auto = automation()?;
    let cache_request = create_cache_request(&auto)?;
    // SAFETY: each COM object is created and consumed on this call's COM-initialized thread.
    let root = unsafe {
        auto.ElementFromHandleBuildCache(HWND(window.handle as isize), &cache_request)
            .map_err(fail)?
    };
    let walker = unsafe { auto.ControlViewWalker().map_err(fail)? };
    let (x, y) = identity.rect.center();
    // Re-hit-test the original point, then walk only its bounded parent chain.
    let mut current = unsafe {
        auto.ElementFromPointBuildCache(POINT { x, y }, &cache_request)
            .map_err(fail)?
    };
    let mut matched = None;
    for _ in 0..=MAX_DEPTH {
        match unsafe { auto.CompareElements(&current, &root) } {
            Ok(equal) if equal.as_bool() => return Ok(matched),
            Ok(_) => {}
            Err(_) => return Ok(None),
        }
        if matched.is_none() && runtime_id(&current).is_ok_and(|value| value == identity.runtime_id)
        {
            let process_id = unsafe { current.CachedProcessId().map_err(fail)? };
            if process_id < 0 || process_id as u32 != window.pid {
                return Ok(None);
            }
            matched = Some(current.clone());
        }
        current = match unsafe { walker.GetParentElementBuildCache(&current, &cache_request) } {
            Ok(parent) => parent,
            Err(_) => return Ok(None),
        };
    }
    Ok(None)
}

fn unsupported_pattern(error: &windows::core::Error) -> bool {
    error.code().0 as u32 == UIA_E_NOTSUPPORTED
}

fn cached_element(element: &IUIAutomationElement, id: &str) -> Option<Element> {
    // All values below were prefetched by `create_cache_request`; no live per-property RPCs.
    unsafe {
        if element.CachedIsOffscreen().ok()?.as_bool() {
            return None;
        }
        let rect = element.CachedBoundingRectangle().ok()?;
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return None;
        }
        let control_type = element.CachedControlType().ok()?.0;
        let role = role(control_type);
        let name = element
            .CachedName()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let enabled = element
            .CachedIsEnabled()
            .map(|value| value.as_bool())
            .unwrap_or(false);
        let secure = match element.CachedIsPassword() {
            Ok(value) => value.as_bool(),
            Err(_) => control_type == UIA_EDIT_CONTROL_TYPE,
        };
        Some(Element {
            id: id.to_owned(),
            role: role.to_owned(),
            name,
            rect: Rect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            },
            enabled,
            secure,
        })
    }
}

fn visit(w: &mut Walk<'_>, el: &IUIAutomationElement, depth: usize) {
    // SAFETY: plain COM calls on interfaces we own; every failure just skips that branch.
    unsafe {
        let mut child = w
            .walker
            .GetFirstChildElementBuildCache(el, w.cache_request)
            .ok();
        while let Some(c) = child {
            if w.out.len() >= w.max
                || w.visited >= MAX_VISITED
                || std::time::Instant::now() >= w.deadline
            {
                return;
            }
            w.visited += 1;
            // An offscreen element or an unreadable offscreen flag hides its whole subtree.
            let offscreen = c
                .CachedIsOffscreen()
                .map(|value| value.as_bool())
                .unwrap_or(true);
            if !offscreen {
                let rect = c.CachedBoundingRectangle();
                let control_type = c.CachedControlType();
                if let (Ok(rect), Ok(control_type)) = (rect, control_type) {
                    let role_name = role(control_type.0);
                    let sized = rect.right > rect.left && rect.bottom > rect.top;
                    if sized && (!interactive(role_name) || on_top(w, &c, &rect)) {
                        if let Ok(runtime_id) = runtime_id(&c) {
                            let index = w.out.len();
                            let id = format!("uia#{}-{index}", w.generation);
                            if let Some(element) = cached_element(&c, &id) {
                                w.identities.insert(
                                    id.clone(),
                                    SnapshotIdentity {
                                        runtime_id,
                                        rect: element.rect,
                                    },
                                );
                                w.out.push(element);
                            }
                        }
                    }
                }
                // Containers that do not expose every cached property can still contain usable
                // descendants; keep walking unless the subtree was explicitly offscreen.
                if depth < MAX_DEPTH {
                    visit(w, &c, depth + 1);
                }
            }
            child = w
                .walker
                .GetNextSiblingElementBuildCache(&c, w.cache_request)
                .ok();
        }
    }
}

/// Bounded Control View walk. All properties are cached, and the resulting runtime identities
/// allow later revalidation at the saved point without walking the complete tree again.
fn walk_with(
    window: &WindowId,
    max: usize,
    budget: std::time::Duration,
    generation: u64,
) -> Result<(Vec<Element>, HashMap<String, SnapshotIdentity>), BackendError> {
    let auto = automation()?;
    let cache_request = create_cache_request(&auto)?;
    // SAFETY: the root and each traversed child are fetched with the configured property cache.
    unsafe {
        let root = auto
            .ElementFromHandleBuildCache(HWND(window.handle as isize), &cache_request)
            .map_err(fail)?;
        let walker = auto.ControlViewWalker().map_err(fail)?;
        let mut walk = Walk {
            auto: &auto,
            walker: &walker,
            cache_request: &cache_request,
            deadline: std::time::Instant::now() + budget,
            max,
            visited: 0,
            generation,
            out: Vec::new(),
            identities: HashMap::new(),
        };
        visit(&mut walk, &root, 0);
        Ok((walk.out, walk.identities))
    }
}

fn send(inputs: &[INPUT]) -> Result<(), BackendError> {
    // SAFETY: slice of fully initialised INPUT structs.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(BackendError::Failed("input was blocked or partial".into()))
    }
}

fn mouse(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unit(u: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0),
                wScan: u,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn vk(key: &str) -> Option<u16> {
    Some(match key {
        "enter" => 0x0D,
        "tab" => 0x09,
        "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "space" => 0x20,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        _ => return None,
    })
}

fn vkey(code: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Global kill hotkey Ctrl+Alt+Pause (`RegisterHotKey` on a dedicated message-loop thread). Each press
/// toggles the switch. Returns false if the hotkey is taken. UNVERIFIED on Windows.
pub fn spawn_kill_hotkey(kill: KillSwitch) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("aone-desktop-kill-hotkey".into())
        .spawn(move || {
            // SAFETY: registers on this thread's queue, then pumps only its own messages.
            let ok =
                unsafe { RegisterHotKey(HWND(0), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x13) }
                    .is_ok();
            // With Ctrl held, many keyboards report the Pause key as Break (VK_CANCEL), so register both.
            let _ =
                unsafe { RegisterHotKey(HWND(0), 2, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x03) };
            let _ = tx.send(ok);
            if !ok {
                return;
            }
            let mut msg = MSG::default();
            // SAFETY: valid MSG buffer; loop ends when GetMessageW reports quit/error.
            while unsafe { GetMessageW(&mut msg, HWND(0), 0, 0) }.0 > 0 {
                if msg.message == WM_HOTKEY {
                    if kill.tripped() {
                        kill.reset();
                    } else {
                        kill.trip();
                    }
                }
            }
        });
    spawned.is_ok() && rx.recv().unwrap_or(false)
}

const MAX_PROCESS_SCAN: usize = 4096;
const MAX_PROCESS_WINDOWS: usize = 256;
const MAX_WINDOW_SCAN: usize = 4096;
const CLOSE_GRACE: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the handle returned by a Win32 API.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn process_session(pid: u32) -> Result<u32, BackendError> {
    let mut session = 0u32;
    // SAFETY: session is a valid writable output buffer.
    unsafe { ProcessIdToSessionId(pid, &mut session).map_err(fail)? };
    Ok(session)
}

fn current_session() -> Result<(u32, u32), BackendError> {
    // SAFETY: GetCurrentProcessId has no pointer parameters.
    let pid = unsafe { GetCurrentProcessId() };
    Ok((pid, process_session(pid)?))
}

fn open_query_process(pid: u32) -> Result<OwnedHandle, BackendError> {
    // Query rights are sufficient for process identity; synchronize is used only to wait
    // for a graceful exit. No process-termination right is requested.
    let handle = unsafe {
        OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).map_err(fail)?
    };
    Ok(OwnedHandle(handle))
}

fn creation_time(handle: HANDLE) -> Result<u64, BackendError> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all FILETIME values are writable outputs; handle remains owned by caller.
    unsafe {
        GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).map_err(fail)?;
    }
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn is_same_process_session(pid: u32, expected_session: u32) -> bool {
    process_session(pid).is_ok_and(|session| session == expected_session)
}

fn is_process_still_running(handle: HANDLE) -> Result<bool, BackendError> {
    // SAFETY: handle is a live process handle opened with PROCESS_SYNCHRONIZE.
    let result = unsafe { WaitForSingleObject(handle, 0) };
    match result.0 {
        0x0000_0000 => Ok(false), // WAIT_OBJECT_0
        0x0000_0102 => Ok(true),  // WAIT_TIMEOUT
        _ => Err(BackendError::Failed("could not verify process exit".into())),
    }
}

fn window_matches(window: &WindowInfo) -> Result<bool, BackendError> {
    let hwnd = HWND(window.handle as isize);
    if !unsafe { IsWindow(hwnd) }.as_bool() {
        return Ok(false);
    }
    let mut actual_pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut actual_pid)) };
    if actual_pid != window.pid {
        return Ok(false);
    }
    // Access/query failures are errors, never evidence that the window disappeared.
    let process = open_query_process(actual_pid)?;
    let started_at = creation_time(process.0)?;
    Ok(started_at == window.started_at)
}

struct WindowEnumState {
    session_id: u32,
    current_pid: u32,
    only_pid: Option<u32>,
    max: usize,
    include_empty_titles: bool,
    visited: usize,
    scan_limit_exceeded: bool,
    reached_limit: bool,
    windows: Vec<WindowInfo>,
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows invokes this callback synchronously with the non-null pointer supplied
    // by enumerate_windows; the stack-owned state outlives the complete enumeration call.
    let state = unsafe { &mut *(data.0 as *mut WindowEnumState) };
    if state.windows.len() >= state.max {
        state.reached_limit = true;
        return BOOL(0);
    }
    if state.visited >= MAX_WINDOW_SCAN {
        state.scan_limit_exceeded = true;
        return BOOL(0);
    }
    state.visited += 1;
    if !unsafe { IsWindow(hwnd) }.as_bool() {
        return BOOL(1);
    }

    let mut pid = 0u32;
    // SAFETY: pid is a valid writable output; hwnd is supplied by EnumWindows.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0
        || pid == state.current_pid
        || state.only_pid.is_some_and(|expected| expected != pid)
    {
        return BOOL(1);
    }
    if !is_same_process_session(pid, state.session_id) {
        return BOOL(1);
    }
    let Ok(process) = open_query_process(pid) else {
        return BOOL(1);
    };
    let Ok(started_at) = creation_time(process.0) else {
        return BOOL(1);
    };

    let mut title_buf = [0u16; 512];
    // SAFETY: title_buf is writable and hwnd was supplied by EnumWindows.
    let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) }.max(0) as usize;
    let title = String::from_utf16_lossy(&title_buf[..title_len.min(title_buf.len())]);
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    if title.is_empty() && !visible && !state.include_empty_titles {
        return BOOL(1);
    }

    state.windows.push(WindowInfo {
        handle: hwnd.0 as u64,
        pid,
        started_at,
        title,
        visible,
    });
    BOOL(1)
}

fn enumerate_windows(
    session_id: u32,
    current_pid: u32,
    only_pid: Option<u32>,
    max: usize,
    include_empty_titles: bool,
) -> Result<Vec<WindowInfo>, BackendError> {
    let mut state = WindowEnumState {
        session_id,
        current_pid,
        only_pid,
        max: max.min(MAX_PROCESS_WINDOWS),
        include_empty_titles,
        visited: 0,
        scan_limit_exceeded: false,
        reached_limit: false,
        windows: Vec::new(),
    };
    // SAFETY: callback is synchronous and data points to state which remains live until return.
    let enumeration = unsafe {
        EnumWindows(
            Some(collect_window),
            LPARAM((&mut state as *mut WindowEnumState) as isize),
        )
    };
    if state.scan_limit_exceeded {
        return Err(BackendError::Failed(
            "window enumeration exceeded its safety bound".into(),
        ));
    }
    match enumeration {
        Ok(()) => {}
        // EnumWindows returns FALSE when our callback stops after reaching the requested bound.
        Err(_) if state.reached_limit => {}
        Err(error) => return Err(fail(error)),
    }
    Ok(state.windows)
}

fn enumerate_processes(max: usize) -> Result<Vec<ProcessInfo>, BackendError> {
    if max == 0 {
        return Ok(Vec::new());
    }
    let (current_pid, current_session) = current_session()?;
    // SAFETY: process enumeration is read-only; snapshot ownership is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(fail)? };
    let _snapshot_guard = OwnedHandle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: entry is writable and dwSize is initialized as required by Tool Help.
    unsafe { Process32FirstW(snapshot, &mut entry).map_err(fail)? };

    let mut result = Vec::new();
    let mut visited = 0usize;
    loop {
        visited += 1;
        if visited > MAX_PROCESS_SCAN {
            return Err(BackendError::Failed(
                "process enumeration exceeded its safety bound".into(),
            ));
        }

        let pid = entry.th32ProcessID;
        if pid != 0 && pid != current_pid && is_same_process_session(pid, current_session) {
            if let Ok(process) = open_query_process(pid) {
                if let Ok(started_at) = creation_time(process.0) {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|unit| *unit == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    result.push(ProcessInfo {
                        pid,
                        name,
                        started_at,
                    });
                }
            }
        }
        if result.len() >= max {
            break;
        }
        match unsafe { Process32NextW(snapshot, &mut entry) } {
            Ok(()) => {}
            Err(error) if error.code().0 == 0x8007_0012u32 as i32 => break, // ERROR_NO_MORE_FILES
            Err(_) => {
                return Err(BackendError::Failed(
                    "could not finish enumerating the process snapshot".into(),
                ));
            }
        }
    }
    Ok(result)
}

impl DesktopBackend for WindowsBackend {
    fn discover_apps(
        &self,
        max: usize,
        query: Option<&str>,
    ) -> Result<Vec<AppLaunchTarget>, BackendError> {
        let limit = max.min(crate::controller::MAX_APP_DISCOVERY_CANDIDATES);
        let mut output = discover_start_menu_apps(limit, query)?;
        for target in discover_packaged_apps(query) {
            let has_classic_registration = output.iter().any(|existing| {
                existing.locator.starts_with("app-paths|")
                    && existing
                        .display_name
                        .eq_ignore_ascii_case(&target.display_name)
            });
            if !has_start_menu_entry(&output, &target.display_name) && !has_classic_registration {
                output.push(target);
            }
        }
        for target in discover_portable_apps(query) {
            let has_registered_name = output.iter().any(|existing| {
                !existing.locator.starts_with("portable|")
                    && existing
                        .display_name
                        .eq_ignore_ascii_case(&target.display_name)
            });
            if !has_registered_name {
                output.push(target);
            }
        }
        output.sort_by(|a, b| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
                .then_with(|| a.locator.cmp(&b.locator))
        });
        output.dedup_by(|a, b| same_discovered_app(a, b));
        output.truncate(limit);
        Ok(output)
    }

    fn launch_discovered_app(&self, target: &AppLaunchTarget) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        if target.locator.starts_with("app-paths|") {
            let path = validate_registered_app_locator(&target.locator)?;
            launch_registered_app(&path)
        } else if let Some(aumid) = target.locator.strip_prefix("appx|") {
            launch_packaged_app(aumid)
        } else if target.locator.starts_with("portable|") {
            let path = validate_portable_locator(&target.locator)?;
            launch_portable_app(&path)
        } else {
            let path = validate_shortcut_locator(&target.locator)?;
            launch_shortcut(&path)
        }
    }

    fn foreground(&self) -> Result<WindowId, BackendError> {
        // SAFETY: `GetForegroundWindow` returns a window handle or null (checked); `pid` and
        // the 256-element UTF-16 buffer are valid for the duration of the Win32 calls, and
        // `GetWindowTextW`'s returned length is clamped before slicing `buf`.
        unsafe {
            let h = GetForegroundWindow();
            if h.0 == 0 {
                return Err(BackendError::Unavailable);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(h, &mut buf).max(0) as usize;
            Ok(WindowId {
                handle: h.0 as u64,
                pid,
                title: String::from_utf16_lossy(&buf[..len.min(256)]),
            })
        }
    }

    fn snapshot(&self, window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError> {
        let generation = self
            .next_snapshot_generation
            .fetch_add(1, Ordering::Relaxed)
            .max(1);
        let (elements, identities) = walk_with(
            window,
            max.min(crate::controller::MAX_NODES),
            SNAPSHOT_BUDGET,
            generation,
        )?;
        let mut cache = self
            .snapshot_cache
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Concurrent captures may finish out of order. Never let an older walk replace the
        // identity map belonging to a newer model-visible snapshot.
        if generation > cache.generation {
            cache.generation = generation;
            cache.window_handle = window.handle;
            cache.process_id = window.pid;
            cache.elements = identities;
        }
        Ok(elements)
    }

    fn element(&self, window: &WindowId, id: &str) -> Result<Option<Element>, BackendError> {
        let identity = {
            let cache = self
                .snapshot_cache
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            if cache.window_handle != window.handle || cache.process_id != window.pid {
                return Ok(None);
            }
            let Some(identity) = cache.elements.get(id) else {
                return Ok(None);
            };
            identity.clone()
        };
        let Some(live) = resolve_live_element(window, &identity)? else {
            return Ok(None);
        };
        Ok(cached_element(&live, id))
    }

    fn activate(&self, window: &WindowId, expected: &Element) -> Result<Activation, BackendError> {
        let live = self.revalidated_live_element(window, expected)?;
        // Prefer Toggle for checkable controls; a control may expose both patterns.
        let toggle =
            unsafe { live.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) };
        match toggle {
            Ok(pattern) => {
                // Re-check foreground immediately before invoking the already-bound UIA pattern.
                self.ensure_foreground(window)?;
                if self.kill.tripped() {
                    return Err(BackendError::Failed("interrupted".into()));
                }
                if self.user_takeover_detected(&[]) {
                    return Err(BackendError::UserTookControl);
                }
                unsafe {
                    pattern.Toggle().map_err(fail)?;
                }
                Ok(Activation::Toggled)
            }
            Err(error) if unsupported_pattern(&error) => {
                let live = self.revalidated_live_element(window, expected)?;
                let invoke = unsafe {
                    live.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                };
                match invoke {
                    Ok(pattern) => {
                        self.ensure_foreground(window)?;
                        if self.kill.tripped() {
                            return Err(BackendError::Failed("interrupted".into()));
                        }
                        if self.user_takeover_detected(&[]) {
                            return Err(BackendError::UserTookControl);
                        }
                        unsafe {
                            pattern.Invoke().map_err(fail)?;
                        }
                        Ok(Activation::Invoked)
                    }
                    Err(error) if unsupported_pattern(&error) => Ok(Activation::NoPattern),
                    Err(error) => Err(fail(error)),
                }
            }
            Err(error) => Err(fail(error)),
        }
    }

    fn click(&self, x: i32, y: i32) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        self.move_smooth_to(x, y, DEFAULT_MOVE_DURATION_MS as u64)?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.aone_button_down.store(true, Ordering::SeqCst);
        if let Err(error) = send(&[mouse(MOUSEEVENTF_LEFTDOWN)]) {
            let _ = self.release_all();
            return Err(error);
        }
        // A physical key/button pressed while AOne holds the mouse cancels the click.
        if self.user_takeover_detected(&[]) {
            let _ = self.release_all();
            return Err(BackendError::UserTookControl);
        }
        match send(&[mouse(MOUSEEVENTF_LEFTUP)]) {
            Ok(()) => {
                self.aone_button_down.store(false, Ordering::SeqCst);
                Ok(())
            }
            Err(error) => {
                let _ = self.release_all();
                Err(error)
            }
        }
    }

    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        self.type_text_checked(text, None)
    }

    fn type_text_in(&self, window: &WindowId, text: &str) -> Result<(), BackendError> {
        self.type_text_checked(text, Some(window))
    }

    fn key(&self, key: &str) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let vk = vk(key).ok_or_else(|| BackendError::Failed("key not allowed".into()))?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(vk);
        if let Err(error) = send(&[vkey(vk, false)]) {
            let _ = self.release_all();
            return Err(error);
        }
        let owned_keys = self
            .held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if self.user_takeover_detected(&owned_keys) {
            let _ = self.release_all();
            return Err(BackendError::UserTookControl);
        }
        if let Err(error) = send(&[vkey(vk, true)]) {
            let _ = self.release_all();
            return Err(error);
        }
        let mut held = self.held_keys.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = held.iter().rposition(|value| *value == vk) {
            held.remove(index);
        }
        Ok(())
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // Move to the drag origin before pressing; a failed approach never leaves a button held.
        self.move_smooth_to(from.0, from.1, DEFAULT_MOVE_DURATION_MS as u64)?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.aone_button_down.store(true, Ordering::SeqCst);
        if let Err(error) = send(&[mouse(MOUSEEVENTF_LEFTDOWN)]) {
            let _ = self.release_all();
            return Err(error);
        }
        let steps = trajectory_steps(DEFAULT_DRAG_DURATION_MS);
        let duration = Duration::from_millis(DEFAULT_DRAG_DURATION_MS);
        let started = Instant::now();
        let mut result = Ok(());
        for step in 1..=steps {
            if self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            // OPT-056: manual pointer movement during a drag ends the action and releases the button.
            if self.user_takeover_detected(&[]) {
                result = Err(BackendError::UserTookControl);
                break;
            }
            let (x, y) = trajectory_point(from, to, step, steps);
            // SAFETY: SetCursorPos accepts plain virtual-screen pixel coordinates.
            if unsafe { SetCursorPos(x, y) }.is_err() {
                result = Err(BackendError::Failed("cursor move failed".into()));
                break;
            }
            self.set_expected(x, y);
            let due = duration.mul_f64(step as f64 / steps as f64);
            if let Some(remaining) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
        // The button is released on every path, including failure and kill.
        result.and(self.release_all())
    }

    fn scroll(&self, notches: i32) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // One notch is WHEEL_DELTA (120). Positive mouseData scrolls UP, so "down" is negative.
        let delta = notches.saturating_mul(-120);
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        send(&[input])
    }

    fn open_app(&self, id: &str) -> Result<(), BackendError> {
        // Fixed table: no user or model text ever reaches the command line.
        let (program, argument): (&str, Option<&str>) = match id {
            "notepad" => ("notepad.exe", None),
            "calculator" => ("calc.exe", None),
            "paint" => ("mspaint.exe", None),
            "explorer" => ("explorer.exe", None),
            "downloads" => ("explorer.exe", Some("shell:Downloads")),
            "documents" => ("explorer.exe", Some("shell:Personal")),
            _ => return Err(BackendError::Failed("app not allowed".into())),
        };
        let mut command = std::process::Command::new(program);
        if let Some(argument) = argument {
            command.arg(argument);
        }
        // Start the app with a minimal environment: no inherited secrets, only what Windows apps need.
        command.env_clear();
        for name in [
            "SystemRoot",
            "windir",
            "SystemDrive",
            "COMSPEC",
            "PATHEXT",
            "PATH",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "HOMEDRIVE",
            "HOMEPATH",
            "USERNAME",
            "USERDOMAIN",
            "COMPUTERNAME",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "PUBLIC",
            "ALLUSERSPROFILE",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.spawn().map(|_| ()).map_err(fail)
    }

    fn processes(&self, max: usize) -> Result<Vec<ProcessInfo>, BackendError> {
        enumerate_processes(max.min(crate::controller::MAX_DESKTOP_RECORDS))
    }

    fn windows(&self, max: usize) -> Result<Vec<WindowInfo>, BackendError> {
        let (current_pid, session_id) = current_session()?;
        enumerate_windows(
            session_id,
            current_pid,
            None,
            max.min(crate::controller::MAX_DESKTOP_RECORDS),
            false,
        )
    }

    fn activate_window(&self, window: &WindowInfo) -> Result<(), BackendError> {
        if !window_matches(window)? {
            return Err(BackendError::Failed(
                "window identity changed; refresh desktop_windows".into(),
            ));
        }
        let (_, session_id) = current_session()?;
        if !is_same_process_session(window.pid, session_id) {
            return Err(BackendError::Failed(
                "window is outside the current interactive session".into(),
            ));
        }
        let hwnd = HWND(window.handle as isize);
        // SetForegroundWindow leaves a minimized window minimized.
        if unsafe { IsIconic(hwnd) }.as_bool() {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
        }
        // SAFETY: hwnd was revalidated against HWND, PID and process creation time.
        if !unsafe { SetForegroundWindow(hwnd) }.as_bool() {
            return Err(BackendError::Failed(
                "Windows refused to activate the selected window".into(),
            ));
        }
        // SAFETY: a read-only query of the foreground handle.
        if unsafe { GetForegroundWindow() } != hwnd {
            return Err(BackendError::Failed(
                "selected window did not become foreground".into(),
            ));
        }
        Ok(())
    }

    fn close_window(&self, window: &WindowInfo, cancel: &AtomicBool) -> Result<(), BackendError> {
        if cancel.load(Ordering::Acquire) || self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        if !window_matches(window)? {
            return Err(BackendError::Failed(
                "window identity changed; refresh desktop_windows".into(),
            ));
        }
        let (_, session_id) = current_session()?;
        if !is_same_process_session(window.pid, session_id) {
            return Err(BackendError::Failed(
                "window is outside the current interactive session".into(),
            ));
        }
        let hwnd = HWND(window.handle as isize);
        // WM_CLOSE asks the owning application to close gracefully; no process termination API
        // is used. Success requires the exact HWND/PID/process-generation tuple to disappear.
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(fail)?;
        }
        let deadline = Instant::now() + CLOSE_GRACE;
        loop {
            if cancel.load(Ordering::Acquire) || self.kill.tripped() {
                return Err(BackendError::Failed("window close interrupted".into()));
            }
            if !window_matches(window)? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(BackendError::Failed(
                    "the application did not close the selected window before the deadline".into(),
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    fn close_process(
        &self,
        process: &ProcessInfo,
        cancel: &AtomicBool,
    ) -> Result<(), BackendError> {
        if cancel.load(Ordering::Acquire) || self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let (_, current_session) = current_session()?;
        if !is_same_process_session(process.pid, current_session) {
            return Err(BackendError::Failed(
                "process is outside the current interactive session".into(),
            ));
        }
        let handle = open_query_process(process.pid)?;
        if creation_time(handle.0)? != process.started_at {
            return Err(BackendError::Failed(
                "process identity changed; refresh desktop_processes".into(),
            ));
        }
        if !is_process_still_running(handle.0)? {
            return Ok(());
        }

        let windows = enumerate_windows(
            current_session,
            unsafe { GetCurrentProcessId() },
            Some(process.pid),
            MAX_PROCESS_WINDOWS,
            true,
        )?;
        if windows.is_empty() {
            return Err(BackendError::Failed(
                "the process has no closeable top-level window; no force termination was attempted"
                    .into(),
            ));
        }

        for window in windows {
            if cancel.load(Ordering::Acquire) || self.kill.tripped() {
                return Err(BackendError::Failed(
                    "process close interrupted; the process was not force-killed".into(),
                ));
            }
            if window.started_at != process.started_at {
                return Err(BackendError::Failed(
                    "window/process identity changed during close".into(),
                ));
            }
            if window_matches(&window)? {
                let hwnd = HWND(window.handle as isize);
                // SAFETY: each HWND is checked against the same PID and process generation first.
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(fail)?;
                }
            }
        }

        let deadline = Instant::now() + CLOSE_GRACE;
        loop {
            if cancel.load(Ordering::Acquire) || self.kill.tripped() {
                return Err(BackendError::Failed(
                    "process close interrupted; the process was not force-killed".into(),
                ));
            }
            if !is_process_still_running(handle.0)? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(BackendError::Failed(
                    "the process did not exit after graceful close; no force termination was attempted".into(),
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(self.user_takeover_detected(&[]))
    }

    fn release_all(&self) -> Result<(), BackendError> {
        let left_down = self.aone_button_down.load(Ordering::SeqCst);
        let held_keys = self
            .held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let held_text = self
            .held_text_units
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut inputs =
            Vec::with_capacity((if left_down { 1 } else { 0 }) + held_keys.len() + held_text.len());
        if left_down {
            inputs.push(mouse(MOUSEEVENTF_LEFTUP));
        }
        for value in held_text.iter().rev() {
            inputs.push(unit(*value, true));
        }
        for key in held_keys.iter().rev() {
            inputs.push(vkey(*key, true));
        }
        if inputs.is_empty() {
            return Ok(());
        }
        send(&inputs)?;
        self.aone_button_down.store(false, Ordering::SeqCst);
        self.held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.held_text_units
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        Ok(())
    }
}

#[cfg(test)]
mod registered_app_discovery_tests {
    use super::*;

    #[test]
    fn registered_app_locators_are_opaque_and_strictly_parsed() {
        assert_eq!(
            registered_locator_parts(
                r"app-paths|HKLM|64|steam.exe|C:\Program Files\Steam\steam.exe"
            ),
            Some((
                "HKLM",
                "64",
                "steam.exe",
                r"C:\Program Files\Steam\steam.exe"
            ))
        );
        for invalid in [
            "app-paths|HKLM|64|steam.exe",
            r"app-paths|HKCR|64|steam.exe|C:\Steam.exe",
            r"app-paths|HKLM|other|steam.exe|C:\Steam.exe",
            r"app-paths|HKLM|64||C:\Steam.exe",
        ] {
            assert!(registered_locator_parts(invalid).is_none());
        }
    }

    #[test]
    fn duplicate_registry_views_for_the_same_executable_are_deduplicated() {
        let left = AppLaunchTarget {
            display_name: "Steam".into(),
            locator: r"app-paths|HKLM|64|steam.exe|C:\Steam\steam.exe".into(),
        };
        let right = AppLaunchTarget {
            display_name: "steam".into(),
            locator: r"app-paths|HKLM|32|steam.exe|c:\steam\steam.exe".into(),
        };
        assert!(same_discovered_app(&left, &right));
        let other = AppLaunchTarget {
            display_name: "Steam".into(),
            locator: r"app-paths|HKCU|64|steam.exe|C:\Other\steam.exe".into(),
        };
        assert!(!same_discovered_app(&left, &other));
    }

    #[test]
    fn app_paths_entries_do_not_duplicate_start_menu_names() {
        let start_menu = vec![AppLaunchTarget {
            display_name: "Steam".into(),
            locator: r"C:\\Users\\Public\\Start Menu\\Steam.lnk".into(),
        }];
        assert!(has_start_menu_entry(&start_menu, "steam"));
        assert!(!has_start_menu_entry(&start_menu, "Notepad"));
        let registered_only = vec![AppLaunchTarget {
            display_name: "Steam".into(),
            locator: r"app-paths|HKLM|64|steam.exe|C:\\Steam\\steam.exe".into(),
        }];
        assert!(!has_start_menu_entry(&registered_only, "Steam"));
    }

    #[test]
    fn winrt_package_manager_can_query_the_current_users_catalog_with_a_bounded_wait() {
        let result = run_appx_worker(Duration::from_secs(8), || {
            if !ensure_winrt_mta() {
                return Err(BackendError::Failed(
                    "WinRT MTA initialization failed".into(),
                ));
            }
            let manager = PackageManager::new().map_err(fail)?;
            let packages = manager
                .FindPackagesByUserSecurityId(&HSTRING::new())
                .map_err(fail)?;
            for package in packages {
                let identity = package.Id().map_err(fail)?;
                let name = identity.Name().map_err(fail)?;
                assert!(!name.to_string().is_empty());
                break;
            }
            Ok(())
        });
        assert!(
            result.is_ok(),
            "current-user package catalog must be queryable: {result:?}"
        );
    }

    #[test]
    fn packaged_app_ids_require_a_valid_family_and_entry_separator() {
        assert!(valid_aumid("Microsoft.WindowsStore_8wekyb3d8bbwe!App"));
        assert!(!valid_aumid("!App"));
        assert!(!valid_aumid("Package!"));
        assert!(!valid_aumid("Package!App!Extra"));
        assert!(!valid_aumid("Package!App|unsafe"));
    }

    #[test]
    fn portable_locators_bind_path_size_and_modified_stamp() {
        let parsed = portable_locator_parts("portable|12|34|C:\\Apps\\Demo.exe");
        assert_eq!(parsed, Some((12, 34, "C:\\Apps\\Demo.exe")));
        assert!(portable_locator_parts("portable|12|34").is_none());
        assert!(portable_locator_parts("portable|bad|34|C:\\Apps\\Demo.exe").is_none());
    }

    #[test]
    fn portable_display_names_use_parent_for_generic_launchers() {
        assert_eq!(
            portable_display_name(Path::new(r"C:\Apps\VLC\vlc.exe")).as_deref(),
            Some("vlc")
        );
        assert_eq!(
            portable_display_name(Path::new(r"C:\Apps\VLC\launcher.exe")).as_deref(),
            Some("VLC")
        );
    }

    #[test]
    fn portable_query_can_match_the_application_folder_name() {
        assert_eq!(
            portable_display_name_for_query(Path::new(r"C:\Apps\MyTool\core.exe"), Some("mytool"))
                .as_deref(),
            Some("MyTool")
        );
        assert_eq!(
            portable_display_name_for_query(Path::new(r"C:\Apps\MyTool\core.exe"), Some("core"))
                .as_deref(),
            Some("core")
        );
    }

    #[test]
    fn portable_scan_finds_unregistered_exe_and_rejects_replaced_file() {
        let temporary_root =
            std::env::temp_dir().join(format!("aone-portable-discovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temporary_root);
        std::fs::create_dir_all(&temporary_root).expect("temporary portable root");
        let root = temporary_root
            .canonicalize()
            .expect("canonical temporary portable root");
        let executable = root.join("PortableDemo.exe");
        std::fs::write(&executable, b"MZ").expect("temporary executable fixture");

        let mut discovered = Vec::new();
        let mut visited = 0usize;
        let mut seen = std::collections::HashSet::new();
        collect_portable_executables(
            &root,
            &root,
            0,
            1,
            &mut visited,
            &mut seen,
            &mut discovered,
            Some("portable"),
            Instant::now() + Duration::from_secs(2),
        );
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].display_name, "PortableDemo");
        let locator = discovered[0].locator.clone();
        assert!(
            validate_portable_locator(&locator).is_ok(),
            "fresh file identity must validate"
        );

        std::fs::write(&executable, b"MZ replacement with a different size")
            .expect("replace executable fixture");
        assert!(
            validate_portable_locator(&locator).is_err(),
            "replaced file must not reuse an old discovery token"
        );
        std::fs::remove_dir_all(&temporary_root).expect("remove temporary portable root");
    }

    #[test]
    fn registered_executable_values_parse_quoted_and_unquoted_paths_without_forwarding_arguments() {
        assert_eq!(
            registered_executable_candidates(r#""C:\Program Files\Steam\steam.exe" --unsafe"#),
            vec![r"C:\Program Files\Steam\steam.exe"]
        );
        assert_eq!(
            registered_executable_candidates(r"C:\Program Files\Steam\steam.exe --unsafe"),
            vec![
                r"C:\Program Files\Steam\steam.exe --unsafe",
                r"C:\Program Files\Steam\steam.exe",
                r"C:\Program",
            ]
        );
        assert!(registered_executable_candidates(r"%LOCALAPPDATA%\Steam\steam.exe").is_empty());
        assert_eq!(
            registered_executable_candidates("steam.exe"),
            vec!["steam.exe"]
        );
    }
}
