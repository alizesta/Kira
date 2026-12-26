//! Path policy decisions (HNS-027R). Pure functions over already-resolved paths: Python resolves symlinks,
//! Known Folders and environment variables; this module decides what may never be touched.
//! Sensitive-name rules mirror `kira/tools/access.py` (SENSITIVE_NAME_RX, SENSITIVE_DIR_NAMES), including its `$` quirk; `.git` is an additional repository-metadata deny rule.

const SENSITIVE_DIRS: [&str; 11] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".config",
    ".git",
    "appdata",
    "$recycle.bin",
    "system volume information",
];

const SECRET_SUFFIXES: [&str; 11] = [
    ".pem",
    ".key",
    ".pfx",
    ".p12",
    ".ppk",
    ".kdb",
    ".kdbx",
    ".keystore",
    ".jks",
    ".gpg",
    ".asc",
];

const SECRET_NAMES: [&str; 6] = [
    ".npmrc",
    ".netrc",
    ".git-credentials",
    "login data",
    "web data",
    "local state",
];

const SECRET_WORDS: [&str; 6] = [
    "password",
    "passwd",
    "credential",
    "secret",
    "wallet.dat",
    "\u{067e}\u{0633}\u{0648}\u{0631}\u{062f}",
];

/// Case-insensitive like Python's `re.I`: lowercase plus the equivalences `re` adds (dotless i, long s).
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            '\u{0131}' => 'i',
            '\u{017f}' => 's',
            other => other,
        })
        .collect()
}

/// Python's `\s`: Unicode whitespace plus the four ASCII separators 0x1c-0x1f.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `needle` appears in `hay`, optionally with one of `seps` between its two halves (`api[-_ ]?key`).
fn split_word(hay: &str, first: &str, second: &str) -> bool {
    hay.match_indices(first).any(|(at, _)| {
        let rest = &hay[at + first.len()..];
        rest.starts_with(second)
            || rest
                .strip_prefix(['-', '_', ' '])
                .is_some_and(|r| r.starts_with(second))
    })
}

/// Two words separated by any amount of whitespace (`رمز\s*عبور`).
fn spaced_words(hay: &str, first: &str, second: &str) -> bool {
    hay.match_indices(first).any(|(at, _)| {
        hay[at + first.len()..]
            .trim_start_matches(is_space)
            .starts_with(second)
    })
}

/// True when a single file or folder name looks like a secret.
pub fn sensitive_name(name: &str) -> bool {
    let folded = fold(name);
    // Python's `$` also matches before one trailing newline, so `x.pem\n` is still a key file.
    let end = folded.strip_suffix('\n').unwrap_or(&folded);
    if SECRET_SUFFIXES.iter().any(|s| end.ends_with(s)) || SECRET_NAMES.contains(&end) {
        return true;
    }
    if ["cookie", "cookies", "cookie.sqlite", "cookies.sqlite"].contains(&end) {
        return true;
    }
    if end == ".env"
        || end
            .strip_prefix(".env.")
            .is_some_and(|rest| !rest.contains('\n'))
    {
        return true;
    }
    if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
        .iter()
        .any(|p| folded.starts_with(p))
    {
        return true;
    }
    SECRET_WORDS.iter().any(|w| folded.contains(w))
        || split_word(&folded, "api", "key")
        || split_word(&folded, "private", "key")
        || split_word(&folded, "seed", "phrase")
        || split_word(&folded, "recovery", "code")
        || spaced_words(
            &folded,
            "\u{0631}\u{0645}\u{0632}",
            "\u{0639}\u{0628}\u{0648}\u{0631}",
        )
        || spaced_words(
            &folded,
            "\u{0631}\u{0645}\u{0632}",
            "\u{0648}\u{0631}\u{0648}\u{062f}",
        )
}

/// Path parts with the anchor first (`/`, `c:`), like `Path.parts` for already normalised paths.
fn parts(path: &str) -> Vec<&str> {
    let mut out = Vec::new();
    if path.starts_with('/') {
        out.push("/");
    }
    out.extend(path.split(['/', '\\']).filter(|p| !p.is_empty()));
    out
}

/// `os.path.commonpath([path, root]) == root` for normalised absolute paths.
pub fn inside(path: &str, root: &str) -> bool {
    let (p, r) = (parts(path), parts(root));
    !r.is_empty() && p.len() >= r.len() && p[..r.len()] == r[..]
}

/// The longest allowed root that contains `real`.
pub fn root_of<'a>(real: &str, roots: &'a [String]) -> Option<&'a str> {
    roots
        .iter()
        .filter(|r| inside(real, r))
        .max_by_key(|r| r.len())
        .map(String::as_str)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Inside AOne's own data, program, AppData, Windows or Program Files.
    SystemRoot,
    /// A folder such as `.ssh`; carries the part as it appears in the path.
    SensitiveDir(String),
    /// A name below the allowed root that looks like a secret.
    SensitiveName,
}

