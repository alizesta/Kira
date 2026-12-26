//! Fail-closed window privacy: unknown identity is denied; blocklist hits need an explicit
//! allowlist exception of the same rule kind.
use std::collections::HashSet;

const EXE: &[&str] = &[
    "1password.exe",
    "bitwarden.exe",
    "keepass.exe",
    "keepassxc.exe",
    "lastpass.exe",
    "dashlane.exe",
    "keeperpasswordmanager.exe",
    "revolut.exe",
    "monzo.exe",
    "wise.exe",
    "chase.exe",
    "bankofamerica.exe",
    "citibank.exe",
    "wellsfargo.exe",
    "capitalone.exe",
    "ally.exe",
    "barclays.exe",
    "hsbc.exe",
    "systemsettings.exe",
    "systemsettingsbroker.exe",
    "control.exe",
];
const TITLE: &[&str] = &[
    "*incognito*",
    "*inprivate*",
    "*private browsing*",
    "*private window*",
    "*windows settings*",
    "settings",
    "* - settings",
    "*bank of america*",
    "*chase online*",
    "*wells fargo online*",
    "*citibank online*",
    "*capital one*",
];
const PATH: &[&str] = &[
    "*\\microsoft\\windows\\immersivecontrolpanel\\*",
    "*\\windows\\system32\\control.exe",
];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RuleKind {
    Exe,
    Title,
    Path,
}

const KINDS: [RuleKind; 3] = [RuleKind::Exe, RuleKind::Title, RuleKind::Path];

#[derive(Clone, Debug, Default)]
pub struct WindowInfo {
    pub hwnd: u64,
    pub pid: u32,
    pub rect: Option<(i32, i32, i32, i32)>,
    pub exe: String,
    pub title: String,
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    Allowed,
    AllowedByException,
    Denied(String),
}

fn norm(s: &str) -> String {
    s.trim().replace('/', "\\").to_lowercase()
}

/// fnmatch-style `*` and `?` over chars.
pub fn glob(text: &str, pattern: &str) -> bool {
    let (t, p): (Vec<char>, Vec<char>) = (text.chars().collect(), pattern.chars().collect());
    let (mut ti, mut pi, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

pub struct WindowPolicy {
    block: [Vec<String>; 3],
    allow: [HashSet<String>; 3],
}

fn idx(k: RuleKind) -> usize {
    KINDS.iter().position(|x| *x == k).unwrap_or(0)
}

impl WindowPolicy {
    pub fn new(extra_block: &[(RuleKind, String)]) -> Self {
        let mut block: [Vec<String>; 3] = [
            EXE.iter().map(|s| norm(s)).collect(),
            TITLE.iter().map(|s| norm(s)).collect(),
            PATH.iter().map(|s| norm(s)).collect(),
        ];
        for (k, v) in extra_block {
            let v = norm(v);
            if !v.is_empty() && !block[idx(*k)].contains(&v) {
                block[idx(*k)].push(v);
            }
        }
        Self {
            block,
            allow: Default::default(),
        }
    }

    /// An explicit user exception; it only lifts a block hit of the same kind.
    pub fn allow(&mut self, kind: RuleKind, value: &str) -> bool {
        let v = norm(value);
        !v.is_empty() && self.allow[idx(kind)].insert(v)
    }

    pub fn evaluate(&self, w: Option<&WindowInfo>) -> Verdict {
        let deny = |s: &str| Verdict::Denied(s.into());
        let Some(w) = w else {
            return deny("foreground_window_unidentified");
        };
        if w.hwnd == 0 || w.pid == 0 || w.rect.is_none() {
            return deny("foreground_window_identity_incomplete");
        }
        let base = w.exe.rsplit(['/', '\\']).next().unwrap_or("");
        let ident = [norm(base), norm(&w.title), norm(&w.path)];
        let mut hit = false;
        for (i, k) in KINDS.iter().enumerate() {
            if ident[i].is_empty() || !self.block[i].iter().any(|p| glob(&ident[i], p)) {
                continue;
            }
            hit = true;
            if !self.allow[i].iter().any(|a| glob(&ident[i], a)) {
                return Verdict::Denied(format!("blocked_{}", format!("{k:?}").to_lowercase()));
            }
        }
        if hit {
            Verdict::AllowedByException
        } else {
            Verdict::Allowed
        }
    }
}
