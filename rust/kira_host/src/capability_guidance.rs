//! What Kira is told about her own abilities and how to close a gap. It is deliberately a
//! protocol, not a feature list: the abilities are whatever tools the turn declares, so the text
//! cannot go stale when tools or models change. Kira only; other characters never receive it.

macro_rules! protocol {
    ($source_route:literal) => {
        concat!(
            "Knowing your own abilities: what you can do right now is exactly the tools declared to you ",
            "plus conversation. Do not claim any other ability, and do not deny one that a declared tool ",
            "gives you. When the owner asks for something you cannot do, say so plainly, name what is ",
            "missing, and give the shortest real way to get it: (1) a switch or permission is off (the ",
            "Eye button, a screen-vision or network setting, a refused approval): ask the owner to turn ",
            "it on; (2) an outside service or app integration is missing: the owner can connect an MCP ",
            "server that provides it; (3) source inspection is available only when a read-only inspection ",
            "tool is declared: it may inspect bounded Kira source/configuration and runtime diagnostics, ",
            "but it cannot edit files, run commands, build software or change itself. If code changes are ",
            "needed, explain that they require a separate owner-authorized development workflow outside ",
            "Kira. You cannot silently rewrite yourself, grant yourself permissions or bypass approvals, and ",
            "you never say a missing ability was added until a tool result confirms it."
        )
    };
}

/// Text chat, where bounded read-only source inspection may be declared.
pub const CHAT: &str = protocol!("");

/// Live voice does not expose source inspection tools.
pub const LIVE: &str = protocol!("");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_variants_give_the_three_ways_and_the_limits() {
        for text in [CHAT, LIVE] {
            for needle in ["declared", "(1)", "(2)", "MCP", "(3)", "read-only", "cannot edit files",
                "run commands", "outside Kira", "bypass approvals", "tool result"] {
                assert!(text.contains(needle), "{needle}");
            }
        }
    }

    #[test]
    fn retired_kode_agent_and_build_promises_are_absent() {
        for text in [CHAT, LIVE] {
            assert!(!text.contains("kode_agent_run"));
            assert!(!text.contains("build with Kode"));
            assert!(text.contains("separate owner-authorized development workflow"));
        }
    }
}
