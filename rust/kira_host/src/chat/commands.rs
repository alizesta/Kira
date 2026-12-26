//! IPC command registration for the chat service.
#[allow(unused_imports)]
use super::*;

pub fn register(d: &mut Dispatcher, svc: Arc<ChatService>) -> Result<(), String> {
    let s2 = Arc::clone(&svc);
    d.register(
        "chat.get_turn_attachments",
        Box::new(move |r| s2.turn_attachments(r)),
    )?;
    let s3 = Arc::clone(&svc);
    d.register(
        "chat.compact_session",
        Box::new(move |r| s3.compact_session(r)),
    )?;
    let approvals = svc.approvals();
    d.register(
        "chat.approve_tool",
        Box::new(move |r| {
            let invalid = || IpcError::new("invalid_argument", "Invalid tool approval", false);
            let session = r
                .payload
                .get("session_id")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let character = r
                .payload
                .get("character_id")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let run_id = r
                .payload
                .get("run_id")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let approved = r
                .payload
                .get("approved")
                .and_then(Value::as_bool)
                .ok_or_else(invalid)?;
            if character != "kira" {
                return Err(IpcError::new(
                    "forbidden",
                    "Only AOne can approve this action",
                    false,
                ));
            }
            Ok(json!(approvals.answer(session, run_id, approved)))
        }),
    )?;
    d.register("chat.submit_message", Box::new(move |r| svc.submit(r)))
}
