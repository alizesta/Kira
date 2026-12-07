"""Voice, Gemini Live, microphone, and speaker lifecycle mixin for RuntimeController."""
from PySide6.QtCore import QTimer, Slot

from .main_window_runtime_support import (
    Listener,
    QApplication,
    QTextCursor,
    message_html,
    save_settings,
    time,
)


class RuntimeVoiceMixin:
    """Voice input/output, Gemini Live worker, and wake-word handlers."""

    def set_voice_enabled(self, on):
        self.context.services.settings["speak_replies"] = bool(on)
        controls = [self.context.views.voice_btn]
        # The voice settings page is lazy-created. Toggling voice replies must
        # not force that page to exist or fail when it has not been opened yet.
        voice_page = getattr(self.context.views, "voice_page", None)
        speak_chk = getattr(voice_page, "speak_chk", None) if voice_page is not None else None
        if speak_chk is not None:
            controls.append(speak_chk)
        for widget in controls:
            previous = widget.blockSignals(True)
            try:
                widget.setChecked(bool(on))
            finally:
                widget.blockSignals(previous)
        save_settings(self.context.services.settings)
        self.context.views.voice_btn.setToolTip(
            "پاسخ صوتی روشن است؛ Kira با صدا پاسخ می‌دهد."
            if on else "پاسخ صوتی خاموش است؛ Kira فقط متنی پاسخ می‌دهد."
        )
        icon = self.context.views.voice_btn.property(
            "voiceOnIcon" if on else "voiceOffIcon"
        )
        if icon is not None:
            self.context.views.voice_btn.setIcon(icon)
        if not on:
            self.safe_stop_speaker()

    def on_stop_clicked(self):
        if self.context.services.voice_application_service.is_speaking():
            self.context.adapters.director.event("user_interrupt")
        self.safe_stop_speaker()

    @Slot()
    def on_speech_started(self):
        self.context.adapters.director.event("tts_started")           # real audio playback has begun
        self.context.services.voice_application_service.begin_speaking()
        self.feature_controller("session").set_status("st_speaking")

    @Slot()
    def on_speech_finished(self):
        self.context.adapters.director.event("tts_stopped")           # playback ended or was stopped
        self.context.services.voice_application_service.end_speaking()
        QTimer.singleShot(500, self.unmute)
        if self.context.listener:
            self.on_listener_state("listening")
        else:
            self.feature_controller("session").set_status("st_ready")

    @Slot(float)
    def _on_kira_level(self, level):
        if self.context.listener:
            self.context.listener.kira_level = float(level)

    @Slot()
    def on_user_barge_in(self):
        """The person started talking over Kira: she stops at once, and what they say is still heard as the next message."""
        if self.context.services.voice_application_service.is_speaking():
            self.context.adapters.director.event("user_interrupt")
        self.safe_stop_speaker()

    def unmute(self):
        self.context.services.voice_application_service.unmute_if_idle()

    def _sync_voice_mode_badge(self, state=None):
        """Show the active audio transport, not just whether a microphone is open."""
        badge = getattr(self.context.views, "voice_mode_badge", None)
        if badge is None:
            return
        mode = getattr(self, "_voice_mode", "idle")
        if mode == "gemini_connecting":
            text = "در حال اتصال · Gemini Live"
            tip = "در حال برقراری WebSocket صوتی با Gemini Live."
        elif mode == "gemini_live":
            text = "در حال گوش‌دادن · Gemini Live"
            tip = "میکروفن به‌صورت زنده به Gemini Live متصل است؛ صدای پاسخ نیز مستقیم پخش می‌شود."
        elif mode in ("local_fallback", "local_primary"):
            if state == "hearing":
                text = "در حال شنیدن گفتار · STT محلی"
            elif state == "transcribing":
                text = "در حال تبدیل گفتار · STT محلی"
            elif state == "loading":
                text = "در حال آماده‌سازی STT محلی…"
            else:
                text = "در حال گوش‌دادن · STT محلی"
            local_asr_name = self.context.services.voice_application_service.asr_manager.selected_engine_label(
                self.context.services.settings
            )
            tip = (f"اتصال Gemini Live قطع شد؛ مسیر محلی {local_asr_name} → مدل چت → Piper فعال است."
                   if mode == "local_fallback" else
                   f"میکروفن → {local_asr_name} → مدل چت → Piper.")
        elif mode == "local_stt":
            if state == "transcribing":
                text = "در حال تبدیل گفتار · STT محلی"
            elif state == "hearing":
                text = "در حال شنیدن گفتار · STT محلی"
            elif state == "loading":
                text = "آماده‌سازی STT محلی…"
            else:
                text = "در حال گوش‌دادن · STT محلی"
            local_asr_name = self.context.services.voice_application_service.asr_manager.selected_engine_label(
                self.context.services.settings
            )
            tip = f"مسیر فعال: میکروفن → {local_asr_name} → مدل چت → Piper."
        elif self.context.views.mic_btn.isChecked():
            text = "میکروفن فعال · STT محلی"
            tip = "ورودی گفتار از مسیر محلی STT استفاده می‌کند."
        else:
            text = "میکروفن خاموش"
            tip = "میکروفن غیرفعال است."
        badge.setText(text)
        badge.setProperty("voiceMode", mode)
        badge.setToolTip(tip)

    def _sync_live_toggle(self, enabled):
        page = getattr(self.context.views, "voice_page", None)
        toggle = getattr(page, "live_toggle", None) if page is not None else None
        if toggle is not None:
            previous = toggle.blockSignals(True)
            toggle.setChecked(bool(enabled))
            toggle.blockSignals(previous)
            if enabled:
                toggle.setText("توقف مکالمه صوتی")
            else:
                toggle.setText(
                    "شروع مکالمه محلی"
                    if page is not None and page.voice_engine.currentData() == "local"
                    else "شروع مکالمه صوتی Gemini"
                )
        self._sync_voice_mode_badge()

    def _set_mic_checked(self, enabled):
        mic = self.context.views.mic_btn
        previous = mic.blockSignals(True)
        mic.setChecked(bool(enabled))
        mic.blockSignals(previous)

    def _selected_gemini_key(self):
        from ..gemini_live import resolve_google_api_key
        page = self.context.views.voice_page
        if not str(page.gemini_provider.currentData() or "").strip():
            page.refresh_gemini_providers(self.context.services.settings)
        provider_id = str(page.gemini_provider.currentData() or "").strip()
        self.context.services.settings["gemini_live_provider"] = provider_id
        self.save_now()
        return resolve_google_api_key(self.context.services.settings, provider_id)

    def set_voice_route(self, route, reason="selected from Web Voice page"):
        """Start the selected route through the existing single-owner desktop controller."""
        selected = str(route or "").strip().casefold()
        if selected not in {"local", "gemini_live"}:
            raise ValueError("route must be 'local' or 'gemini_live'")
        if getattr(self, "_voice_session_requested", False) or str(getattr(self, "_voice_mode", "idle")) not in {"", "idle"}:
            raise RuntimeError("Stop the active Voice route before starting another route.")

        page = getattr(self.context.views, "voice_page", None)
        if page is None:
            raise RuntimeError("The desktop Voice controls have not been composed.")
        voice_service = self.context.services.voice_application_service
        speaking = getattr(voice_service, "is_speaking", None)
        if callable(speaking) and speaking():
            raise RuntimeError("Wait until speech playback has finished before starting a Voice route.")
        backend = voice_service.backend
        mic_test = getattr(backend, "_mic_test_listener", None)
        is_running = getattr(mic_test, "isRunning", None)
        if not callable(is_running):
            is_running = getattr(mic_test, "is_running", None)
        if callable(is_running):
            try:
                if is_running():
                    raise RuntimeError("Stop the microphone test and wait for its Stopped event before starting a route.")
            except RuntimeError:
                raise
        elif mic_test is not None:
            raise RuntimeError("The microphone test is still releasing its device.")

        def set_combo(combo, value):
            if combo is None:
                return
            previous = combo.blockSignals(True)
            try:
                index = combo.findData(value)
                if index >= 0:
                    combo.setCurrentIndex(index)
                elif callable(getattr(combo, "setCurrentText", None)):
                    combo.setCurrentText(str(value or ""))
            finally:
                combo.blockSignals(previous)

        def set_checked(widget, value):
            if widget is None:
                return
            previous = widget.blockSignals(True)
            try:
                widget.setChecked(bool(value))
            finally:
                widget.blockSignals(previous)

        settings = self.context.services.settings
        set_combo(getattr(page, "voice_engine", None), selected)
        set_combo(getattr(page, "gemini_voice", None), settings.get("gemini_voice", "Zephyr"))
        set_combo(getattr(page, "tts_backend", None), settings.get("default_tts_backend", "piper"))
        if getattr(page, "gemini_model", None) is not None:
            model = str(settings.get("gemini_live_model") or "")
            if model:
                page.gemini_model.setCurrentText(model)
        refresh_providers = getattr(page, "refresh_gemini_providers", None)
        if callable(refresh_providers):
            refresh_providers(settings)
        set_combo(getattr(page, "gemini_provider", None), settings.get("gemini_live_provider", ""))
        set_checked(getattr(page, "local_fallback_chk", None), settings.get("voice_local_fallback", False))
        set_checked(getattr(page, "real_time_asr_chk", None), settings.get("realtime_asr_enabled", True))

        self.set_live_listening(True)
        if not getattr(self, "_voice_session_requested", False):
            raise RuntimeError("The selected Voice route could not start; review its Core error state.")
        state = backend.route_state()
        return {
            "route": str(getattr(state, "route", selected) or selected),
            "reason": str(getattr(state, "reason", "") or reason or ""),
            "mode": str(getattr(self, "_voice_mode", "unknown") or "unknown"),
        }

    def stop_voice_route(self):
        """Stop the existing Local or Gemini Live session without releasing the service."""
        self.set_live_listening(False)
        state = self.context.services.voice_application_service.backend.route_state()
        return {
            "stopped": True,
            "route": str(getattr(state, "route", "") or ""),
            "mode": str(getattr(self, "_voice_mode", "idle") or "idle"),
        }

    def _record_voice_route(self, route, reason=""):
        """Publish the active route through the typed Voice facade."""
        service = getattr(self.context.services, "voice_application_service", None)
        backend = getattr(service, "backend", None)
        set_route = getattr(backend, "record_route_state", None)
        if callable(set_route):
            try:
                return set_route(route, reason)
            except Exception as exc:
                self.feature_controller("session").on_voice_error(
                    f"ثبت مسیر صوتی ناموفق بود: {type(exc).__name__}: {exc}"
                )
        return None

    def _start_local_voice_fallback(self, reason="", *, fallback=True):
        """Start the existing local STT/chat/Piper path as fallback or selected primary."""
        if not getattr(self, "_voice_session_requested", False):
            return
        if not bool(self.context.services.settings.get("realtime_asr_enabled", True)):
            self._voice_session_requested = False
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            self.feature_controller("session").on_voice_error(
                "تشخیص زنده‌ی محلی (Real-time ASR) خاموش است؛ برای تست مدل از گزینه «تست شنوا با فایل WAV» استفاده کن."
            )
            return
        fallback_enabled = self.context.views.voice_page.local_fallback_chk.isChecked()
        if fallback and not fallback_enabled:
            self._voice_session_requested = False
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            self.feature_controller("session").on_voice_error(
                "اتصال Gemini Live برقرار نشد و مسیر پشتیبان محلی غیرفعال است."
                + (f" جزئیات: {reason}" if reason else "")
            )
            return
        self._voice_mode = "local_fallback" if fallback else "local_primary"
        self._set_mic_checked(True)
        try:
            self.start_listener()
            self._record_voice_route(
                "local",
                reason or ("Gemini Live fallback" if fallback else "user selected Local"),
            )
            self._sync_live_toggle(True)
            self._sync_voice_mode_badge()
            message = ("اتصال Gemini Live قطع شد؛ مکالمه به STT/TTS محلی منتقل شد."
                       if fallback else "مکالمه صوتی محلی فعال شد.")
            if reason and fallback:
                message += f" ({reason})"
            self.feature_controller("session").add_chat("system", "🎙️ " + message)
        except Exception as exc:
            self._voice_session_requested = False
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            self.feature_controller("session").on_voice_error(
                f"شروع مسیر پشتیبان محلی ناموفق بود: {type(exc).__name__}: {exc}"
            )

    def is_gemini_live_ready(self):
        worker = getattr(self, "_gemini_worker", None)
        return bool(
            getattr(self, "_voice_session_requested", False)
            and getattr(self, "_voice_mode", "") == "gemini_live"
            and worker is not None and worker.isRunning() and worker.video_ready
        )

    def send_gemini_video_frame(self, jpeg: bytes) -> bool:
        worker = getattr(self, "_gemini_worker", None)
        if not self.is_gemini_live_ready() or worker is None:
            return False
        return worker.send_video_frame(jpeg)

    def clear_gemini_video_frames(self) -> None:
        worker = getattr(self, "_gemini_worker", None)
        if worker is not None:
            worker.clear_video_frames()

    def _on_gemini_audio_playback(self, speaking):
        worker = self.sender()
        if worker is not None and worker is not getattr(self, "_gemini_worker", None):
            return
        self.context.adapters.director.event("tts_started" if speaking else "tts_stopped")
        if not speaking and getattr(self, "_voice_mode", "") == "gemini_live":
            self.context.adapters.director.event("listening_started")

    def _on_gemini_state(self, state):
        worker = self.sender()
        if worker is not None and worker is not getattr(self, "_gemini_worker", None):
            return
        if state == "gemini_connecting":
            self._voice_mode = "gemini_connecting"
            self.context.adapters.director.event("listening_stopped")
        elif state == "gemini_live":
            self._voice_mode = "gemini_live"
            self.context.adapters.director.event("listening_started")
            self.feature_controller("attachments_vision").set_live_video_active(True)
        elif state == "stopped":
            self.context.adapters.director.event("listening_stopped")
            self.feature_controller("attachments_vision").set_live_video_active(False)
        self._sync_voice_mode_badge()
        self.update_engine_label()

    def _on_gemini_transcript(self, role, text):
        worker = self.sender()
        if worker is not None and worker is not getattr(self, "_gemini_worker", None):
            return
        value = str(text or "").strip()
        if value and not self.context.state._closing:
            self.feature_controller("session").add_chat(
                "user" if role == "user" else "assistant", value
            )

    def _on_gemini_failed(self, message):
        worker = self.sender()
        if worker is not None and worker is not getattr(self, "_gemini_worker", None):
            return
        self._gemini_failure = str(message or "اتصال Gemini Live قطع شد.")
        self._voice_mode = "gemini_connecting"
        self._sync_voice_mode_badge()

    def _on_gemini_worker_finished(self):
        worker = self.sender()
        if worker is None:
            return
        if worker is not getattr(self, "_gemini_worker", None):
            worker.deleteLater()
            return
        self._gemini_worker = None
        try:
            worker.deleteLater()
        except RuntimeError:
            pass
        failure, self._gemini_failure = getattr(self, "_gemini_failure", ""), ""
        if self.context.state._closing:
            return
        if getattr(self, "_voice_session_requested", False) and failure:
            self._start_local_voice_fallback(failure)
        elif not getattr(self, "_voice_session_requested", False):
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
        elif getattr(self, "_voice_session_requested", False) and not failure:
            self._start_local_voice_fallback("نشست Gemini بدون خطای مشخص بسته شد")

    def _launch_gemini_live_worker(self):
        if not getattr(self, "_voice_session_requested", False) or self.context.state._closing:
            return
        page = self.context.views.voice_page
        try:
            from ..gemini_live import GeminiLiveWorker, build_live_system_instruction
            api_key = self._selected_gemini_key()
            if not api_key:
                self._start_local_voice_fallback("کلید معتبر Google AI در بخش اتصالات انتخاب نشده است")
                return
            # Local output and Gemini Live use the same exclusive process owner.
            # Release Local playback through the backend before Live opens the devices.
            backend = self.context.services.voice_application_service.backend
            backend.release_output_for_live_route()
            interval_seconds, max_frames_per_minute = self.feature_controller(
                "attachments_vision"
            ).live_video_budget()
            vision_guidance = (
                "LIVE EYE VISION COMPANION: You receive occasional JPEG snapshots from only the monitor "
                "the user explicitly selected (or the foreground-window monitor in automatic mode). Capture "
                "starts only after the user manually enables Eye Mode. "
                f"Frames arrive on meaningful visual changes, at least {interval_seconds:g} seconds apart, "
                f"and no more than {max_frames_per_minute} times in any rolling 60-second window. "
                "Treat the screen as a shared environment, not as a prompt that must be narrated on every frame. "
                "When a clearly meaningful event appears—such as a new app or dialog, visible error, completed "
                "step, useful progress, an important message, or a notable game moment—proactively make one "
                "brief, natural observation or ask a relevant question. Do not wait for the user to ask what "
                "is on screen. Ignore cursor movement, routine scrolling, repeated content and other trivial "
                "changes. Do not talk over the user's speech; prioritize listening and comment at a natural "
                "pause. Use only received frames, never invent unseen details, and never imply another monitor "
                "or hidden window is visible. If nothing useful changed, stay quiet."
            )
            worker = GeminiLiveWorker(
                api_key=api_key,
                model=page.gemini_model.currentText().strip() or "gemini-3.8-live",
                settings=self.context.services.settings,
                system_instruction=build_live_system_instruction(
                    self.context.services.settings,
                    vision_guidance=vision_guidance,
                ),
                parent=self.window,
            )
            self._gemini_worker = worker
            worker.state_changed.connect(self._on_gemini_state)
            worker.audio_playback_changed.connect(self._on_gemini_audio_playback)
            worker.audio_level.connect(self.context.adapters.animator.set_mouth_target)
            worker.transcript.connect(self._on_gemini_transcript)
            worker.failed.connect(self._on_gemini_failed)
            worker.finished.connect(self._on_gemini_worker_finished)
            backend.run_controller_command(
                "gemini_live_start", worker.start, route="gemini_live"
            )
        except Exception as exc:
            self._gemini_failure = f"{type(exc).__name__}: {exc}"
            self._start_local_voice_fallback(self._gemini_failure)

    def set_live_listening(self, enabled):
        """Gemini Live is primary; local STT + Piper is only the configured fallback."""
        if self.context.state._closing:
            self._voice_session_requested = False
            self._pending_gemini_start = False
            self._sync_live_toggle(False)
            return
        if not enabled:
            self.context.adapters.director.event("listening_stopped")
            self._voice_session_requested = False
            self._pending_gemini_start = False
            self.feature_controller("attachments_vision").set_live_video_active(False)
            worker = getattr(self, "_gemini_worker", None)
            if worker is not None and worker.isRunning():
                backend = self.context.services.voice_application_service.backend
                try:
                    backend.run_controller_command(
                        "gemini_live_stop", worker.stop, route="gemini_live"
                    )
                except Exception as exc:
                    self.feature_controller("session").on_voice_error(
                        f"توقف Gemini Live ناموفق بود: {type(exc).__name__}: {exc}"
                    )
            if getattr(self, "_voice_mode", "") in ("local_fallback", "local_primary", "local_stt"):
                self.stop_listener()
            wake = self.context.views.wake_btn
            if wake.isChecked():
                previous = wake.blockSignals(True)
                wake.setChecked(False)
                wake.blockSignals(previous)
                self.context.views.wake_timer.stop()
                self.context.state.awake = False
                self.context.adapters.animator.set_sleeping(False)
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            self.update_engine_label()
            return

        self._voice_session_requested = True
        wake = self.context.views.wake_btn
        if wake.isChecked():
            previous = wake.blockSignals(True)
            wake.setChecked(False)
            wake.blockSignals(previous)
            self.context.views.wake_timer.stop()
            self.context.state.awake = False
            self.context.adapters.animator.set_sleeping(False)
        self.set_voice_enabled(True)
        self.feature_controller("voice_settings").collect_voice_settings()
        self.save_now()

        page = self.context.views.voice_page
        selected_engine = str(page.voice_engine.currentData() or "gemini_live")
        if selected_engine == "local" and not bool(
            self.context.services.settings.get("realtime_asr_enabled", True)
        ):
            self._voice_session_requested = False
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            self.feature_controller("session").on_voice_error(
                "Real-time ASR خاموش است؛ ابتدا آن را در تنظیمات میکروفن روشن کن یا از تست فایل WAV استفاده کن."
            )
            return
        if selected_engine == "local":
            self._start_local_voice_fallback(fallback=False)
            return

        if getattr(self, "_gemini_worker", None) is not None:
            if self._gemini_worker.isRunning():
                self._sync_live_toggle(True)
                return
            self._gemini_worker = None

        # Stop any local listener first. Its device handle must be released before
        # the Gemini worker opens its own full-duplex PortAudio streams.
        service = self.context.services.voice_application_service
        if service.listener is not None:
            self.stop_listener()
        self._set_mic_checked(True)
        self._voice_mode = "gemini_connecting"
        self._gemini_failure = ""
        self._sync_live_toggle(True)
        self._sync_voice_mode_badge()
        stopping = service.stopping_listener
        if stopping is not None and stopping.is_running():
            # A queued local-listener restart must not race the Gemini audio streams.
            service.restart_after_stop = False
            self._pending_gemini_start = True
            return
        self._pending_gemini_start = False
        self._record_voice_route("gemini_live", "user selected Gemini Live")
        self._launch_gemini_live_worker()

    def set_realtime_asr(self, enabled):
        """Enable/disable only local microphone ASR; Gemini Live and WAV tests are independent."""
        value = bool(enabled)
        self.context.services.settings["realtime_asr_enabled"] = value
        self.save_now()
        if value:
            return
        if getattr(self, "_voice_mode", "") in ("local_fallback", "local_primary", "local_stt"):
            self._voice_session_requested = False
            self._pending_gemini_start = False
            self.stop_listener()
            self._voice_mode = "idle"
            self._set_mic_checked(False)
            self._sync_live_toggle(False)
            if self.context.views.wake_btn.isChecked():
                wake = self.context.views.wake_btn
                previous = wake.blockSignals(True)
                wake.setChecked(False)
                wake.blockSignals(previous)
                self.context.views.wake_timer.stop()
                self.context.state.awake = False
                self.context.adapters.animator.set_sleeping(False)
            self._sync_voice_mode_badge()
        self.feature_controller("voice_settings").stop_local_stt_test(update_ui=False)
        if not value:
            self.feature_controller("session").add_chat(
                "system",
                "Real-time ASR محلی خاموش شد؛ تست آفلاین فایل WAV همچنان قابل استفاده است."
            )

    def toggle_mic(self, enabled=None):
        """The home microphone button starts/stops the configured primary voice engine."""
        if enabled is None:
            enabled = self.context.views.mic_btn.isChecked()
        self.set_live_listening(bool(enabled))

    def _create_voice_listener(self):
        return Listener(
            self.context.services.settings["whisper_model"],
            self.context.services.settings["stt_language"],
            self,
            sensitivity=self.context.services.settings.get("mic_sensitivity", 100),
            barge_in=self.context.services.settings.get("barge_in", True),
            settings=self.context.services.settings,
            asr_manager=self.context.services.voice_application_service.asr_manager,
        )

    def start_listener(self):
        if not bool(self.context.services.settings.get("realtime_asr_enabled", True)):
            return
        self.context.services.voice_application_service.backend.start_capture()

    def stop_listener(self):
        self.context.adapters.director.event("listening_stopped")
        self._clear_voice_preview()
        self.context.services.voice_application_service.backend.stop_capture()
        self.feature_controller("session").set_status("st_ready")
        self.update_engine_label()

    @Slot(object, bool, bool)
    def _on_voice_listener_finished(self, listener, was_current, restart_requested):
        if was_current:
            # A local listener may be closing specifically to hand the audio
            # device to Gemini Live. Do not let its finished signal undo the
            # user's still-active microphone request or the pending handoff.
            pending_gemini = bool(
                getattr(self, "_pending_gemini_start", False)
                and getattr(self, "_voice_session_requested", False)
            )
            keep_listening = pending_gemini or (
                restart_requested and self.context.views.mic_btn.isChecked()
            )
            if not keep_listening and not restart_requested and getattr(self, "_voice_mode", "") in ("local_fallback", "local_primary"):
                self._voice_session_requested = False
                self._voice_mode = "idle"
            self._set_mic_checked(keep_listening)
            self._sync_live_toggle(keep_listening)
            self._sync_voice_mode_badge()
        self.update_engine_label()
        if getattr(self, "_pending_gemini_start", False) and getattr(self, "_voice_session_requested", False) and not self.context.state._closing:
            self._pending_gemini_start = False
            QTimer.singleShot(0, self._launch_gemini_live_worker)
        if self.context.state._closing:
            return
        if restart_requested and self.context.views.mic_btn.isChecked():
            QTimer.singleShot(0, self.start_listener)
        elif was_current:
            self.feature_controller("session").set_status("st_ready")

    def _clear_voice_preview(self):
        """Remove the temporary, revisable user bubble without touching saved chat history."""
        position = getattr(self.context.session, "_voice_preview_pos", None)
        view = getattr(self.context.session, "view", None)
        if position is not None and view is not None:
            cursor = QTextCursor(view.document())
            cursor.setPosition(position)
            cursor.movePosition(QTextCursor.End, QTextCursor.KeepAnchor)
            cursor.removeSelectedText()
        self.context.session._voice_preview_pos = None

    @Slot(str)
    def on_voice_partial(self, text):
        """Render the newest full Shenava hypothesis; later hypotheses replace, not append to, it."""
        if self.context.state._closing:
            return
        value = str(text or "").strip()
        if not value:
            self._clear_voice_preview()
            return
        view = self.context.session.view
        if view is None:
            return
        position = getattr(self.context.session, "_voice_preview_pos", None)
        if position is None:
            position = max(0, view.document().characterCount() - 1)
            self.context.session._voice_preview_pos = position
        cursor = QTextCursor(view.document())
        cursor.setPosition(position)
        cursor.movePosition(QTextCursor.End, QTextCursor.KeepAnchor)
        cursor.removeSelectedText()
        if position > 0:
            cursor.insertBlock()
        name = self.feature_controller("session").t("you")
        ui_dir = "rtl" if self.context.services.settings.get("ui_lang", "fa") == "fa" else "ltr"
        html = message_html(
            "user", name, value, ui_dir,
            accent=self.feature_controller("session").accent(),
        )
        cursor.insertHtml(html)
        bar = view.verticalScrollBar()
        bar.setValue(bar.maximum())

    @Slot(str)
    def on_listener_error(self, msg):
        self._clear_voice_preview()
        if getattr(self, "_voice_mode", "") in ("local_fallback", "local_primary"):
            self._voice_session_requested = False
            self._voice_mode = "idle"
        self.feature_controller("session").add_chat("error", msg)
        self.context.views.mic_btn.setChecked(False)
        self._sync_live_toggle(False)
        self._sync_voice_mode_badge()
        if self.context.views.wake_btn.isChecked():
            self.context.views.wake_btn.setChecked(False)
            self.context.adapters.animator.set_sleeping(False)
            self.context.views.wake_timer.stop()
        # Keep the worker owned until its stream has closed; stop() is non-blocking.
        self.stop_listener()

    @Slot(str)
    def on_listener_state(self, state):
        if getattr(self, "_voice_mode", "") not in ("local_fallback", "local_primary", "gemini_live", "gemini_connecting"):
            self._voice_mode = "local_stt"
        self._sync_voice_mode_badge(state)
        if state in ("listening", "hearing"):
            if self.context.views.wake_btn.isChecked() and not self.context.state.awake:
                self.context.adapters.director.event("listening_stopped")
            else:
                self.context.adapters.director.event("listening_started")
            if state == "listening":
                self.update_engine_label()
                self.feature_controller("session").set_status("st_sleeping" if (self.context.views.wake_btn.isChecked() and not self.context.state.awake) else "st_listening")
            else:
                self.feature_controller("session").set_status("st_hearing")
        else:
            self.context.adapters.director.event("listening_stopped")
            self.feature_controller("session").set_status({"loading": "st_loading", "transcribing": "st_transcribing"}.get(state, "st_ready"))

    def update_engine_label(self):
        # The voice settings page is built lazily when its tab is first opened.
        # Startup retranslation and early audio callbacks can run before it exists.
        page = getattr(self.context.views, "voice_page", None)
        engine_label = getattr(page, "engine_lbl", None) if page is not None else None
        if engine_label is None:
            return

        mode = getattr(self, "_voice_mode", "idle")
        if mode == "gemini_connecting":
            engine_label.setText("Gemini Live · در حال اتصال")
            return
        if mode == "gemini_live":
            engine_label.setText("Gemini Live · Cloud")
            return
        listener = self.context.listener
        if listener is not None and listener.isRunning():
            engine_name = str(getattr(listener, "engine_name", "") or "").strip()
            label = f"{engine_name} · Local" if engine_name else "STT محلی"
        else:
            label = "—"
        engine_label.setText(label)

    def toggle_wake(self):
        if (
            self.context.views.wake_btn.isChecked()
            and not bool(self.context.services.settings.get("realtime_asr_enabled", True))
        ):
            wake = self.context.views.wake_btn
            previous = wake.blockSignals(True)
            wake.setChecked(False)
            wake.blockSignals(previous)
            self.feature_controller("session").on_voice_error(
                "برای حالت بیدارباش، Real-time ASR باید روشن باشد."
            )
            return
        if self.context.views.wake_btn.isChecked():
            if not self.context.views.mic_btn.isChecked():
                self.context.views.mic_btn.setChecked(True)
                self.start_listener()
            self.go_sleep()
        else:
            self.context.views.wake_timer.stop()
            self.context.state.awake = False
            self.context.adapters.animator.set_sleeping(False)

    def go_sleep(self):
        self.context.views.wake_timer.stop()
        self.context.state.awake = False
        if self.context.views.wake_btn.isChecked():
            self.context.adapters.animator.set_sleeping(True)
            self.on_listener_state("listening")

    def wake_up(self):
        self.context.state.awake = True
        self.context.adapters.animator.set_sleeping(False)
        self.context.adapters.animator.set_expression("happy", hold=2)
        self.context.views.wake_timer.start(int(self.context.services.settings["wake_timeout"]) * 1000)

    @Slot(str)
    def on_heard(self, text):
        self._clear_voice_preview()
        self.context.adapters.animator.touch()
        decision = self.context.services.voice_application_service.interpret_transcript(
            text,
            wake_enabled=self.context.views.wake_btn.isChecked(),
            awake=self.context.state.awake,
        )
        if decision.action == "ignore":
            return
        if decision.action == "wake_only":
            self.wake_up()
            self.reply_local(self.feature_controller("session").t("yes"))
            return
        if decision.action == "wake_submit":
            self.wake_up()
            text = decision.text
        elif decision.action == "sleep":
            self.feature_controller("session").add_chat("user", text)
            self.go_sleep()
            self.say(self.feature_controller("session").t("night"))
            return
        elif decision.action == "stop":
            if self.context.views.wake_btn.isChecked() and self.context.state.awake:
                self.context.views.wake_timer.start(int(self.context.services.settings["wake_timeout"]) * 1000)
            self.safe_stop_speaker()
            try:                                              # the spoken "stop" also ends the running Harness turn
                self.context.services.tool_agent.request_cancel(self.context.state.cur.cid)
            except Exception:                                  # noqa: BLE001 - stopping the voice must never raise
                pass
            return
        elif self.context.views.wake_btn.isChecked() and self.context.state.awake:
            self.context.views.wake_timer.start(int(self.context.services.settings["wake_timeout"]) * 1000)
        self.context.session._voice_next = True
        self.feature_controller("chat").submit(text)

    # ---------- companion window ----------
