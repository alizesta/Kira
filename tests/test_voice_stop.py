"""Task 01: voice stop/cleanup is re-entrancy safe, idempotent, and a voice problem can never block the chat.

Real audio playback segfaults in a headless sandbox, so playback objects are faked; the fakes reproduce the real Qt
behaviour that caused the bug (a player's stop() may emit a state change, which calls Speaker.stop() again)."""
import os
import unittest
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from tests import helpers
from tests.helpers import StreamResp, sse

try:
    from PySide6.QtWidgets import QApplication, QTextBrowser
    from PySide6.QtCore import QCoreApplication
    HAVE_QT = True
except Exception:                                    # pragma: no cover
    HAVE_QT = False

import time
from kira import config, memory
from kira.hybrid_ai import HybridRouter

if HAVE_QT:
    APP = QApplication.instance() or QApplication([])
    from kira.voice import Speaker


class FakeSignal:
    def __init__(self):
        self.slots = []

    def connect(self, slot):
        self.slots.append(slot)

    def disconnect(self, slot):
        self.slots.remove(slot)


class FakeFx:
    """Mimics a player: stop() emits the state change, which makes Speaker.stop() run again (once)."""
    def __init__(self, speaker, reenter=True, explode=False):
        self.speaker, self.reenter, self.explode = speaker, reenter, explode
        self.stops = self.deleted = 0
        self.playbackStateChanged = FakeSignal()

    def stop(self):
        self.stops += 1
        if self.explode:
            raise RuntimeError("Internal C++ object (player) already deleted.")
        if self.reenter:
            self.reenter = False
            self.speaker._on_playing(False)                              # the real slot, called from inside stop()

    def deleteLater(self):
        self.deleted += 1
        if self.explode:
            raise RuntimeError("Internal C++ object (player) already deleted.")


class Out:
    def __init__(self):
        self.deleted = 0

    def deleteLater(self):
        self.deleted += 1


@unittest.skipUnless(HAVE_QT, "PySide6 not installed")
class SpeakerStopTests(unittest.TestCase):
    def setUp(self):
        self.sp = Speaker({"voice_volume": 0.5})
        self.finished = []
        self.errors = []
        self.sp.finished.connect(lambda: self.finished.append(1))
        self.sp.error.connect(self.errors.append)

    def tearDown(self):
        self.sp._timer.stop()

    def test_stop_called_again_from_inside_the_players_stop_signal(self):
        """The original crash: AttributeError 'NoneType' object has no attribute 'deleteLater'."""
        fx, out = FakeFx(self.sp), Out()
        self.sp._fx, self.sp._out, self.sp._began = fx, out, True
        self.sp.stop()                                                   # must not raise
        self.assertIsNone(self.sp._fx)
        self.assertIsNone(self.sp._out)
        self.assertEqual((fx.stops, fx.deleted, out.deleted), (1, 1, 1))  # released exactly once
        self.assertEqual(len(self.finished), 1)                          # 'finished' announced exactly once
        self.assertFalse(self.sp._began)

    def test_stop_many_times_with_nothing_playing(self):
        for _ in range(10):
            self.sp.stop()
        self.assertEqual(self.finished, [])
        self.assertIsNone(self.sp._fx)

    def test_stop_repeated_during_playback_is_idempotent(self):
        fx = FakeFx(self.sp, reenter=False)
        self.sp._fx, self.sp._began = fx, True
        for _ in range(5):
            self.sp.stop()
        self.assertEqual((fx.stops, fx.deleted, len(self.finished)), (1, 1, 1))

    def test_player_whose_cpp_object_is_already_deleted(self):
        fx = FakeFx(self.sp, explode=True)
        self.sp._fx, self.sp._began = fx, True
        self.sp.stop()
        self.sp.stop()
        self.assertIsNone(self.sp._fx)
        self.assertEqual(len(self.finished), 1)

    def test_stop_without_the_new_attributes_state_is_consistent(self):
        self.sp._fx = None
        self.sp._out = None
        self.sp.stop()
        self.sp.stop()
        self.assertEqual(self.finished, [])

    def test_late_signal_from_a_released_player_is_ignored(self):
        fx = FakeFx(self.sp, reenter=False)
        self.sp._fx, self.sp._began = fx, True
        self.sp.stop()
        self.sp._on_playing()
        self.assertFalse(self.sp._began)
        self.assertFalse(self.sp._timer.isActive())

    def test_speak_never_raises_and_reports_instead(self):
        with mock.patch("kira.voice.threading.Thread", side_effect=RuntimeError("cannot start thread")):
            self.sp.speak("سلام")                                          # must not raise
        self.assertEqual(len(self.errors), 1)
        self.assertIn("cannot start thread", self.errors[0])
        self.sp.speak("")                                                  # empty text: silently nothing
        self.sp.speak("   ")
        self.assertEqual(len(self.errors), 1)

    def test_stop_failure_inside_speak_is_reported_not_raised(self):
        with mock.patch.object(Speaker, "stop", side_effect=RuntimeError("boom")):
            self.sp.speak("سلام")
            self.sp.play_file("x.wav")
        self.assertEqual(len(self.errors), 2)

    def test_player_creation_failure_is_reported_and_cleaned_up(self):
        with mock.patch.object(Speaker, "_watch_devices"), mock.patch("kira.voice._PcmPlayer", side_effect=RuntimeError("no audio device")), mock.patch.object(Speaker, "_default_output", return_value=object()):
            self.sp._new_session(None, None, False)
            self.sp._on_ready(self.sp._gen, 0, "somefile.wav", [])          # the wav path builds the player first
        self.assertEqual(len(self.errors), 1)
        self.assertIn("no audio device", self.errors[0])
        self.assertIsNone(self.sp._fx)
        self.sp.stop()

    def test_selected_output_failure_retries_with_fallback_device(self):
        selected = type("Device", (), {"description": lambda self: "USB Headset"})()
        fallback = type("Device", (), {"description": lambda self: "Speakers"})()
        attempts = []

        class Player:
            duration_ms = 50
            def __init__(self):
                self.playingChanged = FakeSignal()
                self.failed = FakeSignal()
            def start(self):
                pass

        player = Player()

        def create_player(_wav, device, _volume, _parent):
            attempts.append(device)
            if device is selected:
                raise RuntimeError("unsupported audio format")
            return player

        session = self.sp._new_session(None, None, False)
        session.sentences = ["سلام"]
        session.playing = True
        self.sp._session = session
        with mock.patch.object(Speaker, "_watch_devices"), \
             mock.patch.object(Speaker, "_default_output", return_value=selected), \
             mock.patch.object(Speaker, "_fallback_output", return_value=fallback), \
             mock.patch("kira.voice._PcmPlayer", side_effect=create_player), \
             mock.patch("kira.voice.QTimer.singleShot"):
            self.sp._start_playback(session, "reply.wav", [])

        self.assertEqual(attempts, [selected, fallback])
        self.assertIs(self.sp._fx, player)
        self.sp.stop()

    def test_stale_generation_result_is_dropped_without_touching_a_player(self):
        tmp = os.path.join(self.sp._tmp, "old.wav")
        open(tmp, "wb").write(b"x")
        self.sp._on_ready(self.sp._gen - 1, 0, tmp, [])
        self.assertFalse(os.path.exists(tmp))
        self.assertIsNone(self.sp._fx)


