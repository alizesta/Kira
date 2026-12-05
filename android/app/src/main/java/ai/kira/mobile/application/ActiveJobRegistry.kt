package ai.kira.mobile.application

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.joinAll

/** Tracks user-visible chat work so local erasure can cancel and join it before deleting storage. */
internal class ActiveJobRegistry {
    private val lock = Any()
    private val jobs = linkedSetOf<Job>()
    private var closing = false

    fun track(job: Job): Boolean = synchronized(lock) {
        if (closing || job.isCancelled) {
            job.cancel(CancellationException("Local data erasure is in progress."))
            return@synchronized false
        }
        jobs += job
        job.invokeOnCompletion {
            synchronized(lock) { jobs.remove(job) }
        }
        true
    }

    suspend fun cancelAndJoinAll() {
        val active = synchronized(lock) {
            closing = true
            jobs.toList()
        }
        active.forEach { it.cancel(CancellationException("Local data erasure is in progress.")) }
        active.joinAll()
    }
}
