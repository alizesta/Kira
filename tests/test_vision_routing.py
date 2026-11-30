"""Regression tests for role-aware image routing in the streamed chat worker."""
import contextlib
import unittest
import threading
from unittest import mock
from types import SimpleNamespace

from tests import helpers
from kira.hybrid_ai import HybridRouter, ProgressBody
from kira.ui.main_window_chat import ChatController
from kira.ui.main_window_session import SessionController
from kira.vision_orchestrator import VisionFrameOrchestrator
from kira.ui import main_window_attachments_vision as vision_module
from kira.ui.main_window_attachments_vision import AttachmentsVisionController
from kira.ui.main_window_support import SessionRelay
from kira.ui.workers import StreamWorker, VisionAnalysisWorker


class FakeRouter:
    def __init__(self, vision_route="vision-primary"):
        self.vision_route = vision_route
        self.role = None
        self.role_route = None
        self.selected_vision_route = None
        self.events = []

    @contextlib.contextmanager
    def role_scope(self, role="", route_id=""):
        self.role, self.role_route = role, route_id
        self.events.append("role-enter")
        try:
            yield self
        finally:
            self.events.append("role-exit")
            self.role = self.role_route = None

    def vision_route_id(self, *, heavy=False):
        self.heavy_vision = bool(heavy)
        self.events.append("vision-select")
        assert self.role == "answer"
        assert self.role_route == "text-route"
        return self.vision_route

    @contextlib.contextmanager
    def vision_scope(self, route_id="", *, heavy=False):
        self.heavy_scope = bool(heavy)
        assert self.role == "answer"
        self.selected_vision_route = route_id
        self.events.append("vision-enter")
        try:
            yield self
        finally:
            self.events.append("vision-exit")
            self.selected_vision_route = None


class ProbeWorker(StreamWorker):
    def _run_request(self):
        self.router.events.append("request")
        assert self.router.role == "answer"
        assert self.router.selected_vision_route == "vision-primary"
        return {"answer": "ok"}


class FakeTimer:
    def __init__(self):
        self.started = False
        self.stopped = False
        self.interval = None

    def setInterval(self, interval):
        self.interval = interval

    def start(self):
        self.started = True
        self.stopped = False

    def stop(self):
        self.stopped = True
        self.started = False


class FakeVisionGate:
    def __init__(self):
        self.reset_count = 0

    def reset(self):
        self.reset_count += 1


class FakeGameMode:
    def __init__(self):
        self.enabled = None

    def set_enabled(self, enabled):
        self.enabled = bool(enabled)


class FakeVisionWorker:
    def __init__(self, running=True):
        self.running = running
        self.cancelled = False

    def isRunning(self):
        return self.running

    def cancel_request(self):
        self.cancelled = True


class FakeVisionAnalysisRouter:
    def __init__(self):
        self.cancelled = False
        self.stream_called = False
        self.worker = None

    def vision_route_id(self, *, heavy=False):
        self.heavy_vision = bool(heavy)
        return "vision-route"

    @contextlib.contextmanager
    def vision_scope(self, route_id, *, heavy=False):
        self.heavy_scope = bool(heavy)
        assert route_id == "vision-route"
        yield self

    def chat_stream(self, messages, prompt, temperature, cancel_event=None):
        self.stream_called = True
        self.cancel_event = cancel_event
        return {"text": "تحلیل آماده", "interrupted": None, "stopped": False}

    def cancel(self):
        self.cancelled = True


