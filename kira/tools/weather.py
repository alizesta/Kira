"""Shared, request-driven weather lookup for every built-in character.

Weather forecasts are live external data and deliberately separate from the
character-owned news feeds. Open-Meteo is used through the existing SSRF-safe
WebIntel fetcher; no API key, user location inference, or persistent storage.
"""
from __future__ import annotations

import json
import re
from urllib.parse import urlencode

from ..webintel import netguard
from .registry import Tool, Param, ToolError, READ


GEOCODING_URL = "https://geocoding-api.open-meteo.com/v1/search"
FORECAST_URL = "https://api.open-meteo.com/v1/forecast"
WEATHER_INTENT = re.compile(
    r"(?:آب\s*و\s*هوا|هوای?|هواشناسی|باران|بارون|بارندگی|برف|دما|درجه|رطوبت|پیش.?بینی|"
    r"\bweather\b|\bforecast\b|\brain\b|\bsnow\b|\btemperature\b|\bhumidity\b)",
    re.I,
)

_WMO_FA = {
    0: "آسمان صاف",
    1: "عمدتاً صاف",
    2: "نیمه‌ابری",
    3: "ابری",
    45: "مه",
    48: "مه یخ‌زده",
    51: "نم‌نم باران خفیف",
    53: "نم‌نم باران",
    55: "نم‌نم باران شدید",
    56: "باران یخ‌زن خفیف",
    57: "باران یخ‌زن شدید",
    61: "باران خفیف",
    63: "باران",
    65: "باران شدید",
    66: "باران یخ‌زن خفیف",
    67: "باران یخ‌زن شدید",
    71: "برف خفیف",
    73: "برف",
    75: "برف شدید",
    77: "دانه‌های برف",
    80: "رگبار خفیف",
    81: "رگبار",
    82: "رگبار شدید",
    85: "رگبار برف خفیف",
    86: "رگبار برف شدید",
    95: "رعدوبرق",
    96: "رعدوبرق همراه تگرگ خفیف",
    99: "رعدوبرق همراه تگرگ شدید",
}


def _number(value, unit: str = "", decimals: int = 1) -> str:
    try:
        number = float(value)
    except (TypeError, ValueError):
        return "نامشخص"
    if decimals <= 0:
        shown = str(int(round(number)))
    else:
        shown = f"{number:.{decimals}f}".rstrip("0").rstrip(".")
    return shown + unit


def _weather_description(value) -> str:
    try:
        code = int(value)
    except (TypeError, ValueError):
        return "وضعیت نامشخص"
    return _WMO_FA.get(code, f"کد وضعیت هوا {code}")


def _request_json(url: str, *, label: str) -> dict:
    """Fetch a bounded JSON response through WebIntel's SSRF and redirect guard."""
    try:
        response = netguard.fetch(
            url,
            timeout=8,
            max_bytes=120_000,
            max_redirects=2,
            total_timeout=14,
            accept_lang="fa,en;q=0.8",
        )
    except netguard.GuardError as exc:
        raise ToolError(f"دریافت {label} ناموفق بود: {exc}") from exc
    if int(response.status or 0) != 200:
        raise ToolError(f"سرویس {label} پاسخ HTTP {response.status} برگرداند.")
    try:
        payload = json.loads(response.body.decode("utf-8", errors="strict"))
    except (UnicodeError, ValueError, AttributeError) as exc:
        raise ToolError(f"پاسخ {label} قابل‌خواندن نبود.") from exc
    if not isinstance(payload, dict):
        raise ToolError(f"ساختار پاسخ {label} معتبر نیست.")
    if payload.get("error"):
        reason = " ".join(str(payload.get("reason") or "درخواست نامعتبر").split())[:180]
        raise ToolError(f"سرویس {label} خطا داد: {reason}")
    return payload


def _normalise_place(value: object) -> str:
    text = str(value or "").strip().casefold()
    text = text.replace("ي", "ی").replace("ك", "ک")
    return re.sub(r"[^\w]+", "", text)


