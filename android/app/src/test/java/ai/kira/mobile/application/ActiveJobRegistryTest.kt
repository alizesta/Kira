package ai.kira.mobile.application

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ActiveJobRegistryTest {
    @Test
    fun erasureCancelsAndJoinsEveryTrackedChatJob() = runBlocking {
        val registry = ActiveJobRegistry()
        val started = CompletableDeferred<Unit>()
        val finished = CompletableDeferred<Unit>()
        val job = launch {
            try {
                started.complete(Unit)
                awaitCancellation()
            } finally {
                finished.complete(Unit)
            }
        }

        assertTrue(registry.track(job))
        started.await()
        registry.cancelAndJoinAll()

        assertTrue(job.isCancelled)
        assertTrue(finished.isCompleted)
    }

    @Test
    fun registryRejectsNewWorkAfterErasureBegins() = runBlocking {
        val registry = ActiveJobRegistry()
        registry.cancelAndJoinAll()
        val job = Job()

        assertFalse(registry.track(job))
        assertTrue(job.isCancelled)
    }
}
