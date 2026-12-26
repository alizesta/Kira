//! Bounded, read-only introspection of AOne's own source checkout.
//! This deliberately exposes no arbitrary filesystem, write, process, or shell capability.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use aone_chat::gateway::{ToolCall, ToolSpec};
use aone_chat::tools::{ToolPort, ToolResult};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_READ_LINES: usize = 300;
const MAX_OUTPUT_BYTES: usize = 48 * 1024;
const MAX_SEARCH_FILES: usize = 1_500;
const MAX_SEARCH_BYTES: u64 = 32 * 1024 * 1024;
const MAX_SEARCH_RESULTS: usize = 30;
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "json", "toml", "md", "css", "html", "yml",
    "yaml", "ps1", "bat", "sh", "sql", "xml", "txt",
];
const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    ".next",
    ".turbo",
    "coverage",
    "vendor",
    ".venv",
    "__pycache__",
    "assets",
];

pub struct SelfInspectionTools {
    root: Option<PathBuf>,
}

impl SelfInspectionTools {
    pub fn new() -> Self {
        Self {
            root: discover_source_root(),
        }
    }

    #[cfg(test)]
    fn from_root(root: PathBuf) -> Self {
        Self {
            root: root.canonicalize().ok(),
        }
    }
}

impl Default for SelfInspectionTools {
    fn default() -> Self {
        Self::new()
    }
}

struct SelfInspectionPort {
    root: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
}

impl ToolFactory for SelfInspectionTools {
    fn open(&self, ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
        if ctx.character != "kira" || !source_inspection_requested(&ctx.user_text) {
            return None;
        }
        Some(Box::new(SelfInspectionPort {
            root: self.root.clone(),
            cancel: Arc::clone(&ctx.cancel),
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if ctx.character != "kira" || !source_inspection_requested(&ctx.user_text) {
            return None;
        }
        Some(
            "KIRA SOURCE INTROSPECTION (strictly read-only): Use aone_source_search to find relevant              source locations and aone_source_read to inspect bounded file ranges. These tools can              access only the discovered AOne source checkout, never user projects or arbitrary paths.              They cannot write files, execute commands, compile, or run tests. Use the existing              aone_*_logs and diagnostics tools for runtime logs. If the source checkout is unavailable,              say so explicitly; do not infer that source files were inspected."
                .to_owned(),
        )
    }
}

impl ToolPort for SelfInspectionPort {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: "aone_source_read".to_owned(),
                description: "Read a bounded range from a text file in AOne's own source checkout. Read-only; no absolute paths or parent traversal.".to_owned(),
                schema: json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "minLength": 1, "maxLength": 512},
                        "start_line": {"type": "integer", "minimum": 1},
                        "end_line": {"type": "integer", "minimum": 1}
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }),
            },
            ToolSpec {
                name: "aone_source_search".to_owned(),
                description: "Search bounded text source files in AOne's own checkout. Read-only and restricted to the repository; results include relative paths and line numbers.".to_owned(),
                schema: json!({
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "minLength": 1, "maxLength": 128},
                        "path_prefix": {"type": "string", "maxLength": 256},
                        "max_results": {"type": "integer", "minimum": 1, "maximum": 30}
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }),
            },
        ]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
            return error("cancelled");
        }
        let Some(root) = self.root.as_deref() else {
            return error("AOne source checkout is unavailable on this installation.");
        };
        match call.name.as_str() {
            "aone_source_read" => read_source(root, &call.arguments, cancel, &self.cancel),
            "aone_source_search" => search_source(root, &call.arguments, cancel, &self.cancel),
            _ => error("unknown self-inspection tool"),
        }
    }
}

fn error(message: &str) -> ToolResult {
    ToolResult {
        text: message.to_owned(),
        is_error: true,
    }
}

fn discover_source_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(value) = std::env::var_os("KIRA_SOURCE_ROOT") {
        candidates.push(PathBuf::from(value));
    }
    if let Ok(current) = std::env::current_dir() {
        candidates.push(current);
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            candidates.push(parent.to_path_buf());
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    for candidate in candidates {
        let mut current = Some(candidate.as_path());
        while let Some(path) = current {
            if is_aone_source_root(path) {
                return path.canonicalize().ok();
            }
            current = path.parent();
        }
    }
    None
}

