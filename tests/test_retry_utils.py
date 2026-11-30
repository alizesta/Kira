"""Tests for bounded retry behavior."""
import unittest
from unittest import mock
from kira.retry_utils import run_with_retry, is_transient

class RetryUtilsTests(unittest.TestCase):
    def test_retries_transient_failure_twice_then_succeeds(self):
        attempts=[]; sleeps=[]
        def op():
            attempts.append(1)
            if len(attempts)<3: raise TimeoutError("temporary")
            return "ok"
        self.assertEqual(run_with_retry(op,sleep=sleeps.append),"ok")
        self.assertEqual(len(attempts),3); self.assertEqual(sleeps,[0.25,0.5])
    def test_retry_observer_runs_once_per_retry_with_error_and_delay(self):
        attempts = []
        observed = []

        def operation():
            attempts.append(1)
            if len(attempts) == 1:
                raise TimeoutError("temporary")
            return "ok"

        result = run_with_retry(
            operation,
            sleep=lambda _delay: None,
            on_retry=lambda number, error, delay: observed.append(
                (number, type(error), delay)
            ),
        )
        self.assertEqual(result, "ok")
        self.assertEqual(observed, [(1, TimeoutError, 0.25)])

    def test_nontransient_failure_not_retried(self):
        class AuthError(Exception): kind="auth"; retryable=False
        attempts=[]
        def op(): attempts.append(1); raise AuthError("no")
        with mock.patch("kira.retry_utils.time.sleep") as sleeper:
            with self.assertRaises(AuthError): run_with_retry(op)
        self.assertEqual(len(attempts),1); sleeper.assert_not_called()
    def test_status_classification(self):
        class ServerError(Exception): status_code=503; retryable=True
        class BadRequest(Exception): status_code=400; retryable=False
        self.assertTrue(is_transient(ServerError())); self.assertFalse(is_transient(BadRequest()))
    def test_retry_cap_is_two(self):
        attempts=[]
        def op(): attempts.append(1); raise TimeoutError()
        with mock.patch("kira.retry_utils.time.sleep"):
            with self.assertRaises(TimeoutError): run_with_retry(op,retries=10)
        self.assertEqual(len(attempts),3)

    def test_cancel_predicate_interrupts_retry_wait(self):
        cancelled = [False]
        sleeps = []
        def sleep(delay):
            sleeps.append(delay)
            cancelled[0] = True
        def operation():
            raise TimeoutError("transient")
        with self.assertRaisesRegex(RuntimeError, "cancelled"):
            run_with_retry(operation, cancel_event=lambda: cancelled[0], sleep=sleep)
        self.assertEqual(sleeps, [0.05])

    def test_rate_limit_429_is_left_to_provider_cooldown(self):
        class RateLimitError(Exception):
            status_code = 429
            retryable = True
        attempts = []
        def operation():
            attempts.append(1)
            raise RateLimitError("rate limited")
        with mock.patch("kira.retry_utils.time.sleep") as sleeper:
            with self.assertRaises(RateLimitError):
                run_with_retry(operation)
        self.assertEqual(len(attempts), 1)
        sleeper.assert_not_called()

    def test_google_quota_sensitive_failure_can_failover_but_not_retry_same_target(self):
        class GoogleTransientError(Exception):
            retryable = True
            same_target_retryable = False
        attempts = []
        def operation():
            attempts.append(1)
            raise GoogleTransientError("possibly billed")
        with mock.patch("kira.retry_utils.time.sleep") as sleeper:
            with self.assertRaises(GoogleTransientError):
                run_with_retry(operation)
        self.assertEqual(len(attempts), 1)
        sleeper.assert_not_called()

    def test_subprocess_timeout_is_transient_for_local_tts(self):
        import subprocess
        attempts = []
        def operation():
            attempts.append(1)
            if len(attempts) == 1:
                raise subprocess.TimeoutExpired("piper", 2)
            return "audio"
        sleeps = []
        self.assertEqual(run_with_retry(operation, sleep=sleeps.append), "audio")
        self.assertEqual(len(attempts), 2)
        self.assertEqual(sleeps, [0.25])

    def test_boolean_cancellation_flag_is_supported(self):
        attempts = []
        with self.assertRaisesRegex(RuntimeError, "cancelled"):
            run_with_retry(lambda: attempts.append(1), cancel_event=True)
        self.assertEqual(attempts, [])

    def test_false_boolean_cancellation_flag_allows_operation(self):
        self.assertEqual(run_with_retry(lambda: "ok", cancel_event=False), "ok")
