from kira.chat.context_builder import ContextBuilder
from kira.domain.chat import ContextRequest
from kira.personality import build_system_prompt


def test_composer_matches_direct_voice_prompt():
    built = ContextBuilder(build_system_prompt).build(
        ContextRequest(settings={}, voice_input=True, character_block="BLOCK")).system_prompt
    assert built == build_system_prompt({}, voice_input=True, character_profile={}, character_block="BLOCK").strip()
