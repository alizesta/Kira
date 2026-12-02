"""Hybrid AI router: route selection, failover, cooldowns, streaming and speed metrics."""
from __future__ import annotations

import contextlib
import contextvars
import hashlib
import json
import re
import threading
import time
import uuid
from collections import deque
from datetime import datetime, timedelta, timezone
from pathlib import Path
import requests

from . import routes as route_model
from .app.detected_capabilities import DetectedCapabilities
from .request_trace import (trace as request_trace, gemini_trace, set_request_id as set_trace_request_id,
                            reset_request_id as reset_trace_request_id)
from .leak_guard import LeakGuard, clean_final
from .route_policy import RoutePolicyEngine, normalize_network_policy, prioritize_heavy_vision
from .ollama_client import OllamaClient, OllamaError
from .provider_execution import CancellationToken
from .provider_retry_policy import ProviderRetryPolicy
from .retry_utils import run_with_retry
from .provider_runtime_state import ProviderRuntimeState
from .hybrid_providers import (  # noqa: F401 - re-exported for backward compatibility
    COOLDOWN_CONFIG,
    COOLDOWN_RATE_LIMIT,
    COOLDOWN_TRANSIENT,
    METRICS_KEEP,
    PROVIDER_CLASSES,
    PROVIDER_REGISTRY,
    BaseProvider,
    CloudflareProvider,
    CustomOpenAIProvider,
    GroqProvider,
    MistralProvider,
    OpenAICompatibleProvider,
    OpenRouterProvider,
    ProgressBody,
    ProviderError,
    ProviderRegistry,
    ThinkFilter,
    _PREFER,
    _ROLE,
    _VISION_ONLY,
    _api_message,
    _bare_model_id,
    _openai_message,
    _suggested_model,
    classify,
    iter_sse,
    normalize_messages,
    probe_provider,
    provider_class,
    quota_kind,
    redact,
)

_VISION_HEAVY = contextvars.ContextVar("kira_vision_heavy", default=False)