fn is_aone_source_root(path: &Path) -> bool {
    path.join("AGENTS.md").is_file()
        && path.join("PROJECT_TRACKER.md").is_file()
        && path.join("rust").join("Cargo.toml").is_file()
        && path
            .join("rust")
            .join("aone_host")
            .join("Cargo.toml")
            .is_file()
        && path.join("ui").join("package.json").is_file()
}

fn source_inspection_requested(text: &str) -> bool {
    let normalized = text.to_lowercase();
    let self_reference = [
        "kira",
        "aone",
        "ای\u{200c}وان",
        "ای وان",
        "yourself",
        "your own",
        "خودت",
        "خودتو",
        "خودت رو",
        "کیرا",
    ]
    .iter()
    .any(|term| normalized.contains(term));
    let source_reference = [
        "source",
        "code",
        "implementation",
        "architecture",
        "file",
        "files",
        "inspect",
        "review",
        "check",
        "diagnose",
        "debug",
        "error",
        "bug",
        "issue",
        "diagnostic",
        "crash",
        "freeze",
        "hang",
        "slow",
        "latency",
        "failure",
        "trace",
        "stack",
        "log",
        "سورس",
        "کد",
        "پیاده سازی",
        "پیاده‌سازی",
        "معماری",
        "فایل",
        "فایل‌ها",
        "ساختار",
        "بررسی",
        "چک",
        "بازبینی",
        "عیب‌یابی",
        "تشخیص",
        "تحلیل",
        "خطا",
        "باگ",
        "ایراد",
        "مشکل",
        "کرش",
        "فریز",
        "هنگ",
        "کندی",
        "تاخیر",
        "تأخیر",
        "خرابی",
        "علت",
        "لاگ",
    ]
    .iter()
    .any(|term| normalized.contains(term));
    self_reference && source_reference
}

fn safe_source_relative(path: &Path) -> bool {
    const BLOCKED_DIRS: &[&str] = &[
        ".git",
        "target",
        "node_modules",
        "dist",
        "build",
        ".next",
        ".turbo",
        "coverage",
        "vendor",
        ".venv",
        "__pycache__",
        "secrets",
        "credentials",
        "profiles",
        "characters",
        "diagnostics",
        "logs",
        "data",
        "cache",
        "keys",
        "private",
        "artifacts",
    ];
    let components = path
        .components()
        .filter_map(|component| component.as_os_str().to_str());
    for component in components {
        let lower = component.to_ascii_lowercase();
        if BLOCKED_DIRS.contains(&lower.as_str()) {
            return false;
        }
        if lower.starts_with(".env")
            || lower == "credentials.json"
            || lower == "secrets.json"
            || lower == "api_key.json"
            || lower == "token.json"
            || lower == "passwords.json"
            || lower.ends_with(".pem")
            || lower.ends_with(".pfx")
            || lower.ends_with(".p12")
            || lower.ends_with(".key")
        {
            return false;
        }
    }
    true
}

fn safe_relative_path(value: &str) -> Result<PathBuf, &'static str> {
    let raw = value.trim();
    if raw.is_empty() {
        return Err("path must not be empty");
    }
    let path = Path::new(raw);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("path must stay inside AOne's source checkout");
    }
    Ok(path.to_path_buf())
}

fn resolve_file(root: &Path, relative: &str) -> Result<PathBuf, &'static str> {
    let path = root.join(safe_relative_path(relative)?);
    let canonical = path
        .canonicalize()
        .map_err(|_| "source file was not found")?;
    if !canonical.starts_with(root) || !canonical.is_file() {
        return Err("source path is outside the allowed checkout or is not a file");
    }
    let relative = canonical
        .strip_prefix(root)
        .map_err(|_| "source path is outside the allowed checkout")?;
    if !safe_source_relative(relative) {
        return Err("source path is excluded from read-only introspection");
    }
    if !is_text_source(&canonical) {
        return Err("only recognized text source files can be read");
    }
    let metadata = canonical
        .metadata()
        .map_err(|_| "source file metadata is unavailable")?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err("source file exceeds the bounded read limit");
    }
    Ok(canonical)
}

