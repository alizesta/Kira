from __future__ import annotations

from kira.ui_bridge.events import BridgeEventHub


class _Signal:
    def __init__(self):
        self._callbacks = []

    def connect(self, callback):
        self._callbacks.append(callback)

    def disconnect(self, callback):
        self._callbacks.remove(callback)

    def emit(self):
        for callback in tuple(self._callbacks):
            callback()


class _Source:
    def __init__(self):
        self.changed = _Signal()


def test_attach_signal_publishes_and_detaches_deterministically():
    hub = BridgeEventHub()
    source = _Source()
    received = []
    hub.subscribe(received.append)
    hub.attach_signal(source, "changed", lambda: hub.publish("chat.activity", {"active": True}))

    source.changed.emit()
    assert len(received) == 1
    assert received[0]["event"]["event_type"] == "chat.activity"
    assert received[0]["event"]["payload"]["active"] is True

    hub.close()
    source.changed.emit()
    assert len(received) == 1