def _resolve_location(query: str) -> dict:
    params = urlencode({"name": query, "count": 5, "language": "fa", "format": "json"})
    payload = _request_json(GEOCODING_URL + "?" + params, label="جست‌وجوی شهر")
    results = [item for item in payload.get("results", []) if isinstance(item, dict)]
    if not results:
        raise ToolError(
            f"مکان «{query}» پیدا نشد. نام شهر را همراه کشور یا استان بنویس."
        )

    base_name = query.split(",", 1)[0].strip()
    exact = [
        item for item in results
        if _normalise_place(item.get("name")) == _normalise_place(base_name)
    ]
    candidates = exact or results
    candidates.sort(key=lambda item: int(item.get("population") or 0), reverse=True)

    # Avoid choosing between two similarly sized cities with the same name
    # in different countries when the user did not specify a country.
    if "," not in query and len(candidates) > 1:
        first, second = candidates[0], candidates[1]
        country_a = str(first.get("country_code") or "")
        country_b = str(second.get("country_code") or "")
        pop_a = int(first.get("population") or 0)
        pop_b = int(second.get("population") or 0)
        if country_a and country_b and country_a != country_b and pop_b and pop_a <= pop_b * 3:
            choices = []
            for item in candidates[:4]:
                label = ", ".join(
                    str(item.get(key)).strip()
                    for key in ("name", "admin1", "country")
                    if item.get(key)
                )
                if label and label not in choices:
                    choices.append(label)
            raise ToolError(
                "این نام به چند شهر می‌خورد؛ کشور یا استان را مشخص کن: "
                + "؛ ".join(choices)
            )
    selected = candidates[0]
    try:
        latitude = float(selected["latitude"])
        longitude = float(selected["longitude"])
    except (KeyError, TypeError, ValueError) as exc:
        raise ToolError("مختصات شهر از سرویس مکان‌یابی دریافت نشد.") from exc
    if not (-90 <= latitude <= 90 and -180 <= longitude <= 180):
        raise ToolError("مختصات دریافت‌شده برای این شهر معتبر نیست.")
    return selected


def _location_label(place: dict) -> str:
    parts = []
    for key in ("name", "admin1", "country"):
        value = " ".join(str(place.get(key) or "").split())
        if value and value not in parts:
            parts.append(value)
    return "، ".join(parts) or "مکان انتخاب‌شده"