/// Why a resolved path must not be touched. Names above `root` are not judged.
pub fn blocked(real: &str, root: Option<&str>, blocked_roots: &[String]) -> Option<Blocked> {
    if blocked_roots.iter().any(|b| inside(real, b)) {
        return Some(Blocked::SystemRoot);
    }
    let all = parts(real);
    let skip = root.map_or(0, |r| parts(r).len());
    // Components above the owner-selected root are not judged: on Windows the standard
    // user temp directory lives under `AppData`, so a registered workspace there must not
    // be rejected because of an ancestor's name. The root itself and its descendants are.
    let judged_from = skip.saturating_sub(1);
    if let Some(part) = all
        .iter()
        .skip(judged_from)
        .find(|p| SENSITIVE_DIRS.contains(&fold(p).as_str()))
    {
        return Some(Blocked::SensitiveDir((*part).to_owned()));
    }
    all.iter()
        .skip(skip)
        .any(|p| sensitive_name(p))
        .then_some(Blocked::SensitiveName)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_names() {
        for name in [
            "id_rsa",
            "ID_ED25519.pub",
            ".ENV",
            ".env.local",
            "my.PEM",
            "x.kdbx",
            "Cookies",
            "login data",
            "My Passwords.txt",
            "API_KEY.txt",
            "api key",
            "apikey",
            "private-key.json",
            "seed phrase.txt",
            "recovery_code",
            "wallet.dat",
            "رمز عبور.txt",
            "رمزعبور",
            "رمز\u{1f}ورود",
            "پسورد جدید",
            "a.pem\n",
            ".env\n",
            "paſſword.txt",
        ] {
            assert!(sensitive_name(name), "{name:?} must be sensitive");
        }
        for name in [
            "notes.txt",
            "photo.jpg",
            "environment.md",
            ".envelope",
            "cookie.jar",
            "keyboard.txt",
            "id_rsa_fan",
            "رمان.txt",
        ] {
            // id_rsa_fan starts with id_rsa on purpose: the original pattern has no end anchor there.
            assert_eq!(sensitive_name(name), name == "id_rsa_fan", "{name:?}");
        }
        assert!(!sensitive_name(".env.x\ny"));
    }

    #[test]
    fn git_metadata_directory_is_blocked_as_a_sensitive_directory() {
        assert!(matches!(
            blocked("/work/project/.git/config", Some("/work/project"), &[]),
            Some(Blocked::SensitiveDir(name)) if name == ".git"
        ));
        assert!(matches!(
            blocked("/work/project/.git/hooks/pre-commit", Some("/work/project"), &[]),
            Some(Blocked::SensitiveDir(name)) if name == ".git"
        ));
        assert!(blocked("/work/project/src/main.rs", Some("/work/project"), &[]).is_none());
    }

    #[test]
    fn ancestors_above_the_allowed_root_are_not_judged() {
        let temp_root = "C:/Users/alice/AppData/Local/Temp/ws";
        assert_eq!(
            blocked(
                "C:/Users/alice/AppData/Local/Temp/ws/hello.txt",
                Some(temp_root),
                &[]
            ),
            None
        );
        // Inside a user root, AppData and other sensitive folders are still refused.
        assert_eq!(
            blocked(
                "C:/Users/alice/AppData/Local/Google/Chrome/User Data/x",
                Some("C:/Users/alice"),
                &[]
            ),
            Some(Blocked::SensitiveDir("AppData".into()))
        );
        // A sensitive workspace root itself stays refused.
        assert_eq!(
            blocked(
                "C:/Users/alice/AppData/Local/Temp/ws/hello.txt",
                Some("C:/Users/alice/AppData"),
                &[]
            ),
            Some(Blocked::SensitiveDir("AppData".into()))
        );
    }

    #[test]
    fn roots_and_blocking() {
        let roots = vec!["/home/u/docs".to_string(), "/home/u".to_string()];
        assert_eq!(root_of("/home/u/docs/a.txt", &roots), Some("/home/u/docs"));
        assert_eq!(root_of("/home/u2/a.txt", &roots), None);
        assert!(!inside("/home/user/a", "/home/u"));
        assert!(
            inside("c:\\users\\me\\docs\\a", "c:\\users\\me")
                && !inside("d:\\users\\me", "c:\\users\\me")
        );
        let sys = vec!["/home/u/.kira".to_string()];
        assert_eq!(
            blocked("/home/u/.kira/db", Some("/home/u"), &sys),
            Some(Blocked::SystemRoot)
        );
        assert_eq!(
            blocked("/home/u/.ssh/x", Some("/home/u"), &sys),
            Some(Blocked::SensitiveDir(".ssh".into()))
        );
        assert_eq!(
            blocked("/home/u/docs/secrets/a.txt", Some("/home/u/docs"), &sys),
            Some(Blocked::SensitiveName)
        );
        // a secret-looking folder ABOVE the allowed root is not judged
        assert_eq!(
            blocked("/home/secret/docs/a.txt", Some("/home/secret/docs"), &sys),
            None
        );
        assert_eq!(
            blocked("/home/u/docs/a.txt", Some("/home/u/docs"), &sys),
            None
        );
    }
}
