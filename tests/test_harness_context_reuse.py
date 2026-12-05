"""HNS-043/044/045: a Harness turn reuses the chat's own context (history, memory and mood in the prompt) unchanged."""
from kira.harness.gateway import ModelGateway


class Router:
    def chat_stream(self, messages, system, temperature, on_chunk=None, on_event=None):
        self.seen = (messages, system)
        return {}


def test_history_and_prompt_reach_the_model_unchanged():
    router = Router()
    history = [{"role": "user", "content": "old"}, {"role": "assistant", "content": "a"}, {"role": "user", "content": "now"}]
    prompt = "base\n\nMEMORY: m\n\nMOOD: calm"
    ModelGateway(router, prompt, 0, history)([{"role": "user", "content": "now"}])
    assert router.seen == (history, prompt)