def get_weather(args: dict) -> str:
    """Return current model conditions and a bounded local forecast for one city."""
    query = " ".join(str((args or {}).get("location") or "").split())
    if len(query) < 2 or len(query) > 120:
        raise ToolError("نام شهر را مشخص کن؛ مثلاً «تهران، ایران».")
    try:
        query = netguard.safe_query(query, limit=120)
    except netguard.GuardError as exc:
        raise ToolError(f"مکان برای ارسال به سرویس هواشناسی امن نیست: {exc}") from exc
    try:
        days = max(1, min(int((args or {}).get("days", 3)), 5))
    except (TypeError, ValueError, OverflowError):
        days = 3

    place = _resolve_location(query)
    timezone = str(place.get("timezone") or "auto")
    params = {
        "latitude": place["latitude"],
        "longitude": place["longitude"],
        "current": (
            "temperature_2m,relative_humidity_2m,apparent_temperature,"
            "precipitation,weather_code,wind_speed_10m"
        ),
        "hourly": "temperature_2m,precipitation_probability,precipitation,weather_code",
        "daily": (
            "weather_code,temperature_2m_max,temperature_2m_min,"
            "precipitation_probability_max,precipitation_sum"
        ),
        "forecast_days": days,
        "timezone": timezone,
        "temperature_unit": "celsius",
        "wind_speed_unit": "kmh",
        "precipitation_unit": "mm",
    }
    forecast_url = FORECAST_URL + "?" + urlencode(params)
    forecast = _request_json(forecast_url, label="پیش‌بینی آب‌وهوا")

    current = forecast.get("current") or {}
    hourly = forecast.get("hourly") or {}
    daily = forecast.get("daily") or {}
    if not current and not daily:
        raise ToolError("سرویس هواشناسی دادهٔ فعلی یا پیش‌بینی معتبری برنگرداند.")

    lines = [
        f"آب‌وهوا برای {_location_label(place)}",
        f"زمان محلی داده: {current.get('time') or 'نامشخص'} · منطقهٔ زمانی: {forecast.get('timezone') or timezone}",
    ]
    if current:
        lines.append(
            "وضعیت فعلی مدل: "
            + _weather_description(current.get("weather_code"))
            + f"؛ دما {_number(current.get('temperature_2m'), '°C')}"
            + f"؛ دمای حس‌شده {_number(current.get('apparent_temperature'), '°C')}"
            + f"؛ رطوبت {_number(current.get('relative_humidity_2m'), '%', 0)}"
            + f"؛ باد {_number(current.get('wind_speed_10m'), ' km/h')}"
        )
        precipitation = current.get("precipitation")
        if precipitation is not None:
            lines.append(f"بارش در بازهٔ فعلی مدل: {_number(precipitation, ' mm')}")

    hourly_times = hourly.get("time") or []
    probabilities = hourly.get("precipitation_probability") or []
    rainfall = hourly.get("precipitation") or []
    current_time = str(current.get("time") or "")
    start = next(
        (i for i, item in enumerate(hourly_times) if str(item) >= current_time),
        0,
    )
    end = min(len(hourly_times), start + 12)
    next_probabilities = [
        (i, probabilities[i]) for i in range(start, min(end, len(probabilities)))
        if probabilities[i] is not None
    ]
    if next_probabilities:
        peak_index, peak_probability = max(next_probabilities, key=lambda item: float(item[1]))
        peak_time = str(hourly_times[peak_index])[-5:]
        peak_rain = rainfall[peak_index] if peak_index < len(rainfall) else None
        lines.append(
            f"تا ۱۲ ساعت آینده: بیشترین احتمال بارش {_number(peak_probability, '%', 0)}"
            f" حوالی {peak_time}"
            + (f" (مقدار مدل {_number(peak_rain, ' mm')})" if peak_rain is not None else "")
        )

    daily_times = daily.get("time") or []
    codes = daily.get("weather_code") or []
    highs = daily.get("temperature_2m_max") or []
    lows = daily.get("temperature_2m_min") or []
    rain_probs = daily.get("precipitation_probability_max") or []
    rain_sums = daily.get("precipitation_sum") or []
    if daily_times:
        lines.append("پیش‌بینی روزهای آینده:")
        for index, day in enumerate(daily_times[:days]):
            description = _weather_description(codes[index] if index < len(codes) else None)
            high = highs[index] if index < len(highs) else None
            low = lows[index] if index < len(lows) else None
            chance = rain_probs[index] if index < len(rain_probs) else None
            amount = rain_sums[index] if index < len(rain_sums) else None
            row = (
                f"- {day}: {description}، کمینه {_number(low, '°C')}، "
                f"بیشینه {_number(high, '°C')}"
            )
            if chance is not None:
                row += f"، احتمال بارش تا {_number(chance, '%', 0)}"
            if amount is not None:
                row += f"، مجموع بارش مدل {_number(amount, ' mm')}"
            lines.append(row)

    lines.extend([
        "این مقادیر پیش‌بینی مدل هواشناسی‌اند، نه اندازه‌گیری مستقیم ایستگاه محلی.",
        "منبع داده: Open-Meteo · https://open-meteo.com/ · "
        + forecast_url,
    ])
    return "\n".join(lines)[:4200]


def register_weather_tool(registry):
    """Register one shared read-only weather tool in the common web category."""
    return registry.register(Tool(
        "get_weather",
        "Get current model weather, next-12-hour rain probability and a 1-5 day city forecast. Use for direct weather questions; location must be stated by the user or clear from this conversation, never inferred from IP.",
        get_weather,
        (
            Param("location", "string", "City and optional province/country, e.g. Tehran, Iran", True),
            Param("days", "integer", "Forecast length from 1 to 5 days; default 3", False, 3),
        ),
        READ,
        ("web",),
        intent_rx=WEATHER_INTENT,
        external=True,
        max_chars=5000,
    ))
