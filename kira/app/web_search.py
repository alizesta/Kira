"""Application policy for one-shot Web and image search from Chat.

Search engines and transport remain in :mod:`kira.websearch`; this service owns
provider credential selection, follow-up query rewriting, search request options,
and normalization of search evidence for the Chat application boundary.
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Callable, Mapping, Sequence

from .. import websearch


@dataclass(frozen=True)
class WebSearchOptions:
    query: str
    api_key: str
    depth: str
    fallback: bool
    gemini: tuple[str, str] | None
    user_text: str
    rewrite: Callable[[], str] | None = None
    images: tuple[Mapping[str, Any], ...] = ()
    describe: Callable[[], Any] | None = None
    gemini_routes: tuple[tuple[str, str, str], ...] = ()

    @property
    def available(self) -> bool:
        return bool(self.api_key or self.fallback)


class WebSearchApplicationService:
    """Own provider selection and query policy; contains no Qt dependencies."""

    IMAGE_QUERY_ASK = "این تصویر چیست؟ فقط عبارت جست‌وجو را بنویس."
    SEARCH_QUERY_PROMPT = (
        "You are a search-query writer. Read the recent conversation only to resolve references, then extract the "
        "current user's actual information need into ONE short, precise search-engine query (prefer 3-10 words; never "
        "more than 12). Keep exact names, product/model identifiers, dates and numbers when relevant. Remove greetings, "
        "small talk, politeness, filler, slash-command prefixes and requests addressed to the assistant. Do not copy "
        "the full user sentence. Do not add facts or broaden the topic. Output only the query, with no quotes or explanation. "
        "If there is no concrete lookup target, output EMPTY."
    )
    WEB_TEST_QUERY = "آهنگ تو که معنای عشقی"
    MISSING_KEY_MESSAGE = (
        "🌐 برای جست‌وجوی وب کلید Tavily لازم است (تب عمومی ← «کلید جست‌وجوی وب»؛ "
        "رایگان از tavily.com). بدون وب ادامه می‌دهم."
    )

    @classmethod
    def missing_key_message(cls) -> str:
        """Return the user-facing message without exposing service internals."""
        return cls.MISSING_KEY_MESSAGE

    @staticmethod
    def explicit_no_web(text: str) -> bool:
        """Whether the current user message explicitly forbids internet lookup."""
        return websearch.explicit_no_web(text)

    @staticmethod
    def can_search(settings: Mapping[str, Any]) -> bool:
        return bool(str(settings.get("tavily_api_key", "")).strip() or settings.get("web_fallback", True))

    @staticmethod
    def gemini_route_credentials(settings: Mapping[str, Any]) -> tuple[tuple[str, str, str], ...]:
        """Return unique Google credentials in manual/default/remaining Route order."""
        providers = settings.get("providers") or {}
        routes = [
            route for route in (settings.get("routes") or [])
            if isinstance(route, Mapping)
        ]
        ordered = []
        by_id = {str(route.get("id") or ""): route for route in routes}
        for route_id in (
            str(settings.get("manual_route_id") or ""),
            str(settings.get("default_route_id") or ""),
        ):
            selected = by_id.get(route_id) if route_id else None
            if selected is not None and selected not in ordered:
                ordered.append(selected)
        ordered.extend(route for route in routes if route not in ordered)

        credentials, seen_keys = [], set()
        for route in ordered:
            if route.get("enabled", True) is False:
                continue
            provider_id = str(route.get("provider") or "")
            config = providers.get(provider_id) or {}
            base_url = str(config.get("base_url") or "").casefold()
            is_google = provider_id.casefold() == "google" or "generativelanguage.googleapis.com" in base_url
            api_key = str(config.get("api_key") or "").strip()
            if (
                not is_google
                or config.get("enabled", True) is False
                or not api_key
                or api_key in seen_keys
            ):
                continue
            selected_model = str(route.get("model") or "").strip().removeprefix("models/")
            candidates = websearch._gemini_search_models(selected_model)
            model = candidates[0] if candidates else "gemini-3.8-flash"
            credentials.append((api_key, model, str(route.get("id") or "")))
            seen_keys.add(api_key)

        # Preserve the legacy provider fallback only when no active Google Route resolved.
        if not credentials and not routes:
            for provider_id, config in providers.items():
                config = config or {}
                base_url = str(config.get("base_url") or "").casefold()
                is_google = str(provider_id).casefold() == "google" or "generativelanguage.googleapis.com" in base_url
                api_key = str(config.get("api_key") or "").strip()
                if is_google and config.get("enabled", True) is not False and api_key:
                    candidates = websearch._gemini_search_models(config.get("model"))
                    credentials.append((api_key, candidates[0] if candidates else "gemini-3.8-flash", ""))
                    break
        return tuple(credentials)

    @staticmethod
    def gemini_credentials(settings: Mapping[str, Any]) -> tuple[str, str] | None:
        """Compatibility accessor for the first configured Google Route."""
        credentials = WebSearchApplicationService.gemini_route_credentials(settings)
        return credentials[0][:2] if credentials else None

    @classmethod
    def make_image_query(cls, images: Sequence[Mapping[str, Any]], hint: str, client: Any) -> Any:
        """Ask the active vision-capable chat client for a short search phrase."""
        message = {
            "role": "user",
            "content": hint or cls.IMAGE_QUERY_ASK,
            "images": list(images or []),
        }
        return client.chat([message], websearch.IMAGE_QUERY_PROMPT, 0.1)

    @classmethod
    def make_search_query(
        cls,
        history: Sequence[Mapping[str, Any]],
        fallback: str,
        client: Any,
        gemini: tuple[str, str] | None = None,
    ) -> str:
        """Ask the active model for a concise query; never send the raw user sentence on failure."""
        import re

        messages = [dict(item) for item in list(history or [])[-6:] if isinstance(item, Mapping)]
        current = re.sub(r"^\s*/(?:web|search|سرچ)\s+", "", str(fallback or ""), flags=re.I).strip()
        last_user = next(
            (str(item.get("content") or "").strip() for item in reversed(messages) if item.get("role") == "user"),
            "",
        )
        if current and current not in last_user:
            messages.append({"role": "user", "content": current[:600]})
        if gemini and gemini[0]:
            line = websearch.gemini_query_rewrite(
                messages, cls.SEARCH_QUERY_PROMPT, gemini[0], gemini[1]
            )
        else:
            line = websearch.clean_query(client.chat(messages, cls.SEARCH_QUERY_PROMPT, 0.1))
        if line.casefold() in {"empty", "none", "no query", "n/a"}:
            return ""
        raw_words = current.split()
        if line.casefold() == current.casefold() and len(raw_words) > 5:
            return ""
        return line if 2 <= len(line) <= 140 else ""

    def plan_request(
        self,
        text: str,
        settings: Mapping[str, Any],
        tool_plan: Any | None = None,
        *,
        force_web: bool = False,
    ) -> tuple[str | None, bool]:
        """Choose whether a Chat turn should use one-shot Web Search.

        Keep command parsing and automatic-search suppression out of the UI
        mixin. A strong local/tool plan or a dedicated web-tool plan takes
        precedence over automatic search; an explicit /web request wins unless
        the same current message explicitly forbids web access.
        """
        user_text = str(text or "")
        # A direct opt-out is stronger than auto-search, /web metadata, and tool plans.
        if websearch.explicit_no_web(user_text):
            return None, False
        enabled = bool(
            settings.get("web_search", True)
            or user_text.lstrip().startswith("/")
            or force_web
        )
        if not enabled:
            return None, False
        if force_web:
            return user_text.strip()[:300], True

        query, forced = websearch.plan(user_text)

        if query and not forced and tool_plan is not None:
            if getattr(tool_plan, "strong", False) or getattr(tool_plan, "web", False):
                return None, False
        return query, forced

    def web_search_options(
        self,
        settings: Mapping[str, Any],
        query: str,
        history: Sequence[Mapping[str, Any]],
        client: Any,
    ) -> WebSearchOptions:
        key = str(settings.get("tavily_api_key", "")).strip()
        fallback = bool(settings.get("web_fallback", True))
        gemini_routes = self.gemini_route_credentials(settings)
        gemini = gemini_routes[0][:2] if gemini_routes else None
        recent = list(history or [])[-6:]
        rewrite = lambda c=client, h=recent, q=query, g=gemini: self.make_search_query(h, q, c, g)
        return WebSearchOptions(
            query=query,
            api_key=key,
            depth=str(settings.get("web_depth", "basic")),
            fallback=fallback,
            gemini=gemini,
            user_text=query,
            rewrite=rewrite,
            gemini_routes=gemini_routes,
        )

    def image_search_options(
        self,
        settings: Mapping[str, Any],
        hint: str,
        images: Sequence[Mapping[str, Any]],
        client: Any,
    ) -> WebSearchOptions:
        key = str(settings.get("tavily_api_key", "")).strip()
        fallback = bool(settings.get("web_fallback", True))
        gemini_routes = self.gemini_route_credentials(settings)
        gemini = gemini_routes[0][:2] if gemini_routes else None
        image_list = tuple(images or ())
        describe = lambda c=client, items=image_list, text=hint: self.make_image_query(items, text, c)
        return WebSearchOptions(
            query=hint or "تصویر",
            api_key=key,
            depth=str(settings.get("web_depth", "basic")),
            fallback=fallback,
            gemini=gemini,
            user_text=hint,
            images=image_list,
            describe=describe,
            gemini_routes=gemini_routes,
        )

    @staticmethod
    def merge_search_content(base_content, images, addition, *, image_search: bool = False):
        """Attach search evidence without dropping prepared files, text or image payloads.

        The Chat controller marks a turn with ``live_game_frame_attached`` when a real
        Game Mode frame is part of the provider request. Rebuilding the turn payload
        after a web/image search must not silently drop that provenance flag, or the
        model would be told no live frame was attached while the image is present.
        """
        live_frame = bool(
            isinstance(base_content, dict)
            and base_content.get("live_game_frame_attached") is True
            and images
        )
        if isinstance(base_content, dict) and "files" in base_content and "text" in base_content:
            updated = dict(base_content)
            current_text = str(updated.get("text") or "").strip()
            if not current_text:
                if images and image_search:
                    current_text = "این تصویر چیست؟ با کمک نتایج جست‌وجوی وب بگو."
                elif images:
                    current_text = "این تصویر را ببین و نظرت را بگو."
                elif updated.get("files"):
                    current_text = "این فایل را بخوان و درباره‌اش نظر بده."
            updated["text"] = (current_text + "\n\n" if current_text else "") + str(addition or "")
            updated["images"] = list(images or [])
            updated["search"] = bool(image_search)
            if live_frame:
                updated["live_game_frame_attached"] = True
            else:
                updated.pop("live_game_frame_attached", None)
            return updated
        if isinstance(base_content, dict) and "model" in base_content:
            # Legacy compose() payload: extend its model text. Stringifying the whole
            # dict would put the base64 image data into the prompt text.
            merged = dict(base_content)
            merged["model"] = str(base_content.get("model") or "") + "\n\n" + str(addition or "")
            merged["images"] = list(images or [])
            if live_frame:
                merged["live_game_frame_attached"] = True
            else:
                merged.pop("live_game_frame_attached", None)
            return merged
        merged = {
            "model": str(base_content or "") + "\n\n" + str(addition or ""),
            "images": list(images or []),
        }
        if live_frame:
            merged["live_game_frame_attached"] = True
        return merged

    @staticmethod
    def diagnose(
        api_key: str,
        depth: str,
        probe: str,
        gemini: tuple[str, str] | None = None,
    ) -> Any:
        """Run the configured-engine connectivity diagnostic outside the UI layer."""
        return websearch.diagnose(api_key, depth, probe, gemini)

    @staticmethod
    def engine_label(engine: str | None) -> str:
        """Return the presentation label for the engine that supplied search results."""
        return websearch.ENGINE_NAMES.get(str(engine or ""), "وب")

    @staticmethod
    def format_evidence(result: Mapping[str, Any]) -> str:
        """Format bounded source evidence for the Chat context."""
        return websearch.format_block(dict(result))

    @staticmethod
    def failure_reply(reason: str) -> str:
        """Create the explicit no-result response without asking the model to improvise."""
        return websearch.failure_reply(reason)

    @staticmethod
    def parse_web_command(text: str) -> Any:
        """Parse an explicit or automatic one-shot web command."""
        return websearch.plan(str(text or ""))

    @staticmethod
    def parse_image_command(text: str) -> Any:
        """Parse an explicit image-search command."""
        return websearch.image_command(str(text or ""))

    @staticmethod
    def assessment_text(assessment: Mapping[str, Any] | None) -> str:
        if not assessment or not assessment.get("phrase"):
            return ""
        if assessment.get("matched"):
            sources = "، ".join(str(number) for number in assessment["matched"])
            return f"عبارت جست‌وجو در منبع {sources} عیناً دیده شد."
        return (
            f"⚠ عبارت جست‌وجو در هیچ‌کدام از {assessment.get('checked', 0)} "
            "منبع خوانده‌شده عیناً پیدا نشد."
        )