class HybridRouter:
    """Ordered Route router: manual choice > priority order; per-route timeout and cooldown; failover; streaming; metrics."""

    def __init__(self, settings: dict, *, detected_capabilities: DetectedCapabilities | None = None):
        self.settings = settings
        self.detected_capabilities = detected_capabilities or DetectedCapabilities()
        # Runtime state is owned by this router instance, never a process-wide singleton.
        self.runtime_state = ProviderRuntimeState()
        self.retry_policy = ProviderRetryPolicy()
        self.metrics = deque(maxlen=METRICS_KEEP)       # per-request speed records (metadata only)
        self.benchmarks = deque(maxlen=50)
        self.last_provider = None
        self.last_model = None
        self.last_route_id = None
        self.last_kind = None
        self.last_error = None
        self.last_duration_ms = None
        self.last_attempts = []
        self.last_metrics = None
        self._lock = threading.Lock()
        self._cancel = threading.Event()
        self._active = None
        self._vision_capability_cache = {}
        self.route_policy = RoutePolicyEngine()
        self.last_route_decisions = []

    @property
    def cooldowns(self):
        """Compatibility view; explicit application owners may share this map across related routers."""
        return self.runtime_state.cooldowns

    @cooldowns.setter
    def cooldowns(self, value):
        if not isinstance(value, dict):
            raise TypeError("cooldowns must be a dictionary")
        self.runtime_state.cooldowns = value

    @property
    def quota_blocks(self):
        """Compatibility view for the explicitly scoped quota ledger."""
        return self.runtime_state.quota_blocks

    @quota_blocks.setter
    def quota_blocks(self, value):
        if not isinstance(value, dict):
            raise TypeError("quota_blocks must be a dictionary")
        self.runtime_state.quota_blocks = value

    @property
    def states(self):
        """Compatibility view for route health records shared by an application owner."""
        return self.runtime_state.states

    @states.setter
    def states(self, value):
        if not isinstance(value, dict):
            raise TypeError("states must be a dictionary")
        self.runtime_state.states = value

    # ---------- logging ----------
    @staticmethod
    def _write_telemetry(record, filename="provider_telemetry.jsonl"):
        """Append metadata-only diagnostics. Never store prompts, replies, or credentials."""
        try:
            import os
            log_dir = Path(os.environ.get("KIRA_LOG_DIR") or (Path(__file__).resolve().parent.parent / "logs"))
            log_dir.mkdir(parents=True, exist_ok=True)
            path = log_dir / filename
            safe = {"timestamp": datetime.now(timezone.utc).isoformat(), **record}
            with path.open("a", encoding="utf-8") as stream:
                stream.write(json.dumps(safe, ensure_ascii=False) + "\n")
        except OSError:
            # Diagnostics must never break a chat request.
            pass

    # ---------- route inspection ----------
    def routes(self):
        return route_model.get_routes(self.settings)

    def _provider_cfg(self, route):
        return (self.settings.get("providers") or {}).get(route["provider"]) or {}

    def route_info(self, route):
        cfg = self._provider_cfg(route)
        return {"route_id": route["id"], "provider": route["provider"], "label": route_model.provider_label(route["provider"], cfg),
                "model": route["model"], "kind": route_model.provider_kind(route["provider"], cfg)}

    def eligibility(self, route, *, include_cooldown=True):
        """(ok, reason). reason: ok | disabled | no_provider | provider_off | no_key | no_model | cooldown."""
        provider = route["provider"]
        cfg = self._provider_cfg(route)
        if provider != "ollama" and not cfg and provider not in route_model.BUILTIN:
            return False, "no_provider"
        if not route.get("enabled", True):
            return False, "disabled"
        if provider == "ollama":
            if not bool(cfg.get("enabled", True)):
                return False, "provider_off"
        else:
            if not cfg.get("enabled"):
                return False, "provider_off"
            if route_model.requires_key(provider, cfg) and not cfg.get("api_key"):
                return False, "no_key"
        if not route.get("model") and provider != "ollama":
            return False, "no_model"
        if include_cooldown and self.runtime_state.cooldown_remaining(route["id"]) > 0:
            return False, "cooldown"
        if include_cooldown and self._model_cooldown_remaining(route) > 0:
            return False, "model_cooldown"
        return True, "ok"

    @property
    def _role(self):
        """The active brain role for this context (read-only view of the ContextVar)."""
        return _ROLE.get()

    @property
    def _prefer(self):
        """The route a role asked for first in this context (read-only view of the ContextVar)."""
        return _PREFER.get()

    @contextlib.contextmanager
    def role_scope(self, role="", route_id=""):
        """Requests made inside this block belong to a brain role: the role is written to the metrics, and `route_id` (when it names an
        existing route) is tried FIRST. If that route is unusable the normal order follows, so a role never stops the conversation.
        The scope is stored in a ContextVar, so concurrent requests on the same router cannot overwrite each other."""
        role_token = _ROLE.set(str(role or ""))
        # A nested brain/tool role must not erase the route already pinned by
        # an active image/Vision scope. Outside Vision, an empty route_id keeps
        # the existing automatic-routing behavior.
        preferred = str(route_id or "")
        if _VISION_ONLY.get():
            # Once a Vision route is selected, nested role preferences cannot
            # replace it; only the outer selection/manual choice decides it.
            preferred = _PREFER.get() or preferred
        route_token = _PREFER.set(preferred)
        try:
            yield self
        finally:
            _PREFER.reset(route_token)
            _ROLE.reset(role_token)

    def _usage_blocked_providers(self, candidates):
        """Runtime usage-limit gate, independent from route policy, health and cooldown."""
        from . import usage
        blocked = {
            str(route.get("provider") or "")
            for route in candidates
            if usage.limit_state("provider", str(route.get("provider") or "")) == "block"
        }
        if not blocked:
            return set()
        remaining = [
            route for route in candidates
            if str(route.get("provider") or "") not in blocked
            and self.eligibility(route, include_cooldown=False)[0]
        ]
        # Preserve the existing availability guarantee: a usage cap cannot
        # strand the conversation when no other configured route can serve it.
        return blocked if remaining else set()

    def _candidates(self):
        """Return the ordered plan produced by RoutePolicyEngine.

        Network permission, role allowlists, vision constraints and manual priority
        are policy. Provider health and cooldown are runtime state and are evaluated
        separately when a candidate is actually considered.
        """
        preferred_route_id = _PREFER.get()
        if preferred_route_id:
            from . import usage
            if not usage.role_allowed(_ROLE.get()):
                preferred_route_id = ""
        ordered, decisions = self.route_policy.select(
            self.routes(),
            self.settings,
            role=_ROLE.get(),
            preferred_route_id=preferred_route_id,
            vision_only=_VISION_ONLY.get(),
            provider_cfg=self._provider_cfg,
            provider_kind=route_model.provider_kind,
            is_google=route_model.is_google,
            supports_vision=self._route_supports_vision,
        )
        if _VISION_ONLY.get() and _VISION_HEAVY.get():
            ordered = prioritize_heavy_vision(
                ordered,
                self._provider_cfg,
                route_model.is_google,
                _PREFER.get() or self.settings.get("manual_route_id", ""),
            )
        self.last_route_decisions = [
            {"route_id": item.route_id, "allowed": item.allowed, "reason": item.reason}
            for item in decisions
        ]
        return ordered

    def vision_route_id(self, *, heavy=False):
        """Return an eligible vision route, independent of the active text-role allowlist.

        Heavy OCR/detail requests prefer Gemini 4 Hydrogen, then Gemini 3.8 Flash;
        when neither is configured and eligible, the normal vision route remains available.

        Unknown models are deliberately excluded: a text-only route must never receive a screen frame.
        Custom providers can opt in with providers[provider].vision_enabled = true.
        """
        token = _VISION_ONLY.set(True)
        try:
            candidates = self._candidates()
            if heavy:
                # Role-specific text routes (surface or deep) must not
                # suppress the heavy Vision tier. Only the global manual route
                # remains authoritative for an explicit user-selected model.
                preferred_route_id = self.settings.get("manual_route_id", "")
                candidates = prioritize_heavy_vision(
                    candidates,
                    self._provider_cfg,
                    route_model.is_google,
                    preferred_route_id,
                )
            usage_blocked = self._usage_blocked_providers(candidates)
            for route in candidates:
                ok, _ = self.eligibility(route)
                if (ok and str(route.get("provider") or "") not in usage_blocked
                        and not self._quota_status(route)
                        and self._route_supports_vision(route, self._provider_cfg(route))):
                    return str(route.get("id") or "")
            return None
        finally:
            _VISION_ONLY.reset(token)

    def _route_supports_vision(self, route, cfg):
        model = str(route.get("model") or "").lower()
        provider = str(route.get("provider") or "").lower()
        known = (
            "gemini", "gpt-4o", "gpt-4.1", "gpt-5", "claude-3", "claude-sonnet",
            "claude-opus", "claude-haiku", "claude-4", "llava", "qwen-vl", "qwen2.5-vl", "qwen3-vl",
            "qwen3.5", "qwen35", "minicpm-v", "pixtral", "molmo", "internvl",
            "llama-3.2-vision",
        )
        # Embedding endpoints do not accept conversational image input, even
        # when the provider is otherwise opted in for custom Vision routes.
        if "embedding" in model or model.startswith("text-embedding"):
            return False
        if cfg.get("vision_enabled") is True:
            return True
        if provider == "ollama":
            # Capabilities belong to a specific Ollama server + model pair.
            endpoint = str(self.settings.get("ollama_url") or "http://localhost:11434").rstrip("/")
            key = (provider, endpoint, model)
            cached = self._vision_capability_cache.get(key)
            now = time.monotonic()
            if cached and now - cached[0] < 300:
                return cached[1]
            capable = any(token in model for token in known)
            cacheable = False
            try:
                client = self._make_provider(route)
                response = client._post("/api/show", {"model": route.get("model") or client.model}, 6)
                if response.status_code < 400:
                    data = response.json()
                    caps = data.get("capabilities")
                    if isinstance(caps, list):
                        capable = any(str(item).lower() == "vision" for item in caps)
                        cacheable = True
                    else:
                        # Older Ollama versions omit capabilities; use conservative model-family hints.
                        cacheable = True
            except Exception:
                # An unavailable server is not evidence that the model lacks Vision.
                pass
            if cacheable:
                self._vision_capability_cache[key] = (now, capable)
            return capable
        return any(token in model for token in known)

    @contextlib.contextmanager
    def vision_scope(self, route_id="", *, heavy=False):
        """Restrict this request to Vision routes and preserve its fast/heavy tier across failover."""
        prefer_token = _PREFER.set(str(route_id or ""))
        vision_token = _VISION_ONLY.set(True)
        heavy_token = _VISION_HEAVY.set(bool(heavy))
        try:
            yield self
        finally:
            _VISION_HEAVY.reset(heavy_token)
            _VISION_ONLY.reset(vision_token)
            _PREFER.reset(prefer_token)

    def preview_route(self):
        """The route the next request would try first (for the indicator before sending). None if nothing is usable."""
        candidates = self._candidates()
        usage_blocked = self._usage_blocked_providers(candidates)
        for route in candidates:
            ok, _ = self.eligibility(route)
            if (ok and str(route.get("provider") or "") not in usage_blocked
                    and not self._quota_status(route)):
                return self.route_info(route)
        return None

    def available_routes(self):
        """Routes a person may pick by hand: enabled and fully configured (cooldown does not hide them)."""
        out = []
        for route in self.routes():
            ok, reason = self.eligibility(route)
            if ok or reason in ("cooldown", "model_cooldown"):
                out.append(self.route_info(route))
        return out

    def reset_cooldowns(self, route_id=None):
        """Reset transient cooldown observations owned by this router."""
        self.runtime_state.reset_cooldowns(route_id)
        if route_id:
            route = next((item for item in self.routes() if str(item.get("id") or "") == str(route_id)), None)
            if route is not None:
                self.runtime_state.clear_model_cooldown(self._model_cooldown_scope(route))

    # ---------- provider construction ----------
    def _make_provider(self, route):
        cfg = self._provider_cfg(route)
        if route["provider"] == "ollama":
            client = OllamaClient.from_settings(self.settings)
            client.model = route["model"] or client.model
            client._resolved = None
            try:
                client.timeout = max(10, int(route.get("timeout") or client.timeout))
                if route.get("num_ctx"):
                    from .ollama_client import clamp_num_ctx
                    client.num_ctx = clamp_num_ctx(route["num_ctx"])
                if route.get("num_predict"):
                    from .ollama_client import clamp_num_predict
                    client.num_predict = clamp_num_predict(route["num_predict"])
            except (TypeError, ValueError):
                pass
            return client
        cls = provider_class(route["provider"], cfg)
        if cls is None:
            raise ProviderError(route["provider"], "نوع Provider پشتیبانی نمی‌شود.", False, kind="request")
        timeout = route_model.effective_timeout(route, cfg)
        merged = {
            **cfg,
            "model": route["model"],
            "timeout": timeout,
            "first_byte_timeout": self.settings.get("chat_first_byte_timeout", 12),
        }
        return cls(merged, name=route["provider"])

    # ---------- health / cooldown bookkeeping ----------
    def _state(self, rid):
        return self.runtime_state.state_for(rid)

    def _model_cooldown_scope(self, route):
        model = _bare_model_id(route.get("model") or "").strip().casefold()
        if not model:
            return None
        cfg = self._provider_cfg(route)
        if route_model.is_google(route.get("provider"), cfg):
            endpoint = "google"
        else:
            endpoint = str(cfg.get("base_url") or route.get("provider") or "").strip().rstrip("/").casefold()
        return endpoint, model

    def _model_cooldown_remaining(self, route, *, now=None):
        scope = self._model_cooldown_scope(route)
        return self.runtime_state.model_cooldown_remaining(scope, now=now) if scope else 0.0

    def _route_cooldown_remaining(self, route, *, now=None):
        return max(
            self.runtime_state.cooldown_remaining(str(route.get("id") or ""), now=now),
            self._model_cooldown_remaining(route, now=now),
        )

    def _record_model_cooldown_skip(self, route):
        remaining = self._model_cooldown_remaining(route)
        if remaining <= 0:
            return
        model = _bare_model_id(route.get("model") or "")
        until = (datetime.now(timezone.utc) + timedelta(seconds=remaining)).isoformat(timespec="seconds")
        fields = {
            "route_id": str(route.get("id") or ""),
            "provider": str(route.get("provider") or ""),
            "model": model,
            "cooldown_remaining_seconds": int(remaining),
            "cooldown_until": until,
        }
        self.last_attempts.append({**fields, "result": "model_cooldown"})
        request_trace("model_cooldown_skipped", **fields)
        if route_model.is_google(route.get("provider"), self._provider_cfg(route)):
            gemini_trace("model_cooldown_skipped", **fields)

    def _mark_success(self, route, ms, latency_ms=None):
        measured = latency_ms if isinstance(latency_ms, (int, float)) and latency_ms >= 0 else ms
        self.runtime_state.update_state(route["id"], {
            "health": "healthy", "last_error": None, "last_ms": ms, "latency_ms": measured,
            "last_ok_at": time.time(), "last_attempt_at": time.time(), "failures": 0,
            "last_kind": None, "retryable": None, "failure_class": None, "model_failures": 0,
        })
        self.runtime_state.clear_cooldown(route["id"])
        scope = self._model_cooldown_scope(route)
        if scope:
            self.runtime_state.clear_model_cooldown(scope)

    def _google_quota_scope(self, route):
        """Google's rate limits are shared per project and model, not per API key."""
        cfg = self._provider_cfg(route)
        if not route_model.is_google(route.get("provider"), cfg):
            return None
        model = _bare_model_id(route.get("model") or "").strip().casefold()
        project_scope = str(cfg.get("quota_scope") or "").strip().casefold()
        if project_scope:
            return ("google-project-model", project_scope, model)
        # Without an explicit shared project scope, different API credentials
        # must not inherit one another's quota observations. Store only a
        # one-way fingerprint; never place the API key itself in runtime state.
        credential = str(cfg.get("api_key") or "").strip()
        identity = (
            hashlib.sha256(credential.encode("utf-8")).hexdigest()[:24]
            if credential else f"provider:{str(route.get('provider') or '').strip().casefold()}"
        )
        return ("google-credential-model", identity, model)

    def _quota_status(self, route):
        """Return an active quota block from this router's explicit quota scope."""
        scope = self._google_quota_scope(route) or (
            "route-model", str(route.get("provider") or "").casefold(),
            str(route.get("model") or "").casefold(),
        )
        return self.runtime_state.quota_status(scope)

    def reset_quota_blocks(self, route_id=None):
        """Clear quota observations for this router, or the selected route's scope."""
        if route_id:
            route = next((item for item in self.routes() if str(item.get("id") or "") == str(route_id)), None)
            if route is None:
                return
            scope = self._google_quota_scope(route) or (
                "route-model", str(route.get("provider") or "").casefold(),
                str(route.get("model") or "").casefold(),
            )
            self.runtime_state.clear_quota_block(scope)
        else:
            self.runtime_state.reset_quota_blocks()

    def _mark_failure(self, route, exc, secrets=()):
        kind, status, retryable, retry_after = classify(exc)
        base = int(route.get("cooldown", COOLDOWN_TRANSIENT) or 0)
        model_cooldown = None
        model_scope = self._model_cooldown_scope(route)
        google_route = route_model.is_google(route.get("provider"), self._provider_cfg(route))
        if status in (429, 503) or kind == "timeout":
            try:
                configured_model_cooldown = int(self.settings.get("chat_model_cooldown_seconds", 240))
            except (TypeError, ValueError):
                configured_model_cooldown = 240
            model_cooldown = max(180, min(300, configured_model_cooldown, int(retry_after or 300)))

        if kind == "rate" or status == 429:
            if google_route and model_cooldown is not None:
                cooldown = model_cooldown
            else:
                cooldown = min(max(retry_after or COOLDOWN_RATE_LIMIT, 30, base), 600)
        elif kind in ("auth", "model", "request", "missing"):
            cooldown = max(COOLDOWN_CONFIG, base)
        elif kind == "offline":
            cooldown = 0
        else:
            cooldown = base

        if cooldown > 0:
            deadline = time.monotonic() + cooldown
            self.runtime_state.set_cooldown(route["id"], deadline)
            if kind == "rate" or status == 429:
                scope = self._google_quota_scope(route)
                if scope is not None:
                    for sibling in self.routes():
                        if self._google_quota_scope(sibling) == scope:
                            self.runtime_state.set_cooldown(sibling["id"], deadline)

        if model_cooldown is not None and model_scope:
            model_deadline = time.monotonic() + model_cooldown
            cooldown_until = (datetime.now(timezone.utc) + timedelta(seconds=model_cooldown)).isoformat(timespec="seconds")
            self.runtime_state.set_model_cooldown(model_scope, model_deadline)
            cooldown_fields = {
                "route_id": str(route.get("id") or ""),
                "provider": str(route.get("provider") or ""),
                "model": _bare_model_id(route.get("model") or ""),
                "status_code": status,
                "error_kind": kind,
                "cooldown_seconds": model_cooldown,
                "cooldown_until": cooldown_until,
            }
            request_trace("model_cooldown_started", **cooldown_fields)
            if google_route:
                gemini_trace("model_cooldown_started", **cooldown_fields)

        quota_kind_value = str(getattr(exc, "quota", "") or "")
        permanent_quota = quota_kind_value == "no_free"
        values = {
            "last_kind": kind,
            "retryable": False if permanent_quota else bool(retryable),
            "failure_class": "permanent" if permanent_quota or not retryable else "transient",
            "last_attempt_at": time.time(),
            "last_error": redact(str(exc), *secrets)[:300],
            "health": "down" if kind in ("auth", "model", "request", "missing", "offline") else "degraded",
        }
        increments = {"failures": 1}
        if kind == "model":
            increments["model_failures"] = 1
        else:
            values["model_failures"] = 0
        self.runtime_state.update_state(route["id"], values, increments=increments)

        if quota_kind_value in ("no_free", "daily"):
            scope = self._google_quota_scope(route) or (
                "route-model", str(route.get("provider") or "").casefold(),
                str(route.get("model") or "").casefold(),
            )
            # A daily 429 follows the same short model cooldown as other transient
            # rate limits; only a model with no free quota remains permanently blocked.
            daily_cooldown = model_cooldown if model_cooldown is not None else 240
            self.runtime_state.set_quota_block(scope, {
                "kind": quota_kind_value,
                "expires_at": None if quota_kind_value == "no_free" else time.monotonic() + daily_cooldown,
                "route_id": str(route.get("id") or ""),
            })
        return kind, status, cooldown

    # ---------- cancellation ----------
    def cancel(self):
        """Stop the running request as soon as possible (Stop button). Safe to call from any thread."""
        self._cancel.set()
        active = self._active
        if active is not None:
            try:
                active.abort()
            except Exception:
                pass

    @property
    def busy(self):
        return self._lock.locked()

    # ---------- the request loop ----------
    def _execute(self, messages, system_prompt, temperature, stream, on_chunk=None, on_event=None, retry_index=0, cancel_event=None):
        if not self._lock.acquire(blocking=False):
            raise RuntimeError("درخواست قبلی هنوز در حال انجام است؛ درخواست تکراری ارسال نشد.")
        if cancel_event is not None and cancel_event.is_set():
            self._lock.release()
            raise RuntimeError("درخواست لغو شده است.")
        self._cancel.clear()
        cancel_token = CancellationToken(self._cancel, cancel_event)
        trace_token = None
        try:
            started = time.monotonic()
            messages = normalize_messages(messages)
            self.last_attempts = []
            if not messages:
                raise RuntimeError("هیچ پیام کاربری برای ارسال وجود ندارد.")
            metrics = {"request_id": uuid.uuid4().hex[:8], "started_at": datetime.now(timezone.utc).isoformat(),
                       "stream": bool(stream), "retries": int(retry_index), "failovers": 0, "provider": None, "model": None,
                       "route_id": None, "kind": None, "connect_ms": None, "first_token_ms": None, "total_ms": None,
                       "result": None, "chars": 0, "role": _ROLE.get() or None}
            trace_token = set_trace_request_id(metrics["request_id"])
            candidates = self._candidates()
            usage_blocked_providers = self._usage_blocked_providers(candidates)
            request_trace("request_start", stream=bool(stream), retry_index=int(retry_index), role=_ROLE.get() or "chat",
                          candidates=len(candidates), network_policy=normalize_network_policy(self.settings.get("network_policy")),
                          route_decisions=self.last_route_decisions)
            failures = []
            emit = on_event or (lambda e: None)
            # Record every skipped cooldown route up front. Cooldown routes are
            # deliberately sorted behind healthy routes, so a successful fallback
            # could otherwise return before their skip was reflected in telemetry.
            cooldown_routes = set()
            # A single logical turn must not retry an identical endpoint/model/
            # credential merely because it is configured as multiple Routes.
            # This avoids apparent model-hopping that only repeats the same backend.
            attempted_route_targets = set()
            quota_blocked_routes = set()
            for candidate in candidates:
                if str(candidate.get("provider") or "") in usage_blocked_providers:
                    candidate_id = str(candidate.get("id") or "")
                    failures.append(f"{candidate_id}: محدودیت مصرف روزانهٔ Provider فعال است")
                    self.last_attempts.append({"provider": candidate["provider"], "route_id": candidate_id,
                                               "result": "usage_limit_blocked"})
                    continue
                if cancel_token.is_set():
                    break
                quota_state = self._quota_status(candidate)
                if quota_state:
                    candidate_id = str(candidate.get("id") or "")
                    quota_blocked_routes.add(candidate_id)
                    failures.append(f"{candidate_id}: سهمیهٔ Provider مسدود است ({quota_state['kind']})")
                    self.last_attempts.append({"provider": candidate["provider"], "route_id": candidate_id,
                                               "result": "quota_blocked", "quota_kind": quota_state["kind"]})
                    continue
                _, candidate_reason = self.eligibility(candidate)
                if candidate_reason in ("cooldown", "model_cooldown"):
                    candidate_id = candidate["id"]
                    cooldown_routes.add(candidate_id)
                    if candidate_reason == "model_cooldown":
                        self._record_model_cooldown_skip(candidate)
                        remaining = max(0, int(self._model_cooldown_remaining(candidate)))
                        failures.append(f"{candidate.get('model')}: مدل موقتاً کنار گذاشته شده ({remaining} ثانیه دیگر)")
                    else:
                        remaining = max(0, int(self.runtime_state.cooldown_remaining(candidate_id)))
                        failures.append(f"{candidate_id}: در حالت استراحت ({remaining} ثانیه دیگر)")
                        self.last_attempts.append({"provider": candidate["provider"], "route_id": candidate_id,
                                                   "result": "cooldown", "cooldown_remaining_seconds": remaining})
            for route in candidates:
                if cancel_token.is_set():
                    break
                rid = route["id"]
                if (rid in cooldown_routes or rid in quota_blocked_routes
                        or str(route.get("provider") or "") in usage_blocked_providers):
                    continue
                ok, reason = self.eligibility(route)
                if reason in ("cooldown", "model_cooldown"):
                    if reason == "model_cooldown":
                        self._record_model_cooldown_skip(route)
                        remaining = max(0, int(self._model_cooldown_remaining(route)))
                        failures.append(f"{route.get('model')}: مدل موقتاً کنار گذاشته شده ({remaining} ثانیه دیگر)")
                    else:
                        remaining = max(0, int(self.runtime_state.cooldown_remaining(rid)))
                        failures.append(f"{rid}: در حالت استراحت ({remaining} ثانیه دیگر)")
                        self.last_attempts.append({"provider": route["provider"], "route_id": rid, "result": "cooldown",
                                                   "cooldown_remaining_seconds": remaining})
                    continue
                if not ok:
                    continue
                info = self.route_info(route)
                route_cfg = self._provider_cfg(route)
                default_endpoints = {
                    "groq": "https://api.groq.com/openai/v1",
                    "mistral": "https://api.mistral.ai/v1",
                    "openrouter": "https://openrouter.ai/api/v1",
                }
                endpoint = str(
                    route_cfg.get("base_url")
                    or default_endpoints.get(route.get("provider"))
                    or route.get("provider")
                    or ""
                ).strip().rstrip("/").casefold()
                target_key = (endpoint, str(route.get("model") or "").strip().casefold(),
                              str(route_cfg.get("api_key") or "").strip())
                if target_key in attempted_route_targets:
                    failures.append(f"{rid}: همین endpoint/model/credential در این درخواست قبلاً امتحان شد؛ تکرار حذف شد.")
                    self.last_attempts.append({"provider": route["provider"], "route_id": rid,
                                               "model": route["model"], "result": "duplicate_target_skipped"})
                    continue
                attempted_route_targets.add(target_key)
                secrets = (route_cfg.get("api_key"),)
                request_trace("route_selected", route_id=rid, provider=route.get("provider"), model=route.get("model"),
                              stream=bool(stream), failover_index=metrics["failovers"],
                              decision=next((d["reason"] for d in self.last_route_decisions if d["route_id"] == rid), "policy_selected"))
                emit({"phase": "connecting" if not failures and metrics["failovers"] == 0 else "failover",
                      "failovers": metrics["failovers"], **info})
                attempt_started = time.monotonic()
                parts, first_at, connect_at = [], None, None
                provider = None
                try:
                    provider = self._make_provider(route)
                    provider.cancel_event = cancel_token
                    self._active = provider
                    if cancel_token.is_set():
                        return self._finish(route, info, [], metrics, started, attempt_started, connect_at, first_at,
                                            provider, stopped=True, failures=failures)
                    provider.upload_progress = lambda pct, _i=info: emit({"phase": "uploading", "percent": pct, **_i})
                    guard = LeakGuard()                                   # internal analysis never becomes part of the answer
                    if not stream:
                        answer = clean_final(run_with_retry(lambda: provider.chat(messages, system_prompt, temperature), cancel_event=cancel_token))
                        if cancel_token.is_set():
                            return self._finish(route, info, [], metrics, started, attempt_started, connect_at,
                                                first_at, provider, stopped=True, failures=failures)
                        parts = [answer] if answer else []
                        connect_at = first_at = time.monotonic()
                    else:

                        def on_connect():
                            nonlocal connect_at
                            connect_at = time.monotonic()
                            request_trace("response_headers_received", route_id=rid, provider=route.get("provider"), model=route.get("model"), elapsed_ms=int((time.monotonic()-attempt_started)*1000))
                            emit({"phase": "waiting", "failovers": metrics["failovers"], **info})
                        def open_stream_at_first_chunk():
                            # Retry only while no provider token has been received. The
                            # retry helper also honors provider-specific same-target safety
                            # (Google requests, for example, may consume quota on failure).
                            gen = provider.stream(messages, system_prompt, temperature, on_connect=on_connect)
                            iterator = iter(gen)
                            try:
                                while True:
                                    try:
                                        first_chunk = next(iterator)
                                    except StopIteration:
                                        return gen, iterator, None
                                    if first_chunk:
                                        return gen, iterator, first_chunk
                            except Exception:
                                close = getattr(gen, "close", None)
                                if callable(close):
                                    close()
                                raise

                        def record_stream_retry(retry_number, error, delay):
                            metrics["retries"] += 1
                            request_trace(
                                "stream_start_retry", route_id=rid, provider=route.get("provider"),
                                model=route.get("model"), retry=retry_number, delay_seconds=delay,
                                error_kind=getattr(error, "kind", type(error).__name__),
                            )

                        gen, stream_iterator, first_chunk = run_with_retry(
                            open_stream_at_first_chunk,
                            cancel_event=cancel_token,
                            on_retry=record_stream_retry,
                        )
                        if cancel_token.is_set():
                            close = getattr(gen, "close", None)
                            if callable(close):
                                close()
                            return self._finish(route, info, parts, metrics, started, attempt_started, connect_at, first_at, provider,
                                                stopped=True, failures=failures)

                        def consume_stream_chunk(chunk):
                            nonlocal first_at
                            if not chunk:
                                return
                            if first_at is None:
                                first_at = time.monotonic()
                                request_trace("first_content_chunk", route_id=rid, provider=route.get("provider"), model=route.get("model"), elapsed_ms=int((first_at-attempt_started)*1000))
                                emit({"phase": "streaming", "failovers": metrics["failovers"], **info})
                            chunk = guard.feed(chunk)
                            if chunk:
                                parts.append(chunk)
                                if on_chunk:
                                    on_chunk(chunk)

                        try:
                            if first_chunk:
                                consume_stream_chunk(first_chunk)
                            for chunk in stream_iterator:
                                consume_stream_chunk(chunk)
                                if cancel_token.is_set():
                                    break
                            if not cancel_token.is_set():
                                tail = guard.finish()
                                if tail:
                                    parts.append(tail)
                                    if on_chunk:
                                        on_chunk(tail)
                        finally:
                            close = getattr(gen, "close", None)
                            if callable(close):
                                close()                                   # closes the HTTP stream even after Stop
                        if not parts and not cancel_token.is_set():
                            raise ProviderError(route["provider"], ("مدل فقط متن تحلیل داخلی برگرداند و چیزی برای نمایش نبود؛ Route بعدی امتحان می‌شود."
                                                                    if guard.leaked else "مدل پاسخ خالی برگرداند."), True, kind="empty")
                except Exception as exc:                                  # noqa: BLE001 - every provider failure is contained here
                    decision = self.retry_policy.decide(
                        exc, request_repeatable=False, partial_output=first_at is not None,
                        cancelled=cancel_token.is_set(),
                    )
                    request_trace("retry_decision", route_id=rid, retryable=decision.retryable,
                                  retry_same_target=decision.retry_same_target, decision=decision.reason)
                    if decision.reason == "cancelled":
                        return self._finish(route, info, parts, metrics, started, attempt_started, connect_at, first_at, provider,
                                            stopped=True, failures=failures)
                    safe = RuntimeError(redact(exc, *secrets)) if not isinstance(exc, (ProviderError, OllamaError)) else exc
                    kind, status, cooldown = self._mark_failure(route, exc, secrets)
                    request_trace("route_failed", route_id=rid, provider=route.get("provider"), model=route.get("model"), error_kind=kind, status_code=status, elapsed_ms=int((time.monotonic()-attempt_started)*1000))
                    note = f"{rid}: {redact(exc, *secrets)}" if kind != "unexpected" else \
                        f"{rid}: خطای پیش‌بینی‌نشده ({redact(exc, *secrets)})"
                    failures.append(note)
                    self.last_error = redact(str(exc), *secrets)
                    self.last_attempts.append({"provider": route["provider"], "route_id": rid, "model": route["model"], "result": "error",
                                               "error_kind": kind, "status_code": status,
                                               "duration_ms": int((time.monotonic() - attempt_started) * 1000)})
                    if not decision.continue_with_alternative:
                        return self._finish(route, info, parts, metrics, started, attempt_started, connect_at, first_at, provider,
                                            interrupted=str(safe), failures=failures)
                    metrics["failovers"] += 1
                    continue
                return self._finish(route, info, parts, metrics, started, attempt_started, connect_at, first_at, provider,
                                    stopped=cancel_token.is_set(), failures=failures)
            # nothing worked
            self.last_provider = self.last_model = self.last_route_id = self.last_kind = None
            role = _ROLE.get()
            allowlist = self.settings.get("role_provider_allowlist")
            if not failures:
                if role == "deep" and isinstance(allowlist, dict) and role in allowlist:
                    failures.append("برای استدلال سنگین، Route فعال Google Gemini لازم است؛ هیچ مسیر محلی یا Provider دیگری جایگزین نمی‌شود.")
                elif role == "surface":
                    providers = self.settings.get("providers") or {}
                    ollama_cfg = providers.get("ollama") or {}
                    local_routes = [route for route in self.routes() if route.get("provider") == "ollama"]
                    enabled_local = [route for route in local_routes if route.get("enabled", True)]
                    surface_allowed = allowlist.get("surface") if isinstance(allowlist, dict) else None
                    provider_allowed = (
                        not isinstance(surface_allowed, (list, tuple))
                        or "ollama" in {str(value).strip().lower() for value in surface_allowed}
                    )
                    if not bool(ollama_cfg.get("enabled", True)):
                        failures.append("Provider محلی Ollama خاموش است؛ آن را از تنظیمات Provider فعال کن.")
                    elif not local_routes:
                        failures.append("هیچ مدل Ollama در Routeها ثبت نشده است؛ مدل‌های نصب‌شده را اسکن کن.")
                    elif not enabled_local:
                        cloud_routes = [
                            route for route in self.routes()
                            if route_model.provider_kind(
                                route.get("provider"),
                                (providers.get(route.get("provider")) or {}),
                            ) == "cloud"
                            and self.eligibility(route, include_cooldown=False)[0]
                        ]
                        if not cloud_routes:
                            failures.append(
                                "مدل محلی خاموش است و هیچ Route ابریِ فعال و معتبری برای جایگزینی وجود ندارد؛ "
                                "یک Provider ابری را همراه با حداقل یک Route و کلید معتبر فعال کن."
                            )
                        else:
                            cloud_decisions = {
                                item["route_id"]: item["reason"]
                                for item in self.last_route_decisions
                                if not item["allowed"]
                            }
                            cloud_block_reasons = {
                                cloud_decisions.get(str(route.get("id") or ""))
                                for route in cloud_routes
                            }
                            if normalize_network_policy(self.settings.get("network_policy")) != "cloud_permitted":
                                failures.append(
                                    "Provider ابری پیکربندی شده است، اما دو محدودیت مانع استفاده‌اند: "
                                    "Network Policy روی local_only است و allowlist نقش surface فقط Ollama را مجاز می‌داند. "
                                    "برای فعال‌کردن آگاهانهٔ Cloud، Network Policy را روی cloud_permitted بگذار "
                                    "و Provider موردنظر را به role_provider_allowlist['surface'] اضافه کن؛ "
                                    "این کار مرز حریم خصوصی مکالمه را تغییر می‌دهد."
                                )
                            elif cloud_block_reasons == {"blocked_by_role_provider_allowlist"}:
                                failures.append(
                                    "Provider ابری فعال است، اما فهرست مجاز Providerهای نقش مکالمهٔ عادی "
                                    "فقط Ollama را اجازه می‌دهد؛ سیاست surface را آگاهانه اصلاح کن."
                                )
                            else:
                                failures.append(
                                    "Route ابری فعال است، اما با سیاست نقش/مدل مکالمهٔ فعلی مجاز نیست؛ "
                                    "role_provider_allowlist و role_route_models را بررسی کن."
                                )
                    elif not provider_allowed:
                        failures.append("سیاست نقش مکالمهٔ عادی Provider محلی Ollama را مجاز نکرده است؛ role_provider_allowlist را بررسی کن.")
                    else:
                        failures.append("هیچ Route محلیِ مجاز و آماده‌ای برای مکالمه پیدا نشد؛ وضعیت اتصال Ollama و سلامت مدل را بررسی کن.")
            self.last_error = "; ".join(failures) or "هیچ Route فعالی تنظیم نشده است."
            self.last_duration_ms = int((time.monotonic() - started) * 1000)
            if cancel_token.is_set():
                metrics.update(result="stopped", total_ms=self.last_duration_ms)
                self.metrics.append(metrics)
                self.last_metrics = metrics
                return {"text": "", "stopped": True, "interrupted": None, "metrics": metrics, **{"provider": None, "model": None, "route_id": None,
                        "kind": None, "label": None}}
            metrics.update(result="failed", total_ms=self.last_duration_ms)
            self.metrics.append(metrics)
            self.last_metrics = metrics
            self._ledger(metrics, "failed")
            self._write_telemetry({"provider": None, "result": "failed", "duration_ms": self.last_duration_ms,
                                   "attempts": self.last_attempts, "request_id": metrics["request_id"], "stream": bool(stream),
                                   "failovers": metrics["failovers"], "retries": metrics["retries"]})
            raise RuntimeError("تمام Routeهای فعال ناموفق بودند یا غیرفعال‌اند:\n" + ("\n".join(failures) or self.last_error))
        finally:
            request_trace("request_end", duration_ms=int((time.monotonic()-started)*1000) if "started" in locals() else None)
            if trace_token is not None:
                reset_trace_request_id(trace_token)
            self._active = None
            self._lock.release()

    def _ledger(self, metrics, status, provider=None, stats=None, kind=None):
        """One usage-ledger row per request (success, stopped, interrupted or failed). Only numbers the provider reported are stored."""
        try:
            from . import usage as _usage
            nums, source = dict(getattr(provider, "last_usage", None) or {}), "provider"
            if not nums and isinstance(stats, dict) and (stats.get("prompt_tokens") or stats.get("eval_tokens")):
                nums, source = {"tokens_in": stats.get("prompt_tokens"), "tokens_out": stats.get("eval_tokens")}, "ollama"
            causes = [a.get("error_kind") or a.get("result") for a in self.last_attempts if a.get("result") in ("error", "cooldown")]
            _usage.record({**nums, "request_id": metrics.get("request_id"), "role": metrics.get("role"), "provider": metrics.get("provider"),
                           "model": metrics.get("model"), "route_id": metrics.get("route_id"), "status": status, "failovers": metrics.get("failovers"),
                           "failover_causes": causes, "connect_ms": metrics.get("connect_ms"), "first_token_ms": metrics.get("first_token_ms"),
                           "total_ms": metrics.get("total_ms"), "tokens_source": source, "kind": kind or metrics.get("kind"),
                           "error_kind": causes[-1] if causes and status == "failed" else None})
        except Exception:                                              # noqa: BLE001
            pass

    def _finish(self, route, info, parts, metrics, started, attempt_started, connect_at, first_at, provider,
                stopped=False, interrupted=None, failures=()):
        now = time.monotonic()
        text = "".join(parts)
        ms = lambda t: int((t - started) * 1000) if t else None                       # noqa: E731
        stats = getattr(provider, "last_stats", None) if provider is not None else None
        stats = stats if isinstance(stats, dict) else None
        model = info["model"]
        active = getattr(provider, "active_model", None)
        if isinstance(active, str) and active:
            model = active
        if parts and not interrupted:
            ping_ms = ((connect_at - attempt_started) * 1000 if connect_at else
                       (first_at - attempt_started) * 1000 if first_at else (now - attempt_started) * 1000)
            self._mark_success(route, int((now - attempt_started) * 1000), max(0, int(ping_ms)))
        self.last_provider, self.last_model = route["provider"], model
        self.last_route_id, self.last_kind = route["id"], info["kind"]
        self.last_error = "; ".join(failures) or None
        self.last_duration_ms = int((now - started) * 1000)
        self.last_attempts.append({"provider": route["provider"], "route_id": route["id"], "model": model,
                                   "result": "stopped" if stopped else ("interrupted" if interrupted else "success"),
                                   "duration_ms": int((now - attempt_started) * 1000)})
        metrics.update(provider=route["provider"], model=model, route_id=route["id"], kind=info["kind"],
                       connect_ms=ms(connect_at), first_token_ms=ms(first_at), total_ms=self.last_duration_ms,
                       result="stopped" if stopped else ("interrupted" if interrupted else "success"), chars=len(text))
        if stats:
            metrics.update(load_ms=stats.get("load_ms"), eval_tokens=stats.get("eval_tokens"), eval_ms=stats.get("eval_ms"))
        self.metrics.append(metrics)
        self.last_metrics = metrics
        request_trace("request_completed", provider=route["provider"], model=model, route_id=route["id"], result=metrics["result"], total_ms=self.last_duration_ms, connect_ms=metrics.get("connect_ms"), first_token_ms=metrics.get("first_token_ms"), response_chars=len(text))
        self._ledger(metrics, metrics["result"], provider, stats)
        self._write_telemetry({"provider": route["provider"], "model": model, "result": metrics["result"],
                               "duration_ms": self.last_duration_ms, "attempts": self.last_attempts,
                               **{k: metrics.get(k) for k in ("request_id", "route_id", "kind", "stream", "connect_ms",
                                                              "first_token_ms", "total_ms", "retries", "failovers", "role")}})
        return {"text": text, "stopped": stopped, "interrupted": interrupted, "metrics": metrics,
                "provider": route["provider"], "model": model, "route_id": route["id"], "kind": info["kind"], "label": info["label"]}

    # ---------- public API ----------
    def chat(self, messages, system_prompt, temperature=0.7):
        """Whole answer at once (kept for tests, tools and as the non-streaming fallback)."""
        return self._execute(messages, system_prompt, temperature, False)["text"]

    def chat_stream(self, messages, system_prompt, temperature=0.7, on_chunk=None, on_event=None, retry_index=0, cancel_event=None):
        """Streamed answer. on_chunk(text) gets each piece; on_event(dict) gets phase changes
        (connecting / waiting / streaming / failover) with the REAL route taken from the router.
        An optional external Event lets background workers cancel before or during provider startup.

        Failover happens only before the first token. Once text has arrived it is never repeated: a connection that dies
        later ends the answer as 'interrupted' (result["interrupted"] holds the reason). Returns the result dict."""
        return self._execute(messages, system_prompt, temperature, True, on_chunk, on_event, retry_index, cancel_event)

    # ---------- native function calling ----------
    def chat_with_tools(self, messages, system_prompt, temperature=0.4, tools=None, on_event=None):
        """Try one eligible OpenAI-compatible route with native JSON-schema tools; return None if no route supports it."""
        if not tools:
            return None
        if not self._lock.acquire(blocking=False):
            raise RuntimeError("درخواست قبلی هنوز در حال انجام است؛ درخواست تکراری ارسال نشد.")
        self._cancel.clear()
        cancel_token = CancellationToken(self._cancel)
        self.last_attempts = []
        started = time.monotonic()
        started_at = datetime.now(timezone.utc).isoformat()
        request_id = uuid.uuid4().hex[:8]
        trace_token = set_trace_request_id(request_id)
        request_trace("request_start", stream=False, tool_calling=True, role=_ROLE.get() or "chat")
        attempted_route_targets = set()
        failures = []
        last_provider = None
        last_route_info = None
        emit = on_event or (lambda event: None)
        try:
            candidates = self._candidates()
            usage_blocked = self._usage_blocked_providers(candidates)
            for route in candidates:
                provider = None
                if self._cancel.is_set():
                    return {"text": "", "tool_calls": [], "stopped": True, "interrupted": None}
                if str(route.get("provider") or "") in usage_blocked:
                    self.last_attempts.append({"provider": route["provider"], "route_id": route["id"],
                                               "result": "usage_limit_blocked"})
                    continue
                quota_state = self._quota_status(route)
                if quota_state:
                    self.last_attempts.append({"provider": route["provider"], "route_id": route["id"],
                                               "result": "quota_blocked", "quota_kind": quota_state["kind"]})
                    continue
                ok, reason = self.eligibility(route)
                if not ok:
                    if reason == "model_cooldown":
                        self._record_model_cooldown_skip(route)
                    continue
                info = self.route_info(route)
                try:
                    provider = self._make_provider(route)
                    native = getattr(provider, "chat_with_tools", None)
                    if not callable(native):
                        continue
                    provider.cancel_event = cancel_token
                    route_cfg = self._provider_cfg(route)
                    endpoint = str(route_cfg.get("base_url") or route.get("provider") or "").strip().rstrip("/").casefold()
                    target_key = (endpoint, str(route.get("model") or "").strip().casefold(),
                                  str(route_cfg.get("api_key") or ""))
                    if target_key in attempted_route_targets:
                        self.last_attempts.append({"provider": route["provider"], "route_id": route["id"],
                                                   "model": route["model"], "result": "duplicate_target_skipped"})
                        continue
                    attempted_route_targets.add(target_key)
                    emit({"phase": "connecting", **info})
                    request_trace("route_selected", route_id=route["id"], provider=route.get("provider"),
                                  model=route.get("model"), stream=False, tool_calling=True)
                    self._active = provider
                    result = run_with_retry(lambda: native(messages, system_prompt, temperature, tools), cancel_event=cancel_token)
                    if cancel_token.is_set():
                        return {"text": "", "tool_calls": [], "stopped": True, "interrupted": None}
                    if result is None:                         # this model/provider explicitly lacks native tool support
                        self._active = None
                        continue
                    elapsed = int((time.monotonic() - started) * 1000)
                    self._mark_success(route, elapsed)
                    active_model = getattr(provider, "active_model", None)
                    model = active_model if isinstance(active_model, str) and active_model else route["model"]
                    self.last_provider, self.last_model, self.last_route_id = route["provider"], model, route["id"]
                    self.last_kind, self.last_error, self.last_duration_ms = info["kind"], None, elapsed
                    metrics = {"request_id": request_id, "started_at": started_at,
                               "stream": False, "retries": 0, "failovers": len(failures), "provider": route["provider"],
                               "model": model, "route_id": route["id"], "kind": info["kind"],
                               "total_ms": elapsed, "result": "tool_call" if result.get("tool_calls") else "success",
                               "chars": len(result.get("text") or ""), "role": _ROLE.get() or None}
                    self.last_metrics = metrics
                    self.metrics.append(metrics)
                    self.last_attempts.append({
                        "provider": route["provider"],
                        "route_id": route["id"],
                        "model": model,
                        "result": metrics["result"],
                        "duration_ms": elapsed,
                    })
                    stats = getattr(provider, "last_stats", None)
                    stats = stats if isinstance(stats, dict) else None
                    if stats:
                        metrics.update(
                            load_ms=stats.get("load_ms"),
                            eval_tokens=stats.get("eval_tokens"),
                            eval_ms=stats.get("eval_ms"),
                        )
                    # Native function-calling requests are real provider requests too.
                    # Record reported token usage and metadata just like the streaming path.
                    self._ledger(metrics, metrics["result"], provider, stats)
                    request_trace("request_completed", provider=route["provider"], model=model, route_id=route["id"],
                                  result=metrics["result"], total_ms=elapsed)
                    self._write_telemetry({
                        "provider": route["provider"],
                        "model": model,
                        "result": metrics["result"],
                        "duration_ms": elapsed,
                        "attempts": self.last_attempts,
                        **{key: metrics.get(key) for key in (
                            "request_id", "route_id", "kind", "stream", "connect_ms",
                            "first_token_ms", "total_ms", "retries", "failovers", "role",
                            "load_ms", "eval_tokens", "eval_ms",
                        )},
                    })
                    return {**result, "provider": route["provider"], "model": model, "route_id": route["id"],
                            "kind": info["kind"], "label": info["label"], "metrics": metrics,
                            "stopped": False, "interrupted": None}
                except Exception as exc:                              # noqa: BLE001
                    decision = self.retry_policy.decide(
                        exc, request_repeatable=False, partial_output=False, cancelled=cancel_token.is_set(),
                    )
                    request_trace("retry_decision", route_id=route["id"], retryable=decision.retryable,
                                  retry_same_target=decision.retry_same_target, decision=decision.reason)
                    if decision.reason == "cancelled":
                        return {"text": "", "tool_calls": [], "stopped": True, "interrupted": None}
                    if not decision.continue_with_alternative:
                        break
                    last_provider = provider
                    last_route_info = {**self.route_info(route), "route": route}
                    secrets = (self._provider_cfg(route).get("api_key"),)
                    kind, status, _cooldown = self._mark_failure(route, exc, secrets)
                    request_trace("route_failed", route_id=route["id"], provider=route.get("provider"),
                                  model=route.get("model"), error_kind=kind, status_code=status)
                    failures.append(f"{route['id']}: {redact(exc, *secrets)}")
                    self.last_attempts.append({"provider": route["provider"], "route_id": route["id"],
                                               "result": "error", "error_kind": kind, "status_code": status})
            if failures:
                elapsed = int((time.monotonic() - started) * 1000)
                route_info = last_route_info or {}
                route = route_info.get("route") or {}
                metrics = {
                    "request_id": request_id,
                    "started_at": started_at,
                    "stream": False,
                    "retries": 0,
                    "failovers": max(0, len(failures) - 1),
                    "provider": route.get("provider"),
                    "model": route.get("model"),
                    "route_id": route.get("id"),
                    "kind": route_info.get("kind"),
                    "total_ms": elapsed,
                    "result": "failed",
                    "chars": 0,
                    "role": _ROLE.get() or None,
                }
                self.last_provider = metrics["provider"]
                self.last_model = metrics["model"]
                self.last_route_id = metrics["route_id"]
                self.last_kind = metrics["kind"]
                self.last_error = "\n".join(failures)
                self.last_duration_ms = elapsed
                self.last_metrics = metrics
                self.metrics.append(metrics)
                stats = getattr(last_provider, "last_stats", None)
                stats = stats if isinstance(stats, dict) else None
                if stats:
                    metrics.update(
                        load_ms=stats.get("load_ms"),
                        eval_tokens=stats.get("eval_tokens"),
                        eval_ms=stats.get("eval_ms"),
                    )
                self._ledger(metrics, "failed", last_provider, stats)
                self._write_telemetry({
                    "provider": metrics["provider"],
                    "model": metrics["model"],
                    "result": "failed",
                    "duration_ms": elapsed,
                    "attempts": self.last_attempts,
                    "request_id": request_id,
                    "route_id": metrics["route_id"],
                    "kind": metrics["kind"],
                    "stream": False,
                    "failovers": metrics["failovers"],
                    "retries": 0,
                    "role": metrics["role"],
                    "load_ms": metrics.get("load_ms"),
                    "eval_tokens": metrics.get("eval_tokens"),
                    "eval_ms": metrics.get("eval_ms"),
                })
                raise RuntimeError("همه‌ی Routeهای سازگار با Native Function Calling ناموفق بودند:\n" + "\n".join(failures))
            return None
        finally:
            request_trace("request_end", duration_ms=int((time.monotonic() - started) * 1000))
            reset_trace_request_id(trace_token)
            self._active = None
            self._lock.release()

    # ---------- tests / benchmark (explicit, one route at a time, never parallel) ----------
    def test_route(self, route_id):
        """Real connection test of ONE route. Returns (ok, message, ms) and updates its health."""
        route = next((r for r in self.routes() if r["id"] == route_id), None)
        if route is None:
            return False, "این Route وجود ندارد.", None
        cfg = self._provider_cfg(route)
        t0 = time.monotonic()
        try:
            if route["provider"] == "ollama":
                client = self._make_provider(route)
                client.num_predict = 32
                client.chat([{"role": "user", "content": "OK"}], "Reply with only: OK", 0.1)
                ok, msg = True, "اتصال و دریافت پاسخ موفق بود."
            else:
                # Route tests must get the same total response budget as real chat.
                # This matters for Gemini thinking models such as Hydrogen.
                test_timeout = max(1, int(route_model.effective_timeout(route, cfg) or 15))
                merged = {
                    **cfg,
                    "model": route["model"],
                    "timeout": test_timeout,
                }
                ok, msg = probe_provider(
                    route["provider"], merged, timeout=test_timeout
                )
        except Exception as exc:                                                    # noqa: BLE001
            ok, msg = False, redact(exc, cfg.get("api_key"))[:400]
        ms = int((time.monotonic() - t0) * 1000)
        if ok:
            self._mark_success(route, ms)
        else:
            self.runtime_state.update_state(route_id, {
                "last_attempt_at": time.time(), "health": "down",
                "last_error": redact(msg, cfg.get("api_key"))[:300], "last_ms": None,
            }, increments={"failures": 1})
        return ok, msg, ms

    def benchmark(self, route_ids, prompt="سلام! خودت را در یک جمله کوتاه معرفی کن.", max_tokens=48, on_progress=None):
        """Measure connect time, time-to-first-token, total time and speed for the chosen routes, ONE AT A TIME.
        Cloud routes use a little API quota (48 tokens each), so the caller asks the person first."""
        if not self._lock.acquire(blocking=False):
            raise RuntimeError("یک درخواست دیگر در حال انجام است؛ بعد از پایان آن Benchmark را اجرا کن.")
        try:
            return self._benchmark_locked(route_ids, prompt, max_tokens, on_progress)
        finally:
            self._active = None
            self._lock.release()

    def _benchmark_locked(self, route_ids, prompt, max_tokens, on_progress):
        results = []
        by_id = {r["id"]: r for r in self.routes()}
        self._cancel.clear()
        for rid in route_ids:
            route = by_id.get(rid)
            if route is None or self._cancel.is_set():
                continue
            info = self.route_info(route)
            if on_progress:
                on_progress({"phase": "running", **info})
            row = {**info, "ok": False, "connect_ms": None, "first_token_ms": None, "total_ms": None, "chars": 0,
                   "tokens": None, "speed": None, "unit": "chars/s", "error": None}
            t0 = time.monotonic()
            connect_at = first_at = None
            parts = []
            provider = None
            secrets = (self._provider_cfg(route).get("api_key"),)
            try:
                provider = self._make_provider(route)
                provider.cancel_event = self._cancel
                self._active = provider

                def on_connect():
                    nonlocal connect_at
                    connect_at = time.monotonic()
                for chunk in provider.stream([{"role": "user", "content": prompt}], "پاسخ را کوتاه بده.", 0.3,
                                             on_connect=on_connect, max_tokens=max_tokens):
                    if self._cancel.is_set():
                        break
                    if chunk and first_at is None:
                        first_at = time.monotonic()
                    parts.append(chunk)
                    if self._cancel.is_set():
                        break
                end = time.monotonic()
                if self._cancel.is_set():
                    parts.clear()
                    row.update(cancelled=True, error="درخواست لغو شد.")
                text = "".join(parts)
                row.update(ok=bool(text), chars=len(text), total_ms=int((end - t0) * 1000),
                           connect_ms=int((connect_at - t0) * 1000) if connect_at else None,
                           first_token_ms=int((first_at - t0) * 1000) if first_at else None)
                stats = getattr(provider, "last_stats", None)
                if isinstance(stats, dict) and stats.get("eval_tokens") and stats.get("eval_ms"):
                    row.update(tokens=stats["eval_tokens"], speed=round(stats["eval_tokens"] / (stats["eval_ms"] / 1000), 1), unit="tok/s",
                               load_ms=stats.get("load_ms"))
                elif first_at and end > first_at and text:
                    row["speed"] = round(len(text) / (end - first_at), 1)
                if not self._cancel.is_set() and route["provider"] == "ollama" and hasattr(provider, "running"):  # optional RAM / VRAM snapshot
                    try:
                        for m in provider.running():
                            if str(m.get("name", "")).split(":")[0] == str(getattr(provider, "active_model", "")).split(":")[0]:
                                size, vram = int(m.get("size") or 0), int(m.get("size_vram") or 0)
                                if size:
                                    row.update(model_gb=round(size / 1e9, 1), gpu_pct=round(100 * vram / size))
                                break
                    except Exception:                                                     # noqa: BLE001 - optional extra info
                        pass
                if not text and not row.get("cancelled"):
                    row["error"] = "پاسخ خالی"
                if row["ok"]:
                    ping = row.get("connect_ms")
                    if ping is None:
                        ping = row.get("first_token_ms")
                    self._mark_success(route, row["total_ms"], ping)
            except Exception as exc:                                              # noqa: BLE001
                row["error"] = redact(exc, *secrets)[:200]
                self._mark_failure(route, exc, secrets)
            finally:
                self._active = None
            self.benchmarks.append(row)
            self._write_telemetry({"benchmark": True, **{k: row.get(k) for k in ("provider", "model", "kind", "ok", "connect_ms", "first_token_ms",
                                                                                 "total_ms", "chars", "tokens", "speed", "unit")}},
                                  "route_benchmark.jsonl")
            results.append(row)
            if on_progress:
                on_progress({"phase": "done", **row})
        return results

    def status(self):
        from . import usage
        now = time.monotonic()
        out = []
        for route in self.routes():
            ok, reason = self.eligibility(route)
            st = self.runtime_state.state_snapshot(route["id"])
            out.append({"name": route["id"], "provider": route["provider"], "model": route["model"],
                        "kind": route_model.provider_kind(route["provider"], self._provider_cfg(route)),
                        "enabled": ok or reason in ("cooldown", "model_cooldown"), "reason": reason,
                        "cooldown": int(self._route_cooldown_remaining(route, now=now)),
                        "health": st["health"], "last_error": st["last_error"], "last_ms": st["last_ms"],
                        "policy_decision": next((d["reason"] for d in self.last_route_decisions
                                                 if d["route_id"] == str(route.get("id") or "")), None),
                        "network_policy": normalize_network_policy(self.settings.get("network_policy")),
                        "quota_block": (self._quota_status(route) or {}).get("kind"),
                        "usage_limit": usage.limit_state("provider", str(route.get("provider") or "")),
                        "failure_class": st.get("failure_class"), "retryable": st.get("retryable")})
        return out
