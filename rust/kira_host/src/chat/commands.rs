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
    d.register("chat.submit_message", Box::new(move |r| svc.submit(r)))
}
