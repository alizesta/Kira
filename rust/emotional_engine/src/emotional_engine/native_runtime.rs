//! native runtime operations for the deterministic emotional engine.
use super::*;

impl EmotionalEngine {
    pub(super) fn with_standalone_relationship<T>(
        &mut self,
        operation: impl FnOnce(
            &mut EmotionalState,
            &mut RelationshipState,
            &RuntimeConfig,
        ) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut relationship = self
            .relationship
            .clone()
            .ok_or_else(|| "relationship state is owned by CharacterState".to_string())?;
        let output = self.with_relationship(&mut relationship, operation)?;
        self.relationship = Some(relationship);
        Ok(output)
    }

    pub(crate) fn take_relationship_for_aggregate(&mut self) -> Result<RelationshipState, String> {
        self.relationship.take().ok_or_else(|| {
            "relationship state has already been transferred to an aggregate".to_string()
        })
    }

    pub(crate) fn observe_relationship_signals_with_relationship(
        &mut self,
        signals: Vec<String>,
        count_message: bool,
        relationship: &mut RelationshipState,
    ) -> Result<(), String> {
        self.with_relationship(relationship, |_state, relation, config| {
            transitions::observe_relationship_signals(relation, config, signals, count_message)
        })
    }

    #[allow(private_interfaces, private_bounds)]
    pub(crate) fn with_relationship<T>(
        &mut self,
        relationship: &mut RelationshipState,
        operation: impl FnOnce(
            &mut EmotionalState,
            &mut RelationshipState,
            &RuntimeConfig,
        ) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut next_state = self.state.clone();
        let mut next_relationship = relationship.clone();
        let output = operation(&mut next_state, &mut next_relationship, &self.config)?;
        self.state = next_state;
        *relationship = next_relationship;
        Ok(output)
    }

    #[cfg(feature = "python-extension")]
    pub(super) fn from_state_and_config(
        state: EmotionalState,
        config: RuntimeConfig,
    ) -> PyResult<Self> {
        let config = config
            .validate()
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        Ok(Self {
            state,
            config,
            relationship: Some(RelationshipState::default()),
        })
    }

    #[cfg(feature = "python-extension")]
    pub(super) fn decode_state(payload: &str) -> PyResult<EmotionalState> {
        state::decode(payload).map_err(pyo3::exceptions::PyValueError::new_err)
    }
}

pub(super) fn relationship_from_state_json(payload: &str) -> Result<RelationshipState, String> {
    let value: serde_json::Value =
        serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let relationship = value
        .get("relationship")
        .map(|value| {
            serde_json::from_value::<RelationshipState>(value.clone())
                .map_err(|error| format!("invalid relationship snapshot: {error}"))
        })
        .transpose()?
        .unwrap_or_default();
    relationship.validate()?;
    Ok(relationship)
}

pub(super) fn signal_names(signals: &[UserSignal]) -> Vec<String> {
    signals
        .iter()
        .map(|signal| signal.as_str().to_string())
        .collect()
}
