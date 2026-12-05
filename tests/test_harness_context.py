from kira.chat.context_builder import ContextBuilder
from kira.domain.chat import ContextRequest
from kira.personality import build_system_prompt


def test_composer_matches_direct_voice_prompt():
    built = ContextBuilder(build_system_prompt).build(
        ContextRequest(settings={}, voice_input=True, character_block="BLOCK")).system_prompt
    assert built == build_system_prompt({}, voice_input=True, character_profile={}, character_block="BLOCK").strip()


def test_segments_are_ordered_deduplicated_and_budgeted():
    from kira.chat.context_builder import ContextBuilder
    from kira.domain.chat import ContextRequest

    builder = ContextBuilder(lambda settings, **_: "BASE")
    fields = dict(character_context="C" * 40, body_context="C" * 40, tool_context="TOOLS")
    full = builder.build(ContextRequest(**fields))
    assert full.segments == ("base", "character", "tools")
    tight = builder.build(ContextRequest(max_system_chars=5, **fields))
    assert tight.system_prompt == "BASE\n\nTOOLS"
    assert tight.omitted_segments == ("character",)
