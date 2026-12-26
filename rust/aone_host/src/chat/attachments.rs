//! Turn attachment limits, checks, and the persisted attachment ledger.
#[allow(unused_imports)]
use super::*;

pub(super) const MAX_ATTACHMENTS_PER_TURN: usize = 5;
pub(super) const MAX_IMAGES_PER_TURN: usize = 5;
pub(super) const MAX_IMAGE_B64: usize = 5 * 1024 * 1024;
pub(super) const MAX_TURN_IMAGE_B64: usize = 5 * 1024 * 1024;
pub(super) const MAX_FILE_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_TURN_FILE_TEXT_BYTES: usize = 3 * 1024 * 1024;
pub(super) const MAX_ATTACHMENT_JSON_BYTES: usize = 5 * 1024 * 1024 - 4 * 1024;
pub(super) const MAX_ATTACHMENT_NAME_BYTES: usize = 255;
pub(super) const SUPPORTED_TEXT_EXTENSIONS: &[&str] = &[
    ".txt",
    ".md",
    ".rst",
    ".json",
    ".jsonl",
    ".csv",
    ".tsv",
    ".log",
    ".py",
    ".pyi",
    ".js",
    ".jsx",
    ".ts",
    ".tsx",
    ".html",
    ".htm",
    ".css",
    ".scss",
    ".xml",
    ".yaml",
    ".yml",
    ".toml",
    ".ini",
    ".cfg",
    ".conf",
    ".bat",
    ".cmd",
    ".ps1",
    ".sh",
    ".sql",
    ".java",
    ".kt",
    ".kts",
    ".c",
    ".h",
    ".cpp",
    ".hpp",
    ".cs",
    ".go",
    ".rs",
    ".php",
    ".rb",
    ".swift",
    ".dart",
    ".vue",
    ".svelte",
    ".gradle",
    ".properties",
];
pub(super) const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &[".png", ".jpg", ".jpeg", ".gif", ".webp"];

/// Mime type from the decoded bytes' magic number; only these four are ever sent to a provider.
pub(super) fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub(super) fn checked_attachment_name(value: &str) -> Result<String, IpcError> {
    let name = value.trim();
    if name.is_empty()
        || name.len() > MAX_ATTACHMENT_NAME_BYTES
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(bad("Invalid attachment filename"));
    }
    Ok(name.to_owned())
}

pub(super) fn checked_text_mime(a: &Value) -> Result<String, IpcError> {
    let raw = a
        .get("mime")
        .and_then(Value::as_str)
        .unwrap_or("text/plain")
        .trim();
    if raw.len() > 128 || raw.chars().any(char::is_control) {
        return Err(bad("Invalid text attachment MIME type"));
    }
    let mime = raw
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let extension = a
        .get("name")
        .and_then(Value::as_str)
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| format!(".{}", extension.to_ascii_lowercase()));
    let typescript_transport_mime = mime == "video/mp2t" && extension.as_deref() == Some(".ts");
    if mime.is_empty()
        || mime.starts_with("image/")
        || mime.starts_with("audio/")
        || (mime.starts_with("video/") && !typescript_transport_mime)
        || matches!(
            mime.as_str(),
            "application/pdf"
                | "application/zip"
                | "application/x-7z-compressed"
                | "application/x-rar-compressed"
                | "application/x-msdownload"
                | "application/x-executable"
                | "application/vnd.microsoft.portable-executable"
        )
    {
        return Err(bad("Attachment MIME type is not a supported text format"));
    }
    Ok(mime)
}

pub(super) fn checked_file_text(
    a: &Value,
    total_bytes: &mut usize,
) -> Result<AttachedFile, IpcError> {
    let name = checked_attachment_name(a.get("name").and_then(Value::as_str).unwrap_or_default())?;
    let _mime = checked_text_mime(a)?;
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| format!(".{}", extension.to_ascii_lowercase()))
        .ok_or_else(|| bad("Unsupported text attachment type"))?;
    if !SUPPORTED_TEXT_EXTENSIONS.contains(&extension.as_str()) {
        return Err(bad("Unsupported text attachment type"));
    }
    let text = a
        .get("text")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("Text attachment content is missing"))?;
    if text.is_empty() {
        return Err(bad("Empty text attachments are not supported"));
    }
    if text
        .chars()
        .any(|ch| ch == '\0' || (ch.is_control() && !matches!(ch, '\n' | '\r' | '\t' | '\u{000C}')))
    {
        return Err(bad("Text attachment contains binary control characters"));
    }
    let bytes = text.len();
    if bytes > MAX_FILE_TEXT_BYTES {
        return Err(bad("Attached text file exceeds the 2 MiB per-file limit"));
    }
    *total_bytes = total_bytes
        .checked_add(bytes)
        .ok_or_else(|| bad("Attachment size overflow"))?;
    if *total_bytes > MAX_TURN_FILE_TEXT_BYTES {
        return Err(bad(
            "Combined attached text exceeds the 3 MiB per-message limit",
        ));
    }
    Ok(AttachedFile {
        name,
        text: text.to_owned(),
        truncated: false,
    })
}