@unittest.skipUnless(HAVE_QT, "PySide6 not installed")
def ctx(window):
    return window.presentation_context


def transcript(window):
    return ctx(window).views.chat_page.findChild(QTextBrowser).toPlainText()


def speaker(window):
    """The real Speaker behind the lazy proxy used by the composed window."""
    return ctx(window).adapters.speaker._ensure()


class VoiceNeverBlocksChatTests(unittest.TestCase):
    def setUp(self):
        d = config.DATA_DIR / "voice_case"
        d.mkdir(exist_ok=True)
        self.path = d / "settings.json"
        if self.path.exists():
            self.path.unlink()
        prot, unprot = helpers.fake_dpapi()
        self.patches = [mock.patch.object(config, "CONFIG_PATH", self.path),
                        mock.patch.object(config, "protect", prot), mock.patch.object(config, "unprotect", unprot),
                        mock.patch("requests.get", side_effect=__import__("requests").ConnectionError("off"))]
        for p in self.patches:
            p.start()
        memory.init_db()
        memory.clear_memory()
        from tests.window_factory import make_window
        from kira.theme import STYLE
        APP.setStyleSheet(STYLE)
        self.win = make_window()
        self.win.show()
        APP.processEvents()
        w = self.win
        helpers.enable(ctx(w).services.settings, "groq")
        ctx(w).services.settings["providers"]["ollama"]["enabled"] = False
        from kira import routes
        routes.ensure_routes(ctx(w).services.settings)
        ctx(w).session.client = HybridRouter(ctx(w).services.settings)

    def tearDown(self):
        w = self.win
        client = ctx(w).session.client
        if client is not None:
            client.cancel()
        if getattr(w, "worker", None) is not None:
            w.worker.wait(3000)
        ctx(w).adapters.companion.close()
        w.close()
        APP.processEvents()
        for p in self.patches:
            p.stop()

    def send_and_wait(self, text):
        ctx(self.win).views.input.setText(text)
        ctx(self.win).controllers.require("chat").send_message()
        end = time.time() + 8
        while time.time() < end and ctx(self.win).session.busy:
            QCoreApplication.processEvents()
            time.sleep(0.01)
        self.assertFalse(ctx(self.win).session.busy)

    def reply(self, text):
        """Fake the provider router so these voice tests never depend on route selection."""
        def chat_stream(router, messages, system_prompt, temperature=0.7, on_chunk=None, **kwargs):
            if on_chunk:
                on_chunk(text)
            return {"text": text, "stopped": False, "interrupted": None}

        return mock.patch.object(HybridRouter, "chat_stream", chat_stream)

    def test_stop_raising_does_not_stop_the_message_from_being_sent(self):
        w = self.win
        ctx(w).controllers.require("runtime").set_voice_enabled(True)
        with mock.patch.object(speaker(w), "stop", side_effect=RuntimeError("deleteLater boom")), self.reply("پاسخ سالم"), \
                mock.patch.object(speaker(w), "speak"):
            self.send_and_wait("سلام")
        text = transcript(w)
        self.assertIn("سلام", text)
        self.assertIn("پاسخ سالم", text)
        self.assertEqual(memory.recent_messages(5)[-1]["content"], "پاسخ سالم")
        self.assertTrue(ctx(w).views.send_btn.isEnabled())

    def test_speak_raising_keeps_the_reply_and_reports_once(self):
        w = self.win
        ctx(w).controllers.require("runtime").set_voice_enabled(True)
        with mock.patch.object(speaker(w), "speak", side_effect=RuntimeError("tts exploded")), \
                mock.patch.object(speaker(w), "stream_text", side_effect=RuntimeError("tts exploded")), self.reply("جواب"):
            self.send_and_wait("یک")
            self.send_and_wait("دو")
        text = transcript(w)
        self.assertEqual(text.count("جواب"), 2)
        self.assertEqual(text.count("tts exploded"), 1)                    # voice errors are rate-limited (10 min)
        self.assertFalse(ctx(w).session.busy)

    def test_voice_error_signal_then_next_message_still_works(self):
        w = self.win
        speaker(w).error.emit("Piper local TTS: model unavailable")
        with self.reply("ادامه"):
            self.send_and_wait("پیام")
        self.assertIn("ادامه", transcript(w))

    def test_voice_stop_command_is_handled_immediately_while_busy(self):
        w = self.win
        runtime = ctx(w).controllers.require("runtime")
        ctx(w).session.busy = True
        try:
            with mock.patch.object(runtime, "safe_stop_speaker") as stop, \
                    mock.patch.object(ctx(w).controllers.require("chat"), "submit") as submit:
                runtime.on_heard("بس کن")
            stop.assert_called_once_with()
            submit.assert_not_called()
        finally:
            ctx(w).session.busy = False

    def test_tts_off_never_calls_the_speaker(self):
        w = self.win
        ctx(w).controllers.require("runtime").set_voice_enabled(False)
        with mock.patch.object(speaker(w), "speak") as speak, self.reply("خاموش"):
            self.send_and_wait("hi")
        speak.assert_not_called()
        self.assertIn("خاموش", transcript(w))

    def test_tts_on_calls_the_speaker_with_the_reply_text(self):
        w = self.win
        ctx(w).controllers.require("runtime").set_voice_enabled(True)
        with mock.patch.object(speaker(w), "speak") as speak, \
                mock.patch.object(speaker(w), "stream_text") as stream_text, \
                mock.patch.object(speaker(w), "stream_end"), self.reply("[happy]\nروشن"):
            self.send_and_wait("hi")
        spoken = [c.args[0] for c in speak.call_args_list + stream_text.call_args_list if c.args and c.args[0]]
        self.assertIn("روشن", "".join(spoken))
        self.assertNotIn("[happy]", "".join(spoken))

    def test_toggle_voice_and_stop_button_repeatedly_while_a_player_exists(self):
        w = self.win
        for i in range(6):
            fx = FakeFx(speaker(w))
            speaker(w)._fx, speaker(w)._began = fx, True
            ctx(w).controllers.require("runtime").set_voice_enabled(i % 2 == 0)
            ctx(w).views.gen_stop_btn.click()
            ctx(w).views.gen_stop_btn.click()
            speaker(w).stop()
            speaker(w).stop()
            self.assertEqual(fx.deleted, 1)
        self.assertIsNone(speaker(w)._fx)

    def test_closing_the_window_while_a_player_exists(self):
        w = self.win
        fx = FakeFx(speaker(w))
        speaker(w)._fx, speaker(w)._began = fx, True
        w.close()
        self.assertEqual(fx.deleted, 1)
        self.assertIsNone(speaker(w)._fx)


if __name__ == "__main__":
    unittest.main()
