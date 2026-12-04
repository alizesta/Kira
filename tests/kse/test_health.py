"""Security, failure-isolation and bounded-history tests for KSE-03."""
from __future__ import annotations

import threading
import time
import unittest
from tempfile import TemporaryDirectory
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from kira.kse.health import (
    build_kira_health_probes,
    HealthProbe,
    HealthProbeRegistry,
    ProbeResult,
    SelfHealthService,
    module_manager_probe,
    python_runtime_probe,
    register_standard_probe_suite,
    storage_directory_probe,
)


class SelfHealthServiceTests(unittest.TestCase):
    def setUp(self) -> None:
        self.writer_patch = patch("kira.runtime_logging.peek_runtime_log_writer", return_value=None)
        self.writer_patch.start()
        self.addCleanup(self.writer_patch.stop)

    def test_healthy_probe_produces_versioned_snapshot(self) -> None:
        service = SelfHealthService(source_revision="a" * 40)
        self.addCleanup(service.close)
        service.register_probe(
            "core.chat",
            lambda: ProbeResult("HEALTHY", "CHAT_READY"),
            critical=True,
        )

        run = service.check_health(correlation_id="request-123")

        self.assertEqual(run.snapshot["schema_version"], "1.0")
        self.assertEqual(run.snapshot["overall"], "HEALTHY")
        self.assertEqual(run.snapshot["source_revision"], "a" * 40)
        self.assertEqual(run.snapshot["correlation_id"], "request-123")
        self.assertEqual(run.snapshot["components"][0]["status"], "HEALTHY")
        self.assertTrue(run.complete)

    def test_exception_isolated_and_exception_message_is_never_exported(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        service.register_probe(
            "provider.route",
            lambda: self._raise_secret(),
            critical=False,
        )
        service.register_probe(
            "core.chat",
            lambda: ProbeResult("HEALTHY", "CHAT_READY"),
            critical=True,
        )

        run = service.check_health()

        statuses = {item.component_id: item.status for item in run.observations}
        self.assertEqual(statuses["provider.route"], "UNKNOWN")
        self.assertEqual(statuses["core.chat"], "HEALTHY")
        self.assertEqual(run.snapshot["overall"], "UNKNOWN")
        exported = repr(service.export_diagnostics())
        self.assertNotIn("sk-test-secret-value", exported)
        self.assertIn("PROBE_EXCEPTION_RUNTIMEERROR", exported)

    @staticmethod
    def _raise_secret() -> None:
        raise RuntimeError("sk-test-secret-value must never escape")

    def test_timeout_does_not_block_other_probes_or_accumulate_workers(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        release = threading.Event()
        service.register_probe(
            "worker.stuck",
            lambda: (release.wait(0.25), ProbeResult("HEALTHY", "LATE_RESULT"))[1],
            timeout_seconds=0.05,
        )
        service.register_probe(
            "core.chat",
            lambda: ProbeResult("HEALTHY", "CHAT_READY"),
            timeout_seconds=0.5,
            critical=True,
        )

        started = time.monotonic()
        first = service.check_health()
        elapsed = time.monotonic() - started
        self.assertLess(elapsed, 0.18)
        statuses = {item.component_id: item.status for item in first.observations}
        reasons = {item.component_id: item.reason_code for item in first.observations}
        self.assertEqual(statuses["worker.stuck"], "UNKNOWN")
        self.assertEqual(reasons["worker.stuck"], "PROBE_TIMEOUT")
        self.assertEqual(statuses["core.chat"], "HEALTHY")

        second = service.check_health()
        stuck = next(item for item in second.observations if item.component_id == "worker.stuck")
        self.assertEqual(stuck.reason_code, "PROBE_STILL_RUNNING")
        self.assertEqual(service.collect_metrics()[0].name, "process_uptime_seconds")
        release.set()

    def test_exact_probe_recheck_uses_the_same_registered_component(self) -> None:
        service = SelfHealthService(rate_limit_seconds=0)
        self.addCleanup(service.close)
        outcomes = iter((
            ProbeResult("UNHEALTHY", "CACHE_CORRUPT"),
            ProbeResult("HEALTHY", "CACHE_REBUILT"),
        ))
        service.register_probe("storage.cache", lambda: next(outcomes), timeout_seconds=0.5)

        before = service.check_probe("storage.cache", correlation_id="repair-before")
        after = service.check_probe("storage.cache", correlation_id="repair-after")

        self.assertEqual((before.component_id, before.status, before.reason_code),
                         ("storage.cache", "UNHEALTHY", "CACHE_CORRUPT"))
        self.assertEqual((after.component_id, after.status, after.reason_code),
                         ("storage.cache", "HEALTHY", "CACHE_REBUILT"))
        self.assertFalse(any(item.active for item in service.diagnostic_history()))
        self.assertTrue(all(event.correlation_id in {"repair-before", "repair-after"}
                            for event in service.event_history()))

    def test_exact_probe_recheck_rejects_unregistered_components(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        with self.assertRaisesRegex(KeyError, "not registered"):
            service.check_probe("missing.probe")

    def test_exact_probe_recheck_respects_existing_busy_worker_and_timeout(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        release = threading.Event()
        service.register_probe(
            "worker.stuck",
            lambda: (release.wait(0.2), ProbeResult("HEALTHY", "LATE_RESULT"))[1],
            timeout_seconds=0.05,
        )
        first = service.check_probe("worker.stuck")
        second = service.check_probe("worker.stuck")
        self.assertEqual(first.reason_code, "PROBE_TIMEOUT")
        self.assertEqual(second.reason_code, "PROBE_STILL_RUNNING")
        release.set()

    def test_repeated_faults_are_deduplicated_but_first_last_and_count_are_kept(self) -> None:
        service = SelfHealthService(rate_limit_seconds=60)
        self.addCleanup(service.close)
        service.register_probe(
            "provider.route",
            lambda: ProbeResult("DEGRADED", "PROVIDER_COOLDOWN", confidence=0.9),
        )

        first = service.check_health()
        second = service.check_health()
        records = service.diagnostic_history()

        self.assertEqual(len(first.events), 1)
        self.assertEqual(len(second.events), 0)
        self.assertEqual(len(records), 1)
        self.assertEqual(records[0].occurrence_count, 2)
        self.assertEqual(records[0].suppressed_count, 1)
        self.assertTrue(records[0].active)
        self.assertLessEqual(records[0].first_seen, records[0].last_seen)

    def test_recovery_is_a_separate_event_and_closes_active_fault(self) -> None:
        service = SelfHealthService(rate_limit_seconds=60)
        self.addCleanup(service.close)
        outcomes = iter((
            ProbeResult("UNHEALTHY", "STORAGE_UNAVAILABLE"),
            ProbeResult("HEALTHY", "STORAGE_READY"),
        ))
        service.register_probe("storage", lambda: next(outcomes), critical=True)

        failed = service.check_health()
        recovered = service.check_health()
        record = service.diagnostic_history()[0]

        self.assertEqual(failed.snapshot["overall"], "UNHEALTHY")
        self.assertEqual(recovered.snapshot["overall"], "HEALTHY")
        self.assertEqual(recovered.events[0].event_type, "FAULT_RECOVERED")
        self.assertFalse(record.active)
        self.assertIsNotNone(record.recovered_at)

    def test_diagnostic_history_is_bounded(self) -> None:
        service = SelfHealthService(max_history=2)
        self.addCleanup(service.close)
        for component in ("fault.one", "fault.two", "fault.three"):
            service.register_probe(
                component,
                lambda: ProbeResult("UNHEALTHY", "SYNTHETIC_FAILURE"),
            )

        service.check_health()

        history = service.diagnostic_history()
        self.assertEqual(len(history), 2)
        self.assertEqual({item.component_id for item in history}, {"fault.two", "fault.three"})

    def test_metrics_distinguish_unavailable_from_zero_and_accept_external_gpu_data(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)

        before = {item.name: item for item in service.collect_metrics()}
        self.assertEqual(before["gpu_utilization_percent"].status, "UNAVAILABLE")
        self.assertIsNone(before["gpu_utilization_percent"].value)

        service.set_external_metric("gpu_utilization_percent", 0.0, unit="%")
        service.set_queue_depth("voice_queue", 3)
        service.observe_operation("provider", 100.0, status="success")
        service.observe_operation("provider", 200.0, status="error")
        service.record_restart("voice_worker")
        after = {item.name: item for item in service.collect_metrics()}

        self.assertEqual(after["gpu_utilization_percent"].status, "AVAILABLE")
        self.assertEqual(after["gpu_utilization_percent"].value, 0.0)
        self.assertEqual(after["queue_depth.voice_queue"].value, 3)
        self.assertEqual(after["operation_error_rate_percent.provider"].value, 50.0)
        self.assertEqual(after["operation_latency_p95_ms.provider"].value, 200.0)
        self.assertEqual(after["restart_count.voice_worker"].value, 1)

    def test_standard_suite_marks_missing_adapters_unknown(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        register_standard_probe_suite(service, {"python_runtime": python_runtime_probe})

        run = service.check_health()
        by_name = {item.component_id: item for item in run.observations}

        self.assertEqual(by_name["python_runtime"].status, "HEALTHY" if __import__("sys").version_info >= (3, 11) else "UNHEALTHY")
        self.assertEqual(by_name["rust_extensions"].status, "UNKNOWN")
        self.assertEqual(by_name["rust_extensions"].reason_code, "PROBE_NOT_CONFIGURED")
        self.assertEqual(run.snapshot["overall"], "UNKNOWN")

    def test_module_manager_and_storage_adapters_are_read_only(self) -> None:
        class Manager:
            def snapshot(self):
                return {"chat": "started", "voice": "started"}

        self.assertEqual(module_manager_probe(Manager(), ("chat", "voice")).status, "HEALTHY")
        self.assertEqual(module_manager_probe(Manager(), ("missing",)).status, "UNKNOWN")
        with TemporaryDirectory() as directory:
            self.assertEqual(storage_directory_probe(Path(directory)).status, "HEALTHY")
            self.assertEqual(storage_directory_probe(Path(directory) / "missing").status, "UNHEALTHY")

    def test_registry_rejects_duplicate_and_unbounded_probe_registration(self) -> None:
        registry = HealthProbeRegistry(max_probes=1)
        probe = HealthProbe("core.chat", lambda: ProbeResult("HEALTHY"))
        registry.register(probe)
        with self.assertRaises(ValueError):
            registry.register(probe)
        with self.assertRaises(ValueError):
            registry.register(HealthProbe("voice", lambda: ProbeResult("HEALTHY")))
        self.assertTrue(registry.unregister("core.chat"))
        self.assertFalse(registry.unregister("core.chat"))

    def test_unknown_probe_result_is_not_coerced_to_healthy(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        service.register_probe("extension.rust", lambda: "loaded")  # type: ignore[arg-type]

        run = service.check_health()

        observation = run.observations[0]
        self.assertEqual(observation.status, "UNKNOWN")
        self.assertEqual(observation.reason_code, "INVALID_PROBE_RESULT")


    def test_application_probe_suite_uses_existing_read_only_owners(self) -> None:
        class ModuleManager:
            def snapshot(self):
                modules = (
                    "memory", "mood", "characters", "chat_history", "provider",
                    "chat_application", "session_application", "initiative_application",
                    "voice_application",
                )
                return {name: "started" for name in modules}

        class ProviderState:
            def health_snapshot(self):
                return ({"health": "healthy", "failures": 0, "latency_ms": 42.0},)

        session = SimpleNamespace(client=SimpleNamespace(runtime_state=ProviderState()))
        ui_bridge = SimpleNamespace(_closed=False, dispatcher=object(), events=object())
        voice_service = SimpleNamespace(
            _disposed=False, speaker=object(), listener_factory=lambda: None
        )

        with TemporaryDirectory() as directory:
            callbacks = build_kira_health_probes(
                module_manager=ModuleManager(),
                data_directory=Path(directory),
                ui_bridge_runtime=ui_bridge,
                voice_service=voice_service,
                sessions_provider=lambda: (session,),
            )
            with patch("kira.kse.health.importlib.util.find_spec", return_value=object()), patch(
                "kira.kse.health.threading.enumerate",
                return_value=[SimpleNamespace(name="KiraRuntimeLogWriter", is_alive=lambda: True)],
            ):
                results = {name: callback() for name, callback in callbacks.items()}

        self.assertEqual(len(results), 10)
        self.assertEqual(results["startup"].status, "HEALTHY")
        self.assertEqual(results["core_services"].status, "HEALTHY")
        self.assertEqual(results["python_extensions"].status, "HEALTHY")
        self.assertEqual(results["rust_extensions"].status, "HEALTHY")
        self.assertEqual(results["model_providers"].status, "HEALTHY")
        self.assertEqual(results["storage"].status, "HEALTHY")
        self.assertEqual(results["voice_bridge"].status, "HEALTHY")
        self.assertEqual(results["ui_bridge"].status, "HEALTHY")
        self.assertEqual(results["background_workers"].status, "HEALTHY")

    def test_provider_probe_does_not_infer_health_without_route_evidence(self) -> None:
        class ModuleManager:
            def snapshot(self):
                return {}

        class ProviderState:
            def health_snapshot(self):
                return ({"health": "unknown"},)

        callbacks = build_kira_health_probes(
            module_manager=ModuleManager(),
            data_directory=".",
            ui_bridge_runtime=None,
            voice_service=None,
            sessions_provider=lambda: (
                SimpleNamespace(client=SimpleNamespace(runtime_state=ProviderState())),
            ),
        )

        result = callbacks["model_providers"]()

        self.assertEqual(result.status, "UNKNOWN")
        self.assertEqual(result.reason_code, "PROVIDER_RUNTIME_NOT_OBSERVED")

    def test_metric_component_cardinality_is_bounded_and_gpu_absence_stays_visible(self) -> None:
        service = SelfHealthService()
        self.addCleanup(service.close)
        for index in range(100):
            component = f"component-{index}"
            service.observe_operation(component, float(index), status="error")
            service.record_restart(component)

        self.assertLessEqual(len(service._operations), 24)
        self.assertLessEqual(len(service._restarts), 24)
        metrics = {item.name: item for item in service.collect_metrics()}
        self.assertLessEqual(len(metrics), 64)
        self.assertEqual(metrics["gpu_utilization_percent"].status, "UNAVAILABLE")
        self.assertIsNone(metrics["gpu_utilization_percent"].value)
        self.assertEqual(metrics["gpu_memory_bytes"].status, "UNAVAILABLE")

    def test_one_probe_recovers_all_distinct_active_faults(self) -> None:
        service = SelfHealthService(rate_limit_seconds=60)
        self.addCleanup(service.close)
        outcomes = iter((
            ProbeResult("UNHEALTHY", "ROUTE_AUTH_FAILED"),
            ProbeResult("DEGRADED", "ROUTE_COOLDOWN"),
            ProbeResult("HEALTHY", "ROUTE_RECOVERED"),
        ))
        service.register_probe("provider.route", lambda: next(outcomes))

        service.check_health()
        service.check_health()
        recovered = service.check_health()

        self.assertEqual(len(recovered.events), 2)
        self.assertTrue(all(event.event_type == "FAULT_RECOVERED" for event in recovered.events))
        self.assertFalse(any(item.active for item in service.diagnostic_history()))


if __name__ == "__main__":
    unittest.main()