/// Validate an attachment's base64 and return the inline `data:` URI for the provider.
/// The mime comes from the bytes, never from the client's claim.
pub fn image_data_uri(b64: &str) -> Result<String, &'static str> {
    let raw = match b64.strip_prefix("data:") {
        Some(rest) => rest
            .split_once(";base64,")
            .map(|(_, d)| d)
            .ok_or("Invalid image data")?,
        None => b64,
    };
    if raw.is_empty() || raw.len() > MAX_IMAGE_B64 {
        return Err("Image is too large");
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .map_err(|_| "Invalid image data")?;
    let mime = sniff_image_mime(&bytes).ok_or("Unsupported image type")?;
    Ok(format!("data:{mime};base64,{raw}"))
}

pub(super) const MAX_KEPT_TURNS: usize = 64;
pub(super) const MAX_KEPT_BYTES: usize = 8 * 1024 * 1024;

impl ChatService {
    /// Keep turn attachments in `path` across restarts. Loads what is there; a damaged file is ignored.
    pub fn with_attachment_file(&self, path: std::path::PathBuf) {
        let within_limit = std::fs::metadata(&path)
            .map(|metadata| metadata.len() <= MAX_KEPT_BYTES as u64)
            .unwrap_or(false);
        if within_limit {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&text) {
                    let mut keep = lock(&self.turn_attachments);
                    for row in rows.iter().take(MAX_KEPT_TURNS) {
                        let field =
                            |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
                        if let (
                            Some(turn),
                            Some(character),
                            Some(session),
                            Some(Value::Array(attachments)),
                        ) = (
                            field("turn_id"),
                            field("character_id"),
                            field("session_id"),
                            row.get("attachments"),
                        ) {
                            let _ = session; // Sessions do not survive restart; match reloaded turns by character.
                            keep.push_back((turn, character, String::new(), attachments.clone()));
                        }
                    }
                }
            }
        }
        *lock(&self.attachments_file) = Some(path);
    }

    pub(super) fn persist_attachments(&self, keep: &mut VecDeque<TurnAttachments>) {
        let Some(path) = lock(&self.attachments_file).clone() else {
            return;
        };
        let render = |k: &VecDeque<TurnAttachments>| {
            Value::Array(
                k.iter()
                    .map(|(t, c, s, a)| {
                        json!({"turn_id": t, "character_id": c, "session_id": s, "attachments": a})
                    })
                    .collect(),
            )
            .to_string()
        };
        let mut text = render(keep);
        while text.len() > MAX_KEPT_BYTES && keep.len() > 1 {
            keep.pop_front();
            text = render(keep);
        }
        if text.len() > MAX_KEPT_BYTES {
            return;
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub(super) fn commit_turn_attachments(&self, job: &Job, turn_id: &str) {
        let character = job.scope.character.as_str();
        let session = job.scope.session.as_str();
        let mut keep = lock(&self.turn_attachments);
        let before = keep.len();
        if let Some(replaced) = &job.replaces {
            keep.retain(|(turn, owner, owner_session, _)| {
                !(turn == replaced
                    && owner == character
                    && (owner_session == session || owner_session.is_empty()))
            });
        }
        keep.retain(|(turn, owner, owner_session, _)| {
            !(turn == turn_id
                && owner == character
                && (owner_session == session || owner_session.is_empty()))
        });
        // Ordinary turns change nothing; do not rewrite megabytes of kept images after each one.
        let unchanged = keep.len() == before && job.attachments.is_empty();
        if !job.attachments.is_empty() {
            keep.push_back((
                turn_id.to_owned(),
                character.to_owned(),
                session.to_owned(),
                job.attachments.clone(),
            ));
        }
        while keep.len() > MAX_KEPT_TURNS {
            keep.pop_front();
        }
        if !unchanged {
            self.persist_attachments(&mut keep);
        }
    }

    /// Attachments of one turn of this session, or empty when none were kept.
    pub fn turn_attachments(&self, r: &CommandRequest) -> Result<Value, IpcError> {
        let get = |k: &str| r.payload.get(k).and_then(Value::as_str).unwrap_or_default();
        let (character, session, turn) = (get("character_id"), get("session_id"), get("turn_id"));
        let found = lock(&self.turn_attachments)
            .iter()
            .rev()
            .find(|(t, c, s, _)| t == turn && c == character && (s == session || s.is_empty()))
            .map(|(_, _, _, a)| a.clone())
            .unwrap_or_default();
        Ok(json!({"attachments": found}))
    }
}
