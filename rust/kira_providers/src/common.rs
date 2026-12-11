use kira_chat::context::Message;
use kira_chat::gateway::ToolCall;
use kira_chat::retry::ProviderError;
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};

/// Never includes response bodies or URLs (they can echo keys or prompts).
pub fn map_status(code: u16) -> ProviderError {
    match code {
        401 | 403 => ProviderError::new("auth", "provider rejected the credentials", false),
        404 => ProviderError::new(
            "model_not_found",
            "provider does not know this model",
            false,
        ),
        408 | 504 => ProviderError::new("timeout", "provider timed out", true),
        429 => ProviderError::new("quota", "provider quota or rate limit reached", true),
        400..=499 => ProviderError::new("bad_request", "provider refused the request", false),
        _ => ProviderError::new("server_error", "provider failed", true),
    }
}

pub fn map_error(e: ureq::Error) -> ProviderError {
    match e {
        ureq::Error::Status(code, _) => map_status(code),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Io if t.to_string().to_lowercase().contains("timed out") => {
                ProviderError::new("timeout", "provider timed out", true)
            }
            _ => ProviderError::new("unavailable", "provider is not reachable", true),
        },
    }
}

/// Read line by line; stop quietly as soon as the turn is cancelled.
pub fn for_each_line(
    reader: impl BufRead,
    cancel: &AtomicBool,
    mut f: impl FnMut(&str) -> Result<bool, ProviderError>,
) -> Result<(), ProviderError> {
    for line in reader.lines() {
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let line = line.map_err(|_| {
            ProviderError::new("stream_broken", "provider stream was interrupted", true)
        })?;
        if line.trim().is_empty() {
            continue;
        }
        if f(&line)? {
            break;
        }
    }
    Ok(())
}

pub fn role_for(role: &str, assistant: &'static str) -> &'static str {
    match role {
        "assistant" => assistant,
        "system" => "system",
        _ => "user",
    }
}

pub fn non_empty(messages: &[Message]) -> impl Iterator<Item = &Message> {
    messages.iter().filter(|m| !m.content.trim().is_empty())
}

const MAX_IMAGES: usize = 8;
const MAX_IMAGE_B64: usize = 20 * 1024 * 1024;

/// One inline image. Message images that are not `data:image/*;base64,` URLs (plain attachment
/// names) carry no pixels and are skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePart {
    pub mime: String,
    pub data: String,
}

impl ImagePart {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}

pub fn image_parts(m: &Message) -> Vec<ImagePart> {
    m.images
        .iter()
        .filter_map(|s| {
            let rest = s.strip_prefix("data:")?;
            let (head, data) = rest.split_once(',')?;
            let mime = head.strip_suffix(";base64")?;
            let ok = mime.starts_with("image/")
                && !mime.contains(|c: char| c.is_whitespace() || c == ';')
                && !data.is_empty()
                && data.len() <= MAX_IMAGE_B64
                && data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            ok.then(|| ImagePart {
                mime: mime.to_string(),
                data: data.to_string(),
            })
        })
        .take(MAX_IMAGES)
        .collect()
}

/// Collects streamed tool-call fragments (keyed by the provider's index) into finished calls.
#[derive(Default)]
pub struct ToolAcc {
    slots: Vec<(usize, String, String, String)>,
}

impl ToolAcc {
    pub fn push(&mut self, index: usize, id: Option<&str>, name: Option<&str>, args: &str) {
        let pos = match self.slots.iter().position(|s| s.0 == index) {
            Some(p) => p,
            None => {
                self.slots
                    .push((index, String::new(), String::new(), String::new()));
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[pos];
        if let Some(id) = id.filter(|i| !i.is_empty()) {
            slot.1 = id.to_string();
        }
        if let Some(n) = name.filter(|n| !n.is_empty()) {
            slot.2 = n.to_string();
        }
        slot.3.push_str(args);
    }

    pub fn finish(self) -> Result<Vec<ToolCall>, ProviderError> {
        self.slots
            .into_iter()
            .filter(|s| !s.2.is_empty())
            .map(|(i, id, name, args)| {
                let arguments = if args.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&args).map_err(|_| {
                        ProviderError::new(
                            "bad_response",
                            "provider sent unreadable tool arguments",
                            true,
                        )
                    })?
                };
                let id = if id.is_empty() {
                    format!("call_{i}")
                } else {
                    id
                };
                Ok(ToolCall {
                    id,
                    name,
                    arguments,
                })
            })
            .collect()
    }
}
