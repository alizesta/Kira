package ai.kira.mobile.data.voice

import android.content.Context
import android.os.StatFs
import ai.kira.mobile.domain.model.ShenavaModelVariant
import ai.kira.mobile.domain.repository.ShenavaOfflineSpeechRepository
import com.k2fsa.sherpa.onnx.FeatureConfig
import com.k2fsa.sherpa.onnx.OfflineModelConfig
import com.k2fsa.sherpa.onnx.OfflineNemoEncDecCtcModelConfig
import com.k2fsa.sherpa.onnx.OfflineRecognizer
import com.k2fsa.sherpa.onnx.OfflineRecognizerConfig
import okhttp3.Call
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.MessageDigest
import java.util.Properties
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.TimeUnit
import kotlin.math.abs

/**
 * Download is the only network operation. Once the bundle is present, transcribe() reads
 * app-private files and executes the sherpa-onnx CPU recognizer without a network dependency.
 */
class SherpaShenavaOfflineSpeechRepository(context: Context) : ShenavaOfflineSpeechRepository {
    private val app = context.applicationContext
    private val modelRoot = File(app.filesDir, "models/shenava")
    private val client = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(120, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .callTimeout(20, TimeUnit.MINUTES)
        .build()
    private val downloadLock = Any()
    private val inferenceLock = Any()
    @Volatile private var verifiedBundleSignature: String? = null
    @Volatile private var invalidBundleSignature: String? = null
    @Volatile private var activeDownloadCall: Call? = null
    private val downloadCancellationRequested = AtomicBoolean(false)

    override fun cancelDownload() {
        downloadCancellationRequested.set(true)
        activeDownloadCall?.cancel()
    }

    override fun isModelDownloaded(variant: ShenavaModelVariant): Boolean {
        val directory = modelDirectory(variant)
        val model = File(directory, variant.modelFileName)
        val tokens = File(directory, variant.tokensFileName)
        val manifest = File(directory, MANIFEST_FILE)
        if (!model.isFile || model.length() !in variant.minimumModelBytes..variant.maximumModelBytes) return false
        if (!tokens.isFile || tokens.length() !in MIN_TOKENS_BYTES..MAX_TOKENS_BYTES) return false
        if (!manifest.isFile) return false
        val properties = runCatching { Properties().apply { manifest.inputStream().use { load(it) } } }.getOrNull()
            ?: return false
        val metadataValid = properties.getProperty("revision") == variant.revision &&
            properties.getProperty("model_length") == model.length().toString() &&
            properties.getProperty("tokens_length") == tokens.length().toString()
        if (!metadataValid) return false
        return invalidBundleSignature != bundleSignature(variant, model, tokens, manifest)
    }

    override fun downloadModel(variant: ShenavaModelVariant, onProgress: (percent: Int) -> Unit) {
        synchronized(downloadLock) {
            downloadCancellationRequested.set(false)
            if (verifyBundle(variant)) {
                onProgress(100)
                return
            }
            if (!modelRoot.exists() && !modelRoot.mkdirs()) {
                throw IOException("Unable to create the private Shenava model directory.")
            }
            val requiredBytes = variant.approximateSizeMb.toLong() * BYTES_PER_MB + DISK_RESERVE_BYTES
            require(StatFs(modelRoot.absolutePath).availableBytes >= requiredBytes) {
                "Insufficient free storage for the selected Shenava model."
            }

            val directory = modelDirectory(variant)
            if (!directory.exists() && !directory.mkdirs()) {
                throw IOException("Unable to create the Shenava model directory.")
            }
            val model = File(directory, variant.modelFileName)
            val tokens = File(directory, variant.tokensFileName)
            val modelPart = File(directory, variant.modelFileName + ".part")
            val tokensPart = File(directory, variant.tokensFileName + ".part")
            modelPart.delete()
            tokensPart.delete()

            try {
                downloadFile(modelUrl(variant, variant.modelFileName), modelPart,
                    variant.minimumModelBytes, variant.maximumModelBytes) { downloaded, total ->
                    onProgress(if (total > 0L) ((downloaded * 94L) / total).toInt().coerceIn(1, 94) else 5)
                }
                onProgress(95)
                downloadFile(modelUrl(variant, variant.tokensFileName), tokensPart,
                    MIN_TOKENS_BYTES, MAX_TOKENS_BYTES) { _, _ -> onProgress(98) }

                val manifestPart = File(directory, MANIFEST_FILE + ".part")
                Properties().apply {
                    setProperty("revision", variant.revision)
                    setProperty("model_sha256", sha256(modelPart))
                    setProperty("tokens_sha256", sha256(tokensPart))
                    setProperty("model_length", modelPart.length().toString())
                    setProperty("tokens_length", tokensPart.length().toString())
                }.let { properties ->
                    FileOutputStream(manifestPart, false).use { output ->
                        properties.store(output, "Verified local Shenava bundle")
                        output.fd.sync()
                    }
                }
                replaceBundle(
                    variant,
                    listOf(modelPart to model, tokensPart to tokens, manifestPart to File(directory, MANIFEST_FILE))
                )
                check(isModelDownloaded(variant) && verifyBundle(variant)) {
                    "Downloaded Shenava bundle failed local integrity checks."
                }
                onProgress(100)
            } catch (error: Exception) {
                modelPart.delete()
                tokensPart.delete()
                File(directory, MANIFEST_FILE + ".part").delete()
                throw error
            }
        }
    }

    override fun transcribe(samples: FloatArray, sampleRate: Int, variant: ShenavaModelVariant): String {
        require(sampleRate == SAMPLE_RATE) { "Shenava requires mono 16 kHz PCM audio." }
        require(samples.isNotEmpty() && samples.size <= MAX_AUDIO_SAMPLES) {
            "Audio duration must be between one sample and two minutes."
        }
        require(samples.all { it.isFinite() && abs(it) <= 1.0f }) {
            "Audio samples must be finite normalized PCM values in [-1, 1]."
        }
        check(isModelDownloaded(variant)) { "Download the selected Shenava model before offline transcription." }

        return synchronized(inferenceLock) {
            check(verifyBundle(variant)) { "The local Shenava model bundle failed its SHA-256 integrity check." }
            val directory = modelDirectory(variant)
            val model = File(directory, variant.modelFileName)
            val tokens = File(directory, variant.tokensFileName)
            // NeMo CTC normalization is read from ONNX metadata. The publisher's
            // normalize_type is empty; do not add per-feature normalization here.
            val config = OfflineRecognizerConfig(
                featConfig = FeatureConfig(sampleRate = SAMPLE_RATE, featureDim = FEATURE_DIM),
                modelConfig = OfflineModelConfig(
                    nemo = OfflineNemoEncDecCtcModelConfig(model = model.absolutePath),
                    tokens = tokens.absolutePath,
                    numThreads = minOf(INFERENCE_THREADS, Runtime.getRuntime().availableProcessors().coerceAtLeast(1)),
                    debug = false,
                    provider = "cpu"
                ),
                decodingMethod = "greedy_search"
            )
            val recognizer = OfflineRecognizer(config = config)
            try {
                val stream = recognizer.createStream()
                try {
                    stream.acceptWaveform(samples, SAMPLE_RATE)
                    recognizer.decode(stream)
                    recognizer.getResult(stream).text.trim()
                } finally {
                    stream.release()
                }
            } finally {
                recognizer.release()
            }
        }
    }

    private fun downloadFile(
        url: String,
        destination: File,
        minimumBytes: Long,
        maximumBytes: Long,
        onProgress: (downloaded: Long, total: Long) -> Unit
    ) {
        if (downloadCancellationRequested.get()) throw IOException("Shenava download was cancelled.")
        val request = Request.Builder().url(url).header("User-Agent", "Kira-Android").get().build()
        val call = client.newCall(request)
        activeDownloadCall = call
        try {
            if (downloadCancellationRequested.get()) {
                call.cancel()
                throw IOException("Shenava download was cancelled.")
            }
            call.execute().use { response ->
                if (!response.isSuccessful) {
                    throw IOException("Shenava download failed (HTTP ${response.code}).")
                }
                val body = response.body ?: throw IOException("Shenava download returned an empty body.")
                val expectedLength = body.contentLength()
                if (expectedLength > maximumBytes) {
                    throw IOException("Shenava artifact exceeds the allowed size.")
                }
                var downloaded = 0L
                body.byteStream().use { input ->
                    FileOutputStream(destination, false).use { output ->
                        val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
                        while (true) {
                            if (downloadCancellationRequested.get()) {
                                throw IOException("Shenava download was cancelled.")
                            }
                            val count = input.read(buffer)
                            if (count < 0) break
                            if (count == 0) continue
                            downloaded += count
                            if (downloaded > maximumBytes) {
                                throw IOException("Shenava artifact exceeds the allowed size.")
                            }
                            output.write(buffer, 0, count)
                            onProgress(downloaded, expectedLength)
                        }
                        output.fd.sync()
                    }
                }
                if (expectedLength > 0L && downloaded != expectedLength) {
                    throw IOException("Shenava download was incomplete.")
                }
                if (downloaded < minimumBytes) {
                    throw IOException("Downloaded Shenava artifact is incomplete.")
                }
            }
        } finally {
            if (activeDownloadCall === call) activeDownloadCall = null
        }
    }

    private fun replaceBundle(variant: ShenavaModelVariant, replacements: List<Pair<File, File>>) {
        val backups = replacements.map { (_, destination) -> File(destination.parentFile, destination.name + ".backup") }
        val installed = BooleanArray(replacements.size)

        // Recover backups left by a process death before starting another replacement.
        if (backups.any(File::exists)) {
            if (verifyBundle(variant)) {
                backups.forEach { backup ->
                    if (backup.exists() && !backup.delete()) {
                        throw IOException("Unable to remove a stale Shenava backup.")
                    }
                }
            } else {
                backups.forEachIndexed { index, backup ->
                    if (backup.exists()) {
                        val destination = replacements[index].second
                        if (destination.exists() && !destination.delete()) {
                            throw IOException("Unable to clear an interrupted Shenava artifact.")
                        }
                        if (!backup.renameTo(destination)) {
                            throw IOException("Unable to restore an interrupted Shenava backup.")
                        }
                    }
                }
                verifiedBundleSignature = null
                invalidBundleSignature = null
            }
        }

        try {
            replacements.forEachIndexed { index, (_, destination) ->
                if (destination.exists() && !destination.renameTo(backups[index])) {
                    throw IOException("Unable to stage the previous Shenava artifact.")
                }
            }
            replacements.forEachIndexed { index, (source, destination) ->
                if (!source.renameTo(destination)) throw IOException("Unable to install a verified Shenava artifact.")
                installed[index] = true
            }
            verifiedBundleSignature = null
            invalidBundleSignature = null
            if (!verifyBundle(variant)) {
                throw IOException("Installed Shenava model bundle failed its SHA-256 integrity check.")
            }
            backups.forEach { backup -> runCatching { backup.delete() } }
        } catch (error: Exception) {
            replacements.forEachIndexed { index, (_, destination) ->
                if (installed[index]) destination.delete()
            }
            backups.forEachIndexed { index, backup ->
                if (backup.exists()) backup.renameTo(replacements[index].second)
            }
            verifiedBundleSignature = null
            invalidBundleSignature = null
            throw error
        }
    }

    private fun verifyBundle(variant: ShenavaModelVariant): Boolean {
        val directory = modelDirectory(variant)
        val model = File(directory, variant.modelFileName)
        val tokens = File(directory, variant.tokensFileName)
        val manifest = File(directory, MANIFEST_FILE)
        if (!model.isFile || model.length() !in variant.minimumModelBytes..variant.maximumModelBytes ||
            !tokens.isFile || tokens.length() !in MIN_TOKENS_BYTES..MAX_TOKENS_BYTES ||
            !manifest.isFile
        ) return false
        val signature = bundleSignature(variant, model, tokens, manifest)
        if (verifiedBundleSignature == signature) return true
        val properties = runCatching { Properties().apply { manifest.inputStream().use { load(it) } } }.getOrNull()
        val valid = runCatching {
            properties != null &&
                properties.getProperty("revision") == variant.revision &&
                properties.getProperty("model_length") == model.length().toString() &&
                properties.getProperty("tokens_length") == tokens.length().toString() &&
                properties.getProperty("model_sha256") == sha256(model) &&
                properties.getProperty("tokens_sha256") == sha256(tokens)
        }.getOrDefault(false)
        if (valid) {
            verifiedBundleSignature = signature
            invalidBundleSignature = null
        } else {
            verifiedBundleSignature = null
            invalidBundleSignature = signature
        }
        return valid
    }

    private fun bundleSignature(
        variant: ShenavaModelVariant,
        model: File,
        tokens: File,
        manifest: File
    ) = "${variant.storageKey}:${variant.revision}:${model.length()}:${model.lastModified()}:${tokens.length()}:${tokens.lastModified()}:${manifest.length()}:${manifest.lastModified()}"
    }

    private fun modelDirectory(variant: ShenavaModelVariant) = File(modelRoot, variant.storageKey)

    private fun modelUrl(variant: ShenavaModelVariant, filename: String) =
        "https://huggingface.co/${variant.repositoryId}/resolve/${variant.revision}/${filename}?download=true"

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().buffered().use { input ->
            val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                if (count > 0) digest.update(buffer, 0, count)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
    }

    private companion object {
        const val SAMPLE_RATE = 16_000
        const val FEATURE_DIM = 80
        const val MIN_TOKENS_BYTES = 1_000L
        const val MAX_TOKENS_BYTES = 2L * 1024L * 1024L
        const val BYTES_PER_MB = 1024L * 1024L
        const val DISK_RESERVE_BYTES = 32L * BYTES_PER_MB
        const val DOWNLOAD_BUFFER_BYTES = 64 * 1024
        const val INFERENCE_THREADS = 2
        const val MAX_AUDIO_SAMPLES = SAMPLE_RATE * 120
        const val MANIFEST_FILE = "bundle.properties"
    }
}