fn is_text_source(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SOURCE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn read_source(
    root: &Path,
    args: &Value,
    cancel: &AtomicBool,
    inner_cancel: &AtomicBool,
) -> ToolResult {
    let Some(relative) = args.get("path").and_then(Value::as_str) else {
        return error("path must be a string");
    };
    let path = match resolve_file(root, relative) {
        Ok(path) => path,
        Err(reason) => return error(reason),
    };
    if cancel.load(Ordering::Acquire) || inner_cancel.load(Ordering::Acquire) {
        return error("cancelled");
    }
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(_) => return error("source file is not valid readable UTF-8 text"),
    };
    let start = args
        .get("start_line")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    let end = args
        .get("end_line")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or_else(|| start.saturating_add(MAX_READ_LINES - 1));
    if end < start {
        return error("end_line must be greater than or equal to start_line");
    }
    if end.saturating_sub(start).saturating_add(1) > MAX_READ_LINES {
        return error("a single read is limited to 300 lines");
    }
    let lines: Vec<&str> = content.lines().collect();
    if start > lines.len().max(1) {
        return error("start_line is beyond the end of the file");
    }
    let mut output = String::new();
    let mut truncated = false;
    for (index, line) in lines
        .iter()
        .enumerate()
        .skip(start - 1)
        .take(end - start + 1)
    {
        let record = format!("{}: {}\n", index + 1, line);
        if output.len().saturating_add(record.len()) > MAX_OUTPUT_BYTES {
            truncated = true;
            break;
        }
        output.push_str(&record);
    }
    let relative_path = path.strip_prefix(root).unwrap_or(&path).to_string_lossy();
    ToolResult {
        text: json!({
            "path": relative_path,
            "start_line": start,
            "end_line": (start + output.lines().count().saturating_sub(1)).max(start),
            "truncated": truncated,
            "content": output
        })
        .to_string(),
        is_error: false,
    }
}

fn search_source(
    root: &Path,
    args: &Value,
    cancel: &AtomicBool,
    inner_cancel: &AtomicBool,
) -> ToolResult {
    let Some(query) = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return error("query must be a non-empty string");
    };
    if query.len() > 128 {
        return error("query is too long");
    }
    let max_results = args
        .get("max_results")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, MAX_SEARCH_RESULTS as u64) as usize;
    let start_dir = if let Some(prefix) = args.get("path_prefix").and_then(Value::as_str) {
        let relative = match safe_relative_path(prefix) {
            Ok(path) => path,
            Err(reason) => return error(reason),
        };
        match root.join(relative).canonicalize() {
            Ok(path)
                if path.starts_with(root)
                    && path.is_dir()
                    && safe_source_relative(path.strip_prefix(root).unwrap_or(&path)) =>
            {
                path
            }
            _ => {
                return error(
                    "path_prefix is not an allowed directory inside AOne's source checkout",
                )
            }
        }
    } else {
        root.to_path_buf()
    };

    let query = query.to_lowercase();
    let mut state = SearchState {
        visited_files: 0,
        scanned_bytes: 0,
        truncated: false,
        matches: Vec::new(),
    };
    walk_source(
        &start_dir,
        root,
        &query,
        max_results,
        cancel,
        inner_cancel,
        &mut state,
    );
    ToolResult {
        text: json!({
            "query": query,
            "matches": state.matches,
            "files_scanned": state.visited_files,
            "truncated": state.truncated,
            "read_only": true
        })
        .to_string(),
        is_error: false,
    }
}

struct SearchState {
    visited_files: usize,
    scanned_bytes: u64,
    truncated: bool,
    matches: Vec<Value>,
}

