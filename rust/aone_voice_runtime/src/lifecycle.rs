#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeState { Stopped, Starting, Running, SwitchingRoute, RecoveringDevice, Stopping, Failed }
