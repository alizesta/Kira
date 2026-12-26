//! Typed capability declarations. Nothing runs unless it is registered here.
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Permission {
    Read = 1,
    Control = 2,
    File = 3,
    Elevated = 4,
    Protected = 5,
}

impl Permission {
    /// Unknown levels are rejected, never rounded down.
    pub fn from_level(level: u8) -> Option<Self> {
        Some(match level {
            1 => Self::Read,
            2 => Self::Control,
            3 => Self::File,
            4 => Self::Elevated,
            5 => Self::Protected,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgType {
    Str,
    Int,
    Num,
    Bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArgSpec {
    pub name: String,
    pub ty: ArgType,
    pub required: bool,
    pub allowed: Vec<String>,
    pub max_len: usize,
    /// A filesystem path checked by the Harness path policy before authorization succeeds.
    pub path: bool,
}

impl ArgSpec {
    pub fn new(name: &str, ty: ArgType, required: bool) -> Self {
        Self {
            name: name.into(),
            ty,
            required,
            allowed: vec![],
            max_len: 65_536,
            path: false,
        }
    }

    pub fn path(mut self) -> Self {
        self.path = true;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Capability {
    pub id: String,
    pub version: u32,
    pub domain: String,
    pub backends: Vec<String>,
    pub permission: Permission,
    /// The user's CURRENT message must contain one of these (normalized); empty = no gate.
    pub intent_keywords: Vec<String>,
    /// Its result is content written by somebody else and taints the turn.
    pub external: bool,
    pub verifies: bool,
    pub args: Vec<ArgSpec>,
    pub timeout: Duration,
    pub max_output: usize,
    pub needs_workspace: bool,
}

impl Capability {
    pub fn new(id: &str, permission: Permission, backend: &str) -> Self {
        Self {
            id: id.into(),
            version: 1,
            domain: "general".into(),
            backends: vec![backend.into()],
            permission,
            intent_keywords: vec![],
            external: false,
            verifies: false,
            args: vec![],
            timeout: Duration::from_secs(30),
            max_output: 20_000,
            needs_workspace: false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CatalogueError {
    InvalidId,
    Duplicate,
    NoBackend,
}

#[derive(Default)]
pub struct Catalogue {
    items: BTreeMap<String, Capability>,
}

impl Catalogue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, cap: Capability) -> Result<(), CatalogueError> {
        let ok = !cap.id.is_empty()
            && cap.id.len() <= 96
            && cap
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
        if !ok {
            return Err(CatalogueError::InvalidId);
        }
        if cap.backends.is_empty() {
            return Err(CatalogueError::NoBackend);
        }
        if self.items.contains_key(&cap.id) {
            return Err(CatalogueError::Duplicate);
        }
        self.items.insert(cap.id.clone(), cap);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Capability> {
        self.items.get(id)
    }

    pub fn list(&self) -> impl Iterator<Item = &Capability> {
        self.items.values()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
