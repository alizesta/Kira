//! Character identity and profile contracts. Identity is stable data, not mood.
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(transparent)]
pub struct CharacterId(String);

impl<'de> Deserialize<'de> for CharacterId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl CharacterId {
    pub fn new(value: impl Into<String>) -> Result<Self, IdentityError> {
        let value = value.into();
        // Match Python CharacterRegistry._normalise_profile: safe ASCII IDs
        // may contain mixed case, underscores and hyphens, up to 80 characters.
        let valid = !value.is_empty()
            && value.len() <= 80
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !valid {
            return Err(IdentityError::InvalidId);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CharacterProfile {
    pub id: CharacterId,
    pub display_name: String,
    pub identity_version: u32,
    pub baseline_traits: BTreeMap<String, f64>,
}
impl<'de> Deserialize<'de> for CharacterProfile {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawCharacterProfile {
            id: CharacterId,
            display_name: String,
            identity_version: u32,
            baseline_traits: BTreeMap<String, f64>,
        }

        let raw = RawCharacterProfile::deserialize(deserializer)?;
        let profile = Self {
            id: raw.id,
            display_name: raw.display_name,
            identity_version: raw.identity_version,
            baseline_traits: raw.baseline_traits,
        };
        profile.validate().map_err(serde::de::Error::custom)?;
        Ok(profile)
    }
}

impl CharacterProfile {
    pub fn validate(&self) -> Result<(), IdentityError> {
        if self.display_name.trim().is_empty()
            || self.display_name.chars().count() > 80
            || self.identity_version == 0
        {
            return Err(IdentityError::InvalidProfile);
        }
        if self
            .baseline_traits
            .iter()
            .any(|(k, v)| k.trim().is_empty() || !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(IdentityError::InvalidTraits);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityError {
    InvalidId,
    InvalidProfile,
    InvalidTraits,
}
impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for IdentityError {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serde_rejects_invalid_character_ids() {
        assert!(serde_json::from_str::<CharacterId>("\"kira/path\"").is_err());
        assert!(serde_json::from_str::<CharacterId>("\"../kira\"").is_err());
        assert!(serde_json::from_str::<CharacterId>("\"\"").is_err());
        assert_eq!(
            serde_json::from_str::<CharacterId>("\"mika\"")
                .unwrap()
                .as_str(),
            "mika"
        );
    }

    #[test]
    fn serde_rejects_invalid_character_profiles() {
        let invalid_profiles = [
            r#"{"id":"kira","display_name":" ","identity_version":1,"baseline_traits":{}}"#,
            r#"{"id":"kira","display_name":"Kira","identity_version":0,"baseline_traits":{}}"#,
            r#"{"id":"kira","display_name":"Kira","identity_version":1,"baseline_traits":{"warmth":1.1}}"#,
            r#"{"id":"kira","display_name":"Kira","identity_version":1,"baseline_traits":{" ":0.5}}"#,
            r#"{"id":"kira","display_name":"Kira","identity_version":1,"baseline_traits":{},"unexpected":"ignored-before"}"#,
        ];

        for payload in invalid_profiles {
            assert!(serde_json::from_str::<CharacterProfile>(payload).is_err());
        }
    }

    #[test]
    fn profile_display_name_limit_counts_unicode_characters_not_utf8_bytes() {
        let valid = CharacterProfile {
            id: CharacterId::new("kira").unwrap(),
            display_name: "کیرا".repeat(20),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        assert!(valid.validate().is_ok());
        let invalid = CharacterProfile {
            display_name: "ک".repeat(81),
            ..valid
        };
        assert_eq!(invalid.validate(), Err(IdentityError::InvalidProfile));
    }

    #[test]
    fn serde_round_trips_valid_character_profiles() {
        let profile = CharacterProfile {
            id: CharacterId::new("ren").unwrap(),
            display_name: "Ren".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::from([("warmth".to_owned(), 0.7)]),
        };

        let payload = serde_json::to_string(&profile).unwrap();
        let restored = serde_json::from_str::<CharacterProfile>(&payload).unwrap();
        assert_eq!(restored, profile);
    }

    #[test]
    fn ids_are_canonical_and_bounded() {
        assert!(CharacterId::new("kira").is_ok());
        assert!(CharacterId::new("mika/path").is_err());
        assert!(CharacterId::new("../kira").is_err());
        assert!(CharacterId::new("a".repeat(81)).is_err());
        assert!(CharacterId::new(format!("{}-123456", "a".repeat(40))).is_ok());
        assert!(CharacterId::new("").is_err());
    }
}