fn walk_source(
    directory: &Path,
    root: &Path,
    query: &str,
    max_results: usize,
    cancel: &AtomicBool,
    inner_cancel: &AtomicBool,
    state: &mut SearchState,
) {
    if state.matches.len() >= max_results
        || state.visited_files >= MAX_SEARCH_FILES
        || state.scanned_bytes >= MAX_SEARCH_BYTES
        || cancel.load(Ordering::Acquire)
        || inner_cancel.load(Ordering::Acquire)
    {
        state.truncated = true;
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        if state.matches.len() >= max_results
            || state.visited_files >= MAX_SEARCH_FILES
            || state.scanned_bytes >= MAX_SEARCH_BYTES
            || cancel.load(Ordering::Acquire)
            || inner_cancel.load(Ordering::Acquire)
        {
            state.truncated = true;
            break;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path);
        if !safe_source_relative(relative) {
            continue;
        }
        if kind.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_ref()) {
                continue;
            }
            walk_source(&path, root, query, max_results, cancel, inner_cancel, state);
            continue;
        }
        if !kind.is_file() || !is_text_source(&path) {
            continue;
        }
        state.visited_files += 1;
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        state.scanned_bytes = state.scanned_bytes.saturating_add(metadata.len());
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        for (line_no, line) in content.lines().enumerate() {
            if line.to_lowercase().contains(query) {
                state.matches.push(json!({
                    "path": relative,
                    "line": line_no + 1,
                    "snippet": line.chars().take(240).collect::<String>()
                }));
                if state.matches.len() >= max_results {
                    state.truncated = true;
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_tools::ToolContext;
    use std::sync::atomic::AtomicBool;

    fn port(root: &Path) -> SelfInspectionPort {
        SelfInspectionPort {
            root: Some(root.canonicalize().expect("canonical root")),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn source_read_is_bounded_and_rejects_parent_traversal() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::write(temp.path().join("lib.rs"), "first\nsecond\nthird\n").expect("write");
        let port = port(temp.path());
        let result = port.execute(
            &ToolCall {
                id: "read".into(),
                name: "aone_source_read".into(),
                arguments: json!({"path":"lib.rs","start_line":2,"end_line":3}),
            },
            &AtomicBool::new(false),
        );
        assert!(!result.is_error);
        assert!(result.text.contains("2: second"));
        assert!(result.text.contains("3: third"));

        let escaped = port.execute(
            &ToolCall {
                id: "escape".into(),
                name: "aone_source_read".into(),
                arguments: json!({"path":"../outside.rs"}),
            },
            &AtomicBool::new(false),
        );
        assert!(escaped.is_error);
    }

    #[test]
    fn source_search_is_bounded_and_returns_relative_locations() {
        let temp = tempfile::tempdir().expect("tempdir");
        fs::write(temp.path().join("bootstrap.rs"), "fn bootstrap() {}\n").expect("write");
        let port = port(temp.path());
        let result = port.execute(
            &ToolCall {
                id: "search".into(),
                name: "aone_source_search".into(),
                arguments: json!({"query":"bootstrap","max_results":5}),
            },
            &AtomicBool::new(false),
        );
        assert!(!result.is_error);
        assert!(result.text.contains("bootstrap.rs"));
        assert!(result.text.contains("\"line\":1"));
        assert!(result.text.contains("\"read_only\":true"));
    }

    #[test]
    fn source_intent_detector_covers_aone_self_diagnostics_only() {
        assert!(source_inspection_requested(
            "AOne keeps crashing; inspect your own source and logs"
        ));
        assert!(source_inspection_requested(
            "کیرا چرا خطا میده؟ لاگ‌ها رو بررسی کن"
        ));
        assert!(source_inspection_requested("خودت رو از نظر معماری چک کن"));
        assert!(!source_inspection_requested(
            "Write a Rust program that sorts numbers"
        ));
        assert!(!source_inspection_requested("Hello, how are you?"));
    }

    #[test]
    fn only_read_and_search_tools_are_exposed() {
        let factory = SelfInspectionTools::from_root(std::env::current_dir().expect("cwd"));
        let context = ToolContext::new(
            "kira".into(),
            "session".into(),
            "run".into(),
            "inspect AOne source code".into(),
            Arc::new(AtomicBool::new(false)),
        );
        let exposed = factory
            .open(context, Arc::new(|_| false))
            .expect("AOne source request")
            .specs();
        let names = exposed
            .into_iter()
            .map(|spec| spec.name)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["aone_source_read", "aone_source_search"]);

        let other_character = ToolContext::new(
            "ren".into(),
            "session".into(),
            "run".into(),
            "inspect AOne source code".into(),
            Arc::new(AtomicBool::new(false)),
        );
        assert!(factory.open(other_character, Arc::new(|_| false)).is_none());

        let unrelated_request = ToolContext::new(
            "kira".into(),
            "session".into(),
            "run".into(),
            "hello, how are you?".into(),
            Arc::new(AtomicBool::new(false)),
        );
        assert!(factory
            .open(unrelated_request, Arc::new(|_| false))
            .is_none());
    }
}