class VisionRoutingTests(unittest.TestCase):
    def test_background_vision_uses_streaming_request_for_interruptible_http(self):
        router = FakeVisionAnalysisRouter()
        worker = VisionAnalysisWorker(router, {"b64": "invalid-base64"}, "کدام مسیر؟")
        results = []
        worker.done.connect(lambda ok, text, latency: results.append((ok, text)))
        worker.run()
        self.assertTrue(router.stream_called)
        self.assertIs(worker._cancelled, router.cancel_event)
        self.assertEqual(results, [(True, "تحلیل آماده")])

    def test_background_vision_emits_immutable_frame_context_with_result(self):
        router = FakeVisionAnalysisRouter()
        frame_context = object()
        worker = VisionAnalysisWorker(
            router, {"b64": "invalid-base64"}, "تحلیل",
            ocr_enabled=False, frame_context=frame_context,
        )
        results = []
        worker.done_with_context.connect(lambda ok, text, latency, context: results.append((ok, text, context)))
        worker.run()
        self.assertEqual(len(results), 1)
        self.assertEqual(results[0][:2], (True, "تحلیل آماده"))
        self.assertIs(results[0][2], frame_context)

    def test_cancel_during_route_discovery_prevents_provider_request(self):
        router = FakeVisionAnalysisRouter()
        worker = VisionAnalysisWorker(router, {"b64": "invalid-base64"}, "تحلیل")
        router.vision_route_id = lambda *, heavy=False: (worker.cancel_request(), "vision-route")[1]
        results = []
        worker.done.connect(lambda *args: results.append(args))
        worker.run()
        self.assertTrue(router.cancelled)
        self.assertFalse(router.stream_called)
        self.assertEqual(results, [])

    def test_cancelled_image_upload_stops_reading_request_body(self):
        cancelled = threading.Event()
        cancelled.set()
        body = ProgressBody(b"large-image-payload", None, cancelled)
        with self.assertRaises(RuntimeError):
            body.read(8)

    def test_router_rejects_an_already_cancelled_background_request(self):
        settings = helpers.fresh_settings()
        router = HybridRouter(settings)
        cancelled = threading.Event()
        cancelled.set()
        with self.assertRaises(RuntimeError):
            router.chat_stream([{"role": "user", "content": "image"}], "prompt", cancel_event=cancelled)
        self.assertFalse(router.busy)

    def test_cancelled_background_vision_does_not_publish_partial_result(self):
        router = FakeVisionAnalysisRouter()
        worker = VisionAnalysisWorker(router, {"b64": "invalid-base64"}, "تحلیل")
        router.chat_stream = lambda *args, **kwargs: (worker.cancel_request(), {"text": "partial"})[1]
        results = []
        worker.done.connect(lambda *args: results.append(args))
        worker.run()
        self.assertTrue(router.cancelled)
        self.assertEqual(results, [])

    def test_chat_submit_preserves_voice_flag_when_queued_by_application_service(self):
        session = SimpleNamespace(
            status="active", _voice_next=True, busy=False, conversation_id="conversation",
            cid="kira", session_id="session-1",
        )
        chat_service = SimpleNamespace(
            submit_message=mock.Mock(return_value=SimpleNamespace(accepted=True, queued=True)),
            pending_count=mock.Mock(return_value=2),
        )
        session_controller = SimpleNamespace(_ensure_session_conversation=mock.Mock())
        status = SimpleNamespace(setText=mock.Mock())
        context = SimpleNamespace(
            state=SimpleNamespace(cur=session),
            session=session,
            services=SimpleNamespace(chat_application_service=chat_service),
            views=SimpleNamespace(status=status),
        )
        controller = SimpleNamespace(
            context=context,
            feature_controller=lambda name: session_controller,
        )

        ChatController.submit(controller, "voice question")

        chat_service.submit_message.assert_called_once_with(
            "session-1", "voice question", None, True,
            busy=False, conversation_id="conversation", character_id="kira",
        )
        session_controller._ensure_session_conversation.assert_called_once_with(session)
        self.assertFalse(session._voice_next)
        status.setText.assert_called_once()

    def test_vision_result_relay_runs_in_its_owning_character_session(self):
        session = SimpleNamespace(cid="kira")
        state = SimpleNamespace(cur="ren")
        seen = []

        @contextlib.contextmanager
        def as_session(target):
            previous = state.cur
            state.cur = target
            try:
                yield
            finally:
                state.cur = previous

        def relay_run(name, *args):
            with as_session(session):
                getattr(state, name)(*args)

        state._on_game_vision_result = lambda *args: seen.append(state.cur.cid)
        relay = SimpleNamespace(_run=relay_run)
        SessionRelay.game_vision_done(relay, True, "game state", 10)
        self.assertEqual(seen, ["kira"])
        self.assertEqual(state.cur, "ren")

    def test_queued_application_request_is_not_started_after_window_shutdown(self):
        session = SimpleNamespace(cid="kira", session_id="session-1")
        complete = mock.Mock()
        process = mock.Mock()
        context = SimpleNamespace(
            state=SimpleNamespace(_closing=True),
            services=SimpleNamespace(
                session_manager=SimpleNamespace(get_session=mock.Mock(return_value=session)),
                chat_application_service=SimpleNamespace(complete_local_request=complete),
            ),
        )
        controller = SimpleNamespace(context=context, _process_chat_request=process)
        request = SimpleNamespace(
            session_id="session-1", request_id="request-1", text="hello", attachments=[]
        )

        ChatController._dispatch_application_request(controller, request)

        complete.assert_called_once_with("request-1")
        process.assert_not_called()

    def test_competitive_safe_stops_active_code_chat_job(self):
        session = object()
        code_chat = SimpleNamespace(session=session)
        stop_session = mock.Mock()
        session_controller = SimpleNamespace(_as=lambda target: contextlib.nullcontext())
        context = SimpleNamespace(
            views=SimpleNamespace(code_chat=code_chat),
            services=SimpleNamespace(coding_agent_application_service=SimpleNamespace(
                stop_session=stop_session
            )),
        )
        controller = SimpleNamespace(
            context=context, feature_controller=lambda name: session_controller
        )

        AttachmentsVisionController._stop_local_code_jobs(controller)

        stop_session.assert_called_once_with(code_chat, session)

    def test_disabling_vision_capture_cancels_workers_and_resets_capture_state(self):
        timer = FakeTimer()
        privacy = SimpleNamespace(set_enabled=mock.Mock())
        game_mode = FakeGameMode()
        vision_service = SimpleNamespace(
            desktop_capture_application_service=privacy, reset=mock.Mock()
        )
        desktop_context = SimpleNamespace(clear=mock.Mock())
        context = SimpleNamespace(
            services=SimpleNamespace(
                vision_application_service=vision_service,
                desktop_context_application_service=desktop_context,
            ),
            adapters=SimpleNamespace(game_mode=game_mode),
            state=SimpleNamespace(
                _game_capture_timer=timer, _latest_game_frame=object(), _closing=False
            ),
        )
        controller = SimpleNamespace(
            context=context,
            _cancel_vision_worker=mock.Mock(),
            _cancel_all_vision_workers=mock.Mock(),
            _cancel_perception_worker=mock.Mock(),
            _clear_live_video_state=mock.Mock(),
        )

        AttachmentsVisionController._set_game_vision_capture(controller, False)

        self.assertFalse(game_mode.enabled)
        privacy.set_enabled.assert_called_once_with(False)
        self.assertTrue(timer.stopped)
        self.assertIsNone(context.state._latest_game_frame)
        vision_service.reset.assert_called_once_with()
        desktop_context.clear.assert_called_once_with()
        controller._cancel_all_vision_workers.assert_called_once_with()
        controller._cancel_perception_worker.assert_called_once_with()
        controller._clear_live_video_state.assert_called_once_with()

    def test_enabling_vision_capture_starts_monitor_capture_and_timer(self):
        timer = FakeTimer()
        privacy = SimpleNamespace(set_enabled=mock.Mock())
        game_mode = FakeGameMode()
        vision_service = SimpleNamespace(
            desktop_capture_application_service=privacy, reset=mock.Mock()
        )
        desktop_context = SimpleNamespace(clear=mock.Mock())
        capture = mock.Mock()
        context = SimpleNamespace(
            services=SimpleNamespace(
                vision_application_service=vision_service,
                desktop_context_application_service=desktop_context,
            ),
            adapters=SimpleNamespace(game_mode=game_mode),
            state=SimpleNamespace(_game_capture_timer=timer),
        )
        controller = SimpleNamespace(
            context=context,
            _cancel_vision_worker=mock.Mock(),
            _cancel_all_vision_workers=mock.Mock(),
            _cancel_perception_worker=mock.Mock(),
            _clear_live_video_state=mock.Mock(),
            _vision_interval_ms=mock.Mock(return_value=1000),
            _capture_desktop_frame=capture,
        )

        AttachmentsVisionController._set_game_vision_capture(controller, True)

        self.assertTrue(game_mode.enabled)
        privacy.set_enabled.assert_called_once_with(True)
        self.assertEqual(timer.interval, 1000)
        self.assertTrue(timer.started)
        vision_service.reset.assert_called_once_with()
        desktop_context.clear.assert_called_once_with()
        capture.assert_called_once_with()

    def test_cancel_vision_worker_uses_the_active_chat_session(self):
        worker = FakeVisionWorker()
        session = SimpleNamespace(_vision_worker=worker)
        service = SimpleNamespace(cancel_frame_session=mock.Mock())
        controller = SimpleNamespace(
            context=SimpleNamespace(
                session=session,
                services=SimpleNamespace(vision_application_service=service),
            ),
            _vision_session_id=AttachmentsVisionController._vision_session_id,
        )

        AttachmentsVisionController._cancel_vision_worker(controller)

        self.assertTrue(worker.cancelled)
        service.cancel_frame_session.assert_called_once_with(
            AttachmentsVisionController._vision_session_id(session)
        )

    def test_cancel_vision_worker_invalidates_only_its_own_session(self):
        worker_a = FakeVisionWorker()
        worker_b = FakeVisionWorker()
        session_a = SimpleNamespace(session_id="session-a", _vision_worker=worker_a)
        session_b = SimpleNamespace(session_id="session-b", _vision_worker=worker_b)
        service = SimpleNamespace(cancel_frame_session=mock.Mock())
        controller = SimpleNamespace(
            context=SimpleNamespace(
                session=session_a,
                services=SimpleNamespace(vision_application_service=service),
            ),
            _vision_session_id=AttachmentsVisionController._vision_session_id,
        )

        AttachmentsVisionController._cancel_vision_worker(controller, session_a)

        self.assertTrue(worker_a.cancelled)
        self.assertFalse(worker_b.cancelled)
        service.cancel_frame_session.assert_called_once_with("session-a")

    def test_closing_session_is_finalized_after_its_worker_has_drained(self):
        session = SimpleNamespace(
            session_id="session-a", status="closing",
            _vision_worker=FakeVisionWorker(running=False),
        )
        cancel = mock.Mock()
        dispose = mock.Mock()
        session_controller = SimpleNamespace(_dispose_chat_session=dispose)
        controller = SimpleNamespace(
            context=SimpleNamespace(
                session=session,
                state=SimpleNamespace(_closing=False),
                services=SimpleNamespace(vision_application_service=SimpleNamespace()),
            ),
            _vision_session_id=lambda target: target.session_id,
            _cancel_vision_worker=cancel,
            feature_controller=lambda name: session_controller,
        )

        AttachmentsVisionController._dispatch_next_vision_job(controller)

        cancel.assert_called_once_with(session)
        dispose.assert_called_once_with(session)

    def test_frame_operation_state_is_not_stored_at_module_scope(self):
        for name in ("_FRAME_SOURCE", "_FRAME_WINDOW_INFO", "_LAST_CAPTURE_STATE"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(vision_module, name))

    def test_each_chat_session_gets_its_own_vision_router(self):
        router_a, router_b = object(), object()
        provider_service = SimpleNamespace(
            create_isolated_router=mock.Mock(side_effect=[router_a, router_b])
        )
        controller = SimpleNamespace(
            context=SimpleNamespace(services=SimpleNamespace(
                provider_application_service=provider_service,
                settings={},
            )),
            theme_for_character=lambda _cid, _profile: "theme",
        )
        controller._create_session_vision_router = lambda target: (
            SessionController._create_session_vision_router(controller, target)
        )
        session_a = SimpleNamespace(
            view=object(), client=object(), vision_router=None, cid="a"
        )
        session_b = SimpleNamespace(
            view=object(), client=object(), vision_router=None, cid="b"
        )
        controller.context.state = SimpleNamespace(
            sessions={"a": session_a, "b": session_b}
        )

        SessionController._ensure_session_ui_resources(controller, session_a, {})
        SessionController._ensure_session_ui_resources(controller, session_b, {})

        self.assertIs(session_a.vision_router, router_a)
        self.assertIs(session_b.vision_router, router_b)
        self.assertIsNot(session_a.vision_router, session_b.vision_router)
        self.assertEqual(provider_service.create_isolated_router.call_count, 2)

    def test_session_router_factory_cannot_reuse_another_sessions_router(self):
        shared_router = object()
        provider_service = SimpleNamespace(
            create_isolated_router=mock.Mock(return_value=shared_router)
        )
        controller = SimpleNamespace(
            context=SimpleNamespace(
                services=SimpleNamespace(
                    provider_application_service=provider_service,
                    settings={},
                ),
            ),
            theme_for_character=lambda _cid, _profile: "theme",
        )
        session_a = SimpleNamespace(
            view=object(), client=object(), vision_router=None, cid="a"
        )
        session_b = SimpleNamespace(
            view=object(), client=object(), vision_router=None, cid="b"
        )
        controller.context.state = SimpleNamespace(
            sessions={"a": session_a, "b": session_b}
        )
        controller._create_session_vision_router = lambda target: (
            SessionController._create_session_vision_router(controller, target)
        )

        SessionController._ensure_session_ui_resources(controller, session_a, {})
        with self.assertRaisesRegex(RuntimeError, "another Session"):
            SessionController._ensure_session_ui_resources(controller, session_b, {})

        self.assertIs(session_a.vision_router, shared_router)
        self.assertIsNone(session_b.vision_router)

    def test_result_from_another_session_is_rejected_before_consumption(self):
        service = SimpleNamespace(frame_context_is_current=mock.Mock(return_value=True))
        owner = SimpleNamespace(
            session_id="session-b",
            _vision_frame_context=None,
        )
        context = SimpleNamespace(
            session=owner,
            services=SimpleNamespace(vision_application_service=service),
        )
        controller = SimpleNamespace(
            context=context,
            _vision_session_id=AttachmentsVisionController._vision_session_id,
        )
        frame_context = VisionFrameOrchestrator().create_context("session-a", "desktop")

        AttachmentsVisionController._on_game_vision_result(
            controller, True, "stale observation", 10, frame_context
        )

        service.frame_context_is_current.assert_not_called()
        self.assertIsNone(owner._vision_frame_context)

    def test_image_route_is_selected_inside_role_and_kept_as_preference(self):
        router = FakeRouter()
        worker = ProbeWorker(
            router,
            [{"role": "user", "content": "این عکس چیست؟", "images": [{"b64": "AA=="}]}],
            "prompt",
            0.2,
            role="answer",
            route_id="text-route",
        )
        result = []
        worker.finished_ok.connect(result.append)
        worker.run()
        self.assertEqual(result, [{"answer": "ok"}])
        self.assertEqual(
            router.events,
            ["role-enter", "vision-select", "vision-enter", "request", "vision-exit", "role-exit"],
        )

    def test_detail_image_request_selects_heavy_vision_route(self):
        router = FakeRouter()
        worker = ProbeWorker(
            router,
            [{"role": "user", "content": "لطفاً متن ریز منو را بخوان", "images": [{"b64": "AA=="}]}],
            "prompt",
            0.2,
            role="answer",
            route_id="text-route",
        )
        worker.run()
        self.assertTrue(router.heavy_vision)

    def test_image_request_fails_closed_when_no_vision_route_exists(self):
        router = FakeRouter(vision_route=None)
        worker = StreamWorker(
            router,
            [{"role": "user", "content": "تحلیل کن", "images": [{"b64": "AA=="}]}],
            "prompt",
            0.2,
            role="answer",
            route_id="text-route",
        )
        errors = []
        worker.failed.connect(errors.append)
        worker.run()
        self.assertEqual(len(errors), 1)
        self.assertIn("Vision", errors[0])
        self.assertEqual(router.events, ["role-enter", "vision-select", "role-exit"])

    def test_ollama_vision_capability_cache_is_scoped_to_server_and_model(self):
        settings = helpers.fresh_settings()
        router = HybridRouter(settings)
        route = {"provider": "ollama", "model": "custom-local-model"}

        def client_with_capabilities(capabilities):
            response = SimpleNamespace(status_code=200, json=lambda: {"capabilities": capabilities})
            return SimpleNamespace(model="custom-local-model", _post=lambda *args: response)

        settings["ollama_url"] = "http://ollama-one:11434"
        with mock.patch.object(
            router,
            "_make_provider",
            side_effect=[client_with_capabilities(["completion", "vision"]),
                         client_with_capabilities(["completion"])],
        ) as make_provider:
            self.assertTrue(router._route_supports_vision(route, {}))
            settings["ollama_url"] = "http://ollama-two:11434"
            self.assertFalse(router._route_supports_vision(route, {}))
            self.assertEqual(make_provider.call_count, 2)

    def test_ollama_unavailable_does_not_cache_a_negative_capability(self):
        settings = helpers.fresh_settings()
        router = HybridRouter(settings)
        route = {"provider": "ollama", "model": "custom-local-model"}
        failed_client = SimpleNamespace(
            model="custom-local-model",
            _post=mock.Mock(side_effect=ConnectionError("offline")),
        )
        good_response = SimpleNamespace(status_code=200, json=lambda: {"capabilities": ["vision"]})
        good_client = SimpleNamespace(model="custom-local-model", _post=lambda *args: good_response)
        with mock.patch.object(router, "_make_provider", side_effect=[failed_client, good_client]) as make_provider:
            self.assertFalse(router._route_supports_vision(route, {}))
            self.assertTrue(router._route_supports_vision(route, {}))
            self.assertEqual(make_provider.call_count, 2)

    def test_embedding_models_are_not_misclassified_as_vision_models(self):
        settings = helpers.fresh_settings()
        router = HybridRouter(settings)
        route = {"provider": "gemini", "model": "gemini-embedding-001"}
        self.assertFalse(router._route_supports_vision(route, {}))

    def test_text_only_request_does_not_enter_vision_scope(self):
        router = FakeRouter()
        worker = StreamWorker(
            router,
            [{"role": "user", "content": "سلام"}],
            "prompt",
            0.2,
            role="answer",
            route_id="text-route",
        )
        result = []
        worker.finished_ok.connect(result.append)
        worker._run_request = lambda: {"answer": "text"}
        worker.run()
        self.assertEqual(result, [{"answer": "text"}])
        self.assertEqual(router.events, ["role-enter", "role-exit"])


if __name__ == "__main__":
    unittest.main()
