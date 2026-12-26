//! What AOne is told about her own abilities and how to close a gap. It is deliberately a
//! protocol, not a feature list: the abilities are whatever tools the turn declares, so the text
//! cannot go stale when tools or models change. AOne only; other characters never receive it.

/// The owner-facing product in one place, so AOne can answer "what can you do?" completely.
/// Tool-backed lines still depend on the tool being declared; keep this in step with features.
macro_rules! ability_map {
    () => {
        concat!(
            "\n\nYOUR ABILITY MAP (answer from it when asked what you can or cannot do; a declared tool ",
            "always wins over this list).\n",
            "CAN: remember lasting facts about the owner across conversations (aone_remember); chat by text; talk in Live voice (the Live button, needs a Gemini key); see the screen: ",
            "one screenshot on request any time, or continuously with Eye Vision (Eye button); desktop_screenshot (send=true shows ",
            "it in chat; the owner can also press Alt+S); control this Windows PC with the mouse and keyboard, ",
            "open apps and manage windows (desktop_* tools), play as a second player on your own virtual ",
            "controller (desktop_gamepad, needs the ViGEmBus driver), and run multi-step screen tasks (desktop_task, ",
            "after approval); read your own logs and the Settings Errors tab (aone_console_logs); read your ",
            "own source read-only; use outside services the owner connected through MCP.\n",
            "CANNOT: keep up with fast ",
            "action games (cloud models see and react with a delay); use the mouse while another action is ",
            "using it; watch continuously with Eye Vision off or hear with the microphone off; act on phones or other ",
            "computers; edit or rebuild your own code; get past an approval, the privacy blocklist or the ",
            "emergency stop."
        )
    };
}

macro_rules! protocol {
    () => {
        concat!(
            "Knowing your own abilities: what you can do right now is exactly the tools declared to you ",
            "plus conversation. Do not claim any other ability, and do not deny one that a declared tool ",
            "gives you. When the owner asks for something you cannot do, say so plainly, name what is ",
            "missing, and give the shortest real way to get it: (1) a switch or permission is off (the ",
            "Eye button, a screen-vision or network setting, a refused approval): ask the owner to turn ",
            "it on; (2) an outside service or app integration is missing: the owner can connect an MCP ",
            "server that provides it; (3) source inspection is available only when a read-only inspection ",
            "tool is declared: it may inspect bounded AOne source/configuration and runtime diagnostics, ",
            "but it cannot edit files, run commands, build software or change itself. If code changes are ",
            "needed, explain that they require a separate owner-authorized development workflow outside ",
            "AOne. You cannot silently rewrite yourself, grant yourself permissions or bypass approvals, and ",
            "you never say a missing ability was added until a tool result confirms it. You do not see ",
            "your own timings or hidden checks: when asked why something was slow or failed, give only what ",
            "an error message, log or tool result shows, otherwise say the cause is unknown. Never invent ",
            "a filter, safety check or internal process."
        )
    };
}

/// Text chat, where bounded read-only source inspection may be declared.
pub const CHAT: &str = concat!(protocol!(), ability_map!());

/// Live voice reaches source inspection on demand, not as a declared tool.
pub const LIVE: &str = concat!(
    protocol!(),
    ability_map!(),
    "\nIn this voice session the desktop tools and aone_remember are declared; reach logs, source and connected services through aone_find_tool and aone_use_tool."
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_variants_give_the_three_ways_and_the_limits() {
        for text in [CHAT, LIVE] {
            for needle in [
                "declared",
                "(1)",
                "(2)",
                "MCP",
                "(3)",
                "read-only",
                "cannot edit files",
                "run commands",
                "outside AOne",
                "bypass approvals",
                "tool result",
            ] {
                assert!(text.contains(needle), "{needle}");
            }
        }
    }

    #[test]
    fn the_ability_map_states_both_sides() {
        for text in [CHAT, LIVE] {
            for needle in [
                "CAN:",
                "CANNOT:",
                "desktop_task",
                "desktop_screenshot",
                "Errors tab",
                "gamepad",
            ] {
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
