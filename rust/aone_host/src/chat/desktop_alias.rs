//! Desktop app alias notes and resolution helpers for chat turns.
#[allow(unused_imports)]
use super::*;

pub(super) const DESKTOP_APP_ALIAS_NOTE_PREFIX: &str = "desktop-app-alias:v1:";
pub(super) const APP_RESOLUTION_MISS: &str = "no trusted installed application matched that name";
pub(super) const APP_RESOLUTION_GUIDANCE: &str = concat!(
    "The local fast path could not map the user's app label to an installed display name. ",
    "Interpret the original request in its language and use conversation context to identify the ordinary installed application display name. ",
    "When the target is clear, call desktop_open_app with that display name. Never ask for or pass an executable path, shell command or executable filename. ",
    "If the intended application is still genuinely ambiguous, ask one direct clarification instead of guessing."
);

pub(super) fn normalize_desktop_app_alias(input: &str) -> String {
    let mapped: String = input
        .chars()
        .map(|ch| match ch {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            '\u{200c}' | '\u{200d}' | '\u{200e}' | '\u{200f}' => ' ',
            other => other,
        })
        .flat_map(char::to_lowercase)
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn valid_desktop_app_alias(alias: &str) -> bool {
    let trimmed = alias.trim();
    let normalized = normalize_desktop_app_alias(trimmed);
    (2..=64).contains(&trimmed.chars().count())
        && !trimmed.chars().any(|ch| ch.is_control())
        && !trimmed
            .chars()
            .any(|ch| matches!(ch, '/' | '\\' | ':' | '|'))
        && !trimmed.contains("=>")
        && !matches!(
            normalized.as_str(),
            "app"
                | "application"
                | "program"
                | "the app"
                | "this app"
                | "that app"
                | "it"
                | "this"
                | "that"
                | "برنامه"
                | "نرم افزار"
                | "این برنامه"
                | "اون برنامه"
                | "همون برنامه"
        )
}

pub(super) fn valid_desktop_app_display_name(name: &str) -> bool {
    let trimmed = name.trim();
    (2..=80).contains(&trimmed.chars().count())
        && !trimmed.chars().any(|ch| ch.is_control())
        && !trimmed
            .chars()
            .any(|ch| matches!(ch, '/' | '\\' | ':' | '|'))
        && !trimmed.contains("=>")
}

pub(super) fn canonical_desktop_app_name(name: &str) -> Option<String> {
    if !valid_desktop_app_display_name(name) {
        return None;
    }
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "paint" | "mspaint" | "mspaint.exe" => "Paint".to_owned(),
        "notepad" | "notepad.exe" => "Notepad".to_owned(),
        "calculator" | "calc" | "calc.exe" => "Calculator".to_owned(),
        _ => name.trim().to_owned(),
    })
}

pub(super) fn parse_desktop_app_alias_note(value: &str) -> Option<(&str, &str)> {
    let payload = value.strip_prefix(DESKTOP_APP_ALIAS_NOTE_PREFIX)?;
    let (alias, canonical) = payload.split_once(" => ")?;
    let alias = alias.trim();
    let canonical = canonical.trim();
    (valid_desktop_app_alias(alias) && valid_desktop_app_display_name(canonical))
        .then_some((alias, canonical))
}

pub(super) fn is_desktop_app_resolution_miss(result: &str) -> bool {
    result.contains(APP_RESOLUTION_MISS)
}

pub(super) fn desktop_app_identity_key(name: &str) -> Option<String> {
    let canonical = canonical_desktop_app_name(name)?;
    let without_extension = canonical.strip_suffix(".exe").unwrap_or(&canonical);
    Some(normalize_desktop_app_alias(without_extension))
}

pub(super) fn desktop_app_title_matches(title: &str, expected: &str) -> bool {
    let Some(expected) = desktop_app_identity_key(expected) else {
        return false;
    };
    let normalized = normalize_desktop_app_alias(title);
    let padded_title = format!(" {normalized} ");
    let padded_expected = format!(" {expected} ");
    padded_title.contains(&padded_expected)
}

/// A launch is learnable only after a later, successful read-only observation proves the
/// same application identity is present. ShellExecute acceptance alone is not launch proof.
pub(super) fn successful_desktop_app_target(exchanges: &[ToolExchange]) -> Option<&str> {
    let mut launches = exchanges
        .iter()
        .enumerate()
        .filter(|(_, exchange)| exchange.call.name == "desktop_open_app");
    let (launch_index, launch) = launches.next()?;
    if launches.next().is_some() || launch.is_error {
        return None;
    }
    let requested = launch.call.arguments.get("app")?.as_str()?;
    let expected = desktop_app_identity_key(requested)?;

    let verified = exchanges.iter().skip(launch_index + 1).any(|exchange| {
        if exchange.is_error {
            return false;
        }
        match exchange.call.name.as_str() {
            "desktop_processes" => exchange.result.lines().skip(1).any(|line| {
                let mut fields = line.split('|');
                let _target = fields.next();
                let _pid = fields.next();
                fields
                    .next()
                    .and_then(desktop_app_identity_key)
                    .is_some_and(|observed| observed == expected)
            }),
            "desktop_windows" => exchange.result.lines().skip(1).any(|line| {
                let mut fields = line.split('|');
                let _target = fields.next();
                let _pid = fields.next();
                let _visible = fields.next();
                fields
                    .next()
                    .is_some_and(|title| desktop_app_title_matches(title, requested))
            }),
            _ => false,
        }
    });
    verified.then_some(requested)
}
