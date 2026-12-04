package ai.kira.mobile.domain.model

/** Audited Persian Koochik CTC model bundle for the sherpa-onnx offline runtime. */
enum class ShenavaModelVariant(
    val storageKey: String,
    val repositoryId: String,
    val revision: String,
    val modelFileName: String,
    val approximateSizeMb: Int,
    val minimumModelBytes: Long,
    val maximumModelBytes: Long,
    val license: String
) {
    KOOCHIK_INT8(
        storageKey = "koochik-int8",
        repositoryId = "SajjadMajdi/shenava-koochik-fa-int8",
        // Immutable Hugging Face commit; never resolve model artifacts from a mutable branch.
        revision = "82f4f9f4035f0812a8e7818c71e65d63dcb96347",
        modelFileName = "model.int8.onnx",
        approximateSizeMb = 126,
        minimumModelBytes = 100L * 1024L * 1024L,
        maximumModelBytes = 160L * 1024L * 1024L,
        license = "Apache-2.0"
    );

    val displayName: String get() = "Shenava Koochik · INT8"
    val tokensFileName: String get() = "tokens.txt"
}
