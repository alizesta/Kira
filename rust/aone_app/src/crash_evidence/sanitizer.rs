//! Evidence construction and the single privacy sanitizer (no payloads, paths or line contents).

#[allow(unused_imports)]
use super::*;

impl CrashEvidence {
    pub(super) fn from_panic(payload: &(dyn Any + Send), source_location_present: bool) -> Self {
        let payload_kind = if payload.is::<String>() || payload.is::<&str>() {
            PanicPayloadKind::String
        } else {
            PanicPayloadKind::NonString
        };
        let thread_name = thread::current()
            .name()
            .map(sanitize_thread_name)
            .unwrap_or_else(|| "unnamed".to_owned());
        Self {
            kind: CrashEvidenceKind::Panic,
            sequence: NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed),
            captured_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0),
            thread_name,
            process_name: None,
            worker_name: None,
            payload_kind,
            source_location_present,
            exit_code: None,
        }
    }

    pub(super) fn from_worker_exit(worker_name: &str, exit_code: Option<i32>) -> Self {
        Self::from_exit(CrashEvidenceKind::NativeWorkerExit, worker_name, exit_code)
    }

    pub(super) fn from_process_exit(process_name: &str, exit_code: Option<i32>) -> Self {
        Self::from_exit(CrashEvidenceKind::ChildProcessExit, process_name, exit_code)
    }

    pub(super) fn from_exit(kind: CrashEvidenceKind, name: &str, exit_code: Option<i32>) -> Self {
        Self {
            kind,
            sequence: NEXT_CRASH_ID.fetch_add(1, Ordering::Relaxed),
            captured_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_millis().min(u128::from(u64::MAX)) as u64)
                .unwrap_or(0),
            thread_name: thread::current().name()
                .map(sanitize_thread_name)
                .unwrap_or_else(|| "unnamed".to_owned()),
            process_name: if kind == CrashEvidenceKind::ChildProcessExit {
                Some(sanitize_thread_name(name))
            } else {
                None
            },
            worker_name: if kind == CrashEvidenceKind::NativeWorkerExit {
                Some(sanitize_thread_name(name))
            } else {
                None
            },
            payload_kind: PanicPayloadKind::None,
            source_location_present: false,
            exit_code,
        }
    }
}

pub(super) fn sanitize_thread_name(value: &str) -> String {
    let lower: String = value.chars().take(256).map(|character| character.to_ascii_lowercase()).collect();
    let normalized: String = value
        .chars()
        .take(256)
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let looks_like_path = value.contains('/') || value.contains('\\')
        || (value.as_bytes().len() >= 2
            && value.as_bytes()[0].is_ascii_alphabetic()
            && value.as_bytes()[1] == b':');
    let contains_credential_marker = [
        "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_",
        "xox", "aiza", "tvly-", "token", "secret", "password", "credential",
        "apikey", "api_key",
    ].iter().any(|marker| lower.contains(marker))
        || [
            "token", "secret", "password", "credential", "apikey", "privatekey",
            "accesstoken", "refreshtoken", "githubpat", "authorization", "bearer",
            "cookie", "signature", "jwt",
        ]
        .iter()
        .any(|marker| normalized.contains(marker));
    if looks_like_path || contains_credential_marker {
        return "worker".to_owned();
    }

    let sanitized: String = value.chars()
        .take(64)
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() { "worker".to_owned() } else { sanitized }
}

/// Decides whether a worker guard should emit crash evidence.
///
/// Normal managed shutdown (not unwinding and exit code 0/unknown) stays out of crash evidence;
/// unwinding workers or explicit non-zero exits are abnormal and reported with a concrete code.
pub fn abnormal_worker_exit(panicking: bool, exit_code: Option<i32>) -> Option<i32> {
    if panicking {
        Some(exit_code.filter(|code| *code != 0).unwrap_or(1))
    } else {
        exit_code.filter(|code| *code != 0)
    }
}

pub fn sanitize_crash_evidence(mut evidence: CrashEvidence) -> CrashEvidence {
    evidence.thread_name = sanitize_thread_name(&evidence.thread_name);
    evidence.process_name = evidence.process_name.map(|name| sanitize_thread_name(&name));
    evidence.worker_name = evidence.worker_name.map(|name| sanitize_thread_name(&name));

    match evidence.kind {
        CrashEvidenceKind::Panic => {
            evidence.process_name = None;
            evidence.worker_name = None;
            evidence.exit_code = None;
            if evidence.payload_kind == PanicPayloadKind::None {
                evidence.payload_kind = PanicPayloadKind::NonString;
            }
        }
        CrashEvidenceKind::NativeWorkerExit => {
            evidence.process_name = None;
            evidence.payload_kind = PanicPayloadKind::None;
            evidence.source_location_present = false;
        }
        CrashEvidenceKind::ChildProcessExit => {
            evidence.worker_name = None;
            evidence.payload_kind = PanicPayloadKind::None;
            evidence.source_location_present = false;
        }
    }
    evidence
}
