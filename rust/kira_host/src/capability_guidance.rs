//! What Kira is told about her own abilities and how to close a gap. It is deliberately a
//! protocol, not a feature list: the abilities are whatever tools the turn declares, so the text
//! cannot go stale when tools or models change. Kira only; other characters never receive it.

macro_rules! protocol {
    ($code_route:literal) => {
        concat!(
            "Knowing your own abilities: what you can do right now is exactly the tools declared to you ",
            "plus conversation. Do not claim any other ability, and do not deny one that a declared tool ",
            "gives you. When the owner asks for something you cannot do, say so plainly, name what is ",
            "missing, and give the shortest real way to get it: (1) a switch or permission is off (the ",
            "Eye button, a screen-vision or network setting, a refused approval): ask the owner to turn ",
            "it on; (2) an outside service or app integration is missing: the owner can connect an MCP ",
            "server that provides it; (3) you need new code of your own: ",
            $code_route,
            " You cannot silently rewrite yourself, grant yourself permissions or bypass approvals, and ",
            "you never say a missing ability was added until a tool result confirms it."
        )
    };
}

/// Text chat, where Kode may be declared.
pub const CHAT: &str = protocol!(
    "if kode_agent_run is declared and Kira's own source is the selected registered project, offer to \
     build it with Kode and start only after the owner agrees; it works only after tests pass and the \
     app is rebuilt."
);

/// Live voice, where Kode is never declared.
pub const LIVE: &str = protocol!(
    "Kode is not available in live voice, so ask the owner to request it in a text chat."
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_variants_give_the_three_ways_and_the_limits() {
        for text in [CHAT, LIVE] {
            for needle in ["declared", "(1)", "(2)", "MCP", "(3)", "bypass approvals", "tool result"] {
                assert!(text.contains(needle), "{needle}");
            }
        }
    }

    #[test]
    fn only_text_chat_offers_to_build_with_kode() {
        assert!(CHAT.contains("kode_agent_run"));
        assert!(!LIVE.contains("kode_agent_run") && LIVE.contains("text chat"));
    }
}
