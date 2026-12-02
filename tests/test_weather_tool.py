"""Shared request-driven weather lookup regressions."""
import json
import unittest
from urllib.parse import parse_qs, urlsplit
from unittest import mock

from kira.tools.registry import OK, ToolError, ToolRegistry
from kira.tools.weather import get_weather, register_weather_tool
from kira.tools import protocol


class _Fetched:
    def __init__(self, payload):
        self.status = 200
        self.body = json.dumps(payload, ensure_ascii=False).encode("utf-8")


def _geo():
    return {
        "results": [{
            "name": "تهران",
            "admin1": "استان تهران",
            "country": "ایران",
            "country_code": "IR",
            "latitude": 35.6892,
            "longitude": 51.3890,
            "timezone": "Asia/Tehran",
            "population": 8000000,
        }]
    }


def _forecast():
    return {
        "timezone": "Asia/Tehran",
        "current": {
            "time": "2026-12-02T08:00",
            "temperature_2m": 6.4,
            "relative_humidity_2m": 48,
            "apparent_temperature": 4.1,
            "precipitation": 0.0,
            "weather_code": 3,
            "wind_speed_10m": 8.2,
        },
        "hourly": {
            "time": ["2026-12-02T09:00", "2026-12-02T10:00", "2026-12-02T11:00"],
            "temperature_2m": [7, 8, 9],
            "precipitation_probability": [10, 65, 30],
            "precipitation": [0, 0.2, 0.1],
            "weather_code": [3, 61, 61],
        },
        "daily": {
            "time": ["2026-12-02", "2026-12-03"],
            "weather_code": [3, 61],
            "temperature_2m_max": [9, 8],
            "temperature_2m_min": [2, 1],
            "precipitation_probability_max": [65, 80],
            "precipitation_sum": [0.3, 2.1],
        },
    }


class WeatherToolTests(unittest.TestCase):
    def test_shared_tool_is_in_the_web_index_and_uses_the_safe_fetcher(self):
        registry = ToolRegistry()
        tool = register_weather_tool(registry)

        self.assertEqual(tool.name, "get_weather")
        self.assertIn("get_weather", protocol.build_index(registry.all()))
        self.assertIn(
            "get_weather",
            {schema["name"] for schema in registry.schemas_for_selected_categories({"web"})},
        )
        self.assertNotIn("get_weather", protocol.detect_categories("هوای تهران چطوره؟"))

        registry.user_text = "هوای تهران چطوره؟ امروز بارون میاد؟"
        with mock.patch(
            "kira.tools.weather.netguard.fetch",
            side_effect=[_Fetched(_geo()), _Fetched(_forecast())],
        ) as fetch:
            result = registry.execute("get_weather", {"location": "تهران، ایران", "days": 2})

        self.assertEqual(result.status, OK, result.text)
        self.assertIn("تهران", result.text)
        self.assertIn("بیشترین احتمال بارش 65%", result.text)
        self.assertIn("Open-Meteo", result.text)
        self.assertEqual(fetch.call_count, 2)
        forecast_query = parse_qs(urlsplit(fetch.call_args_list[1].args[0]).query)
        self.assertEqual(forecast_query["forecast_days"], ["2"])
        self.assertEqual(forecast_query["timezone"], ["Asia/Tehran"])

    def test_missing_location_and_unknown_city_fail_honestly(self):
        with self.assertRaises(ToolError):
            get_weather({"location": ""})

        with mock.patch(
            "kira.tools.weather.netguard.fetch",
            return_value=_Fetched({"results": []}),
        ):
            with self.assertRaisesRegex(ToolError, "پیدا نشد"):
                get_weather({"location": "نام‌موجود", "days": 2})

    def test_close_city_names_in_different_countries_require_disambiguation(self):
        ambiguous = {
            "results": [
                {"name": "Springfield", "country": "A", "country_code": "AA",
                 "latitude": 1, "longitude": 1, "population": 100000},
                {"name": "Springfield", "country": "B", "country_code": "BB",
                 "latitude": 2, "longitude": 2, "population": 90000},
            ]
        }
        with mock.patch("kira.tools.weather.netguard.fetch", return_value=_Fetched(ambiguous)):
            with self.assertRaisesRegex(ToolError, "چند شهر"):
                get_weather({"location": "Springfield"})


if __name__ == "__main__":
    unittest.main()
