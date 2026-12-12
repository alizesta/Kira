//! Path arguments are checked by the one Harness path policy before any backend sees them.
use kira_harness_core::path_policy::{blocked, inside};

/// Lexically resolve `raw` against `workspace` and apply the Harness policy:
/// no NUL, no escape from the workspace, no blocked system root, no sensitive folder or name.
pub fn check(workspace: Option<&str>, raw: &str, blocked_roots: &[String]) -> Result<String, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("path is empty or contains NUL".into());
    }
    let unified = raw.replace('\\', "/");
    let absolute = unified.starts_with('/') || unified.chars().nth(1) == Some(':');
    let base = workspace.map(|w| w.replace('\\', "/"));
    let joined = match (&base, absolute) {
        (_, true) => unified,
        (Some(b), false) => format!("{}/{}", b.trim_end_matches('/'), unified),
        (None, false) => return Err("relative path without a workspace".into()),
    };
    let mut out: Vec<&str> = Vec::new();
    let mut anchor = 0usize;
    for (i, part) in joined.split('/').enumerate() {
        match part {
            "" | "." if i > 0 => {}
            ".." => {
                if out.len() <= anchor {
                    return Err("path escapes its root".into());
                }
                out.pop();
            }
            p => {
                out.push(p);
                if i == 0 {
                    anchor = 1;
                }
            }
        }
    }
    let resolved = out.join("/");
    let resolved = if joined.starts_with('/') && !resolved.starts_with('/') {
        format!("/{resolved}")
    } else {
        resolved
    };
    if let Some(root) = base.as_deref() {
        if !inside(&resolved, root) {
            return Err("path is outside the workspace".into());
        }
    }
    if let Some(why) = blocked(&resolved, base.as_deref(), blocked_roots) {
        return Err(format!("path is blocked: {why:?}"));
    }
    Ok(resolved)
}
