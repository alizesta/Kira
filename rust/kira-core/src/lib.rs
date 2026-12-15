//! Shared, domain-neutral contracts used by Kira's Rust engines.

pub mod boundary;
pub mod contracts;
pub mod credentials;
mod identity;
pub mod kernel;
mod policy;
#[cfg(feature = "sqlite")]
pub mod sqlite;
pub mod telemetry;
mod time;

pub use contracts::{
    EmotionProjection, InitiativeContext, MemoryCandidate, MessageAffect,
    CROSS_DOMAIN_CONTRACT_VERSION,
};
pub use identity::{CharacterId, CoreError};
pub use policy::PolicyVersion;
pub use time::{validate_finite_timestamp, validate_unix_timestamp};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_character_id_preserves_emotion_domain_validation() {
        assert!(CharacterId::new("kira").is_ok());
        assert!(CharacterId::new("custom_character-1").is_ok());
        assert!(CharacterId::new("").is_err());
        assert!(CharacterId::new("bad/id").is_err());
        assert!(CharacterId::new("a".repeat(81)).is_err());
    }

    #[test]
    fn timestamps_reject_negative_and_non_finite_values() {
        assert_eq!(validate_unix_timestamp(0).ok(), Some(0));
        assert!(validate_unix_timestamp(-1).is_err());
        assert_eq!(validate_finite_timestamp(1.5).ok(), Some(1.5));
        assert!(validate_finite_timestamp(f64::NAN).is_err());
        assert!(validate_finite_timestamp(f64::INFINITY).is_err());
        assert!(validate_finite_timestamp(-0.1).is_err());
    }

    #[test]
    fn policy_version_is_non_zero() {
        assert_eq!(PolicyVersion::new(0), None);
        assert_eq!(PolicyVersion::new(2).map(PolicyVersion::get), Some(2));
        assert_eq!(PolicyVersion::INITIAL.get(), 1);
    }
}
