//! `chat.submit_message`: the Rust turn pipeline over ports. Scope check → ownership → request
//! registry → per-session FIFO → context → provider gateway → exactly-one terminal event.
use crate::brain_reflection::{ModelReflector, ReflectionTurn};
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use kira_app::brain::{BrainSettings, PromptRouteInfo, PromptRouteKind, UserNameReader};
use kira_app::brain_runtime::BrainHandle;
use kira_app::cancel::{CancelToken, Outcome, RequestRegistry};
use kira_app::character_profiles::{CharacterProfileHandle, CharacterProfileRepository, ProfileDataCleaner};
use kira_app::crash_evidence::CrashEvidenceHandle;
use kira_app::events::EventHub;
use kira_app::session::{SessionContext, SessionHandle};
use kira_chat::context::{build, AttachedFile, ContextRequest, Message, PromptPort, TurnExtra};
use kira_chat::gateway::{ModelGateway, ModelRequest, Outcome as Run};
use kira_chat::retry::ReplayPolicy;
use kira_chat::tools::{run_tool_loop, LoopConfig, ToolObserver, ToolResult};
use kira_chat::gateway::{ToolCall, ToolExchange};
use kira_chat::queue::{
    ChatQueues, ChatRequest, Frame, ResponseTracker, Status, Submission,
    MAX_STREAM_CHUNK_BYTES, MAX_STREAMED_RESPONSE_BYTES,
};
use kira_chat::route::{Route, is_bounded_question};
use kira_core::kernel::{ConversationId, Deadline, MonotonicClock, RequestId, SessionId, SystemMonotonic};
use kira_core::telemetry::{self, RuntimeEvent};
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError, Scope};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Sender};
use base64::Engine as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct HostEvent {
    pub event_type: &'static str,
    pub scope: Scope,
    pub payload: Value,
}

/// Runtime prompt adapter backed by the character-profile owner.
pub(crate) struct ProfilePrompt<R, C> {
    profiles: CharacterProfileHandle<R, C>,
}

impl<R, C> ProfilePrompt<R, C> {
    pub(crate) fn new(profiles: CharacterProfileHandle<R, C>) -> Self {
        Self { profiles }
    }
}