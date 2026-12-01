//! learning operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {

    /// Read the one authoritative learning profile owned by CharacterState.
    pub fn learning_json(&self, id: &CharacterId) -> Result<String, SelfAwarenessError> {
        Ok(self.state(id)?.serialize_learning(id)?)
    }


    pub fn rollback_learning(
        &mut self,
        id: &CharacterId,
        version: u64,
        now: f64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.rollback_learning(id, version, now)?)
    }


    pub fn restore_learning_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.restore_learning(id, payload, now)?)
    }
}
