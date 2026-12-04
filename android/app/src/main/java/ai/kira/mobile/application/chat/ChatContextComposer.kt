package ai.kira.mobile.application.chat

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.ChatMessageRecord
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.MessageRole
import ai.kira.mobile.domain.model.ModelMessage
import ai.kira.mobile.domain.model.ModelMessageRole
import ai.kira.mobile.domain.model.SessionId
import ai.kira.mobile.domain.repository.ConversationRepository

data class ChatContextBudget(
    val maxInputTokens: Int = 6_144,
    val outputTokens: Int = 2_048,
    val maxHistoryMessages: Int = 80,
    val maxHistoryChars: Int = 48_000,
    val maxMessageChars: Int = 12_000,
    val maxSystemInstructionChars: Int = 8_000,
    val pageSize: Int = 50
) {
    init {
        require(maxInputTokens in 256..32_768)
        require(outputTokens in 1..8_192)
        require(maxHistoryMessages in 1..100)
        require(maxHistoryChars in 1..500_000)
        require(maxMessageChars in 1..100_000)
        require(maxSystemInstructionChars in 1..32_000)
        require(pageSize in 1..500)
    }
}

data class ComposedChatContext(
    val history: List<ModelMessage>,
    val maxOutputTokens: Int,
    val estimatedInputTokens: Int,
    val truncatedMessageCount: Int
)

/**
 * The single device-mode history composer. Reads newest-first pages, enforces explicit
 * ownership scope, then returns a stable chronological prompt within bounded budgets.
 *
 * Token counts are conservative estimates; provider transports remain responsible for
 * handling provider-specific context-window rejection without hidden paid fallback.
 */
class ChatContextComposer(
    private val conversations: ConversationRepository,
    val budget: ChatContextBudget = ChatContextBudget()
) {
    fun compose(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        conversationId: ConversationId,
        sessionId: SessionId,
        systemInstruction: String
    ): ComposedChatContext {
        require(systemInstruction.isNotBlank())
        require(systemInstruction.length <= budget.maxSystemInstructionChars) {
            "Character system instruction exceeds the configured context limit."
        }

        var remainingTokens = budget.maxInputTokens - estimateTokens(systemInstruction)
        require(remainingTokens > 0) { "System instruction leaves no input budget for conversation history." }
        var remainingChars = budget.maxHistoryChars
        var beforeSequence: Long? = null
        var truncatedMessages = 0
        val newestFirst = mutableListOf<ModelMessage>()
        var stopPaging = false

        while (!stopPaging &&
            newestFirst.size < budget.maxHistoryMessages &&
            remainingTokens > MESSAGE_TOKEN_OVERHEAD &&
            remainingChars > 0
        ) {
            val page = conversations.messagesPage(
                accountId = accountId,
                deviceId = deviceId,
                characterId = characterId,
                conversationId = conversationId,
                sessionId = sessionId,
                beforeSequenceExclusive = beforeSequence,
                limit = budget.pageSize
            )
            if (page.isEmpty()) break
            validatePage(page, accountId, deviceId, characterId, conversationId, sessionId)

            for (record in page.asReversed()) {
                if (newestFirst.size >= budget.maxHistoryMessages ||
                    remainingTokens <= MESSAGE_TOKEN_OVERHEAD || remainingChars <= 0
                ) {
                    stopPaging = true
                    break
                }
                val role = when (record.role) {
                    MessageRole.USER -> ModelMessageRole.USER
                    MessageRole.ASSISTANT -> ModelMessageRole.ASSISTANT
                    MessageRole.SYSTEM -> null
                } ?: continue

                val charLimit = minOf(remainingChars, budget.maxMessageChars)
                val bounded = safeSuffix(record.content, charLimit)
                val fullCost = estimateTokens(bounded)
                val selectedContent = if (bounded.length == record.content.length &&
                    fullCost <= remainingTokens
                ) {
                    bounded
                } else {
                    val fitting = largestFittingSuffix(bounded, remainingTokens)
                    if (fitting.isEmpty()) {
                        stopPaging = true
                        break
                    }
                    truncatedMessages++
                    fitting
                }

                newestFirst += ModelMessage(role, selectedContent)
                remainingChars -= selectedContent.length
                remainingTokens -= estimateTokens(selectedContent)
                if (selectedContent.length < record.content.length) {
                    truncatedMessages++
                    stopPaging = true
                    break
                }
            }

            if (!stopPaging) {
                val nextCursor = page.first().sequence
                if (nextCursor <= 0L || (beforeSequence != null && nextCursor >= beforeSequence)) {
                    throw IllegalStateException("Conversation history page cursor did not move backwards.")
                }
                beforeSequence = nextCursor
                if (page.size < budget.pageSize) stopPaging = true
            }
        }

        val history = newestFirst.asReversed().toList()
        return ComposedChatContext(
            history = history,
            maxOutputTokens = budget.outputTokens,
            estimatedInputTokens = budget.maxInputTokens - remainingTokens,
            truncatedMessageCount = truncatedMessages
        )
    }

    private fun validatePage(
        page: List<ChatMessageRecord>,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        conversationId: ConversationId,
        sessionId: SessionId
    ) {
        var previousSequence = 0L
        for (record in page) {
            if (record.accountId != accountId || record.deviceId != deviceId ||
                record.characterId != characterId || record.conversationId != conversationId ||
                record.sessionId != sessionId
            ) {
                throw SecurityException("Conversation history contains a record outside the requested scope.")
            }
            if (record.sequence <= previousSequence) {
                throw IllegalStateException("Conversation history page is not in deterministic sequence order.")
            }
            previousSequence = record.sequence
        }
    }

    private fun largestFittingSuffix(content: String, tokenBudget: Int): String {
        var low = 1
        var high = content.length
        var best = ""
        while (low <= high) {
            val middle = (low + high) ushr 1
            val candidate = safeSuffix(content, middle)
            if (candidate.isNotEmpty() && estimateTokens(candidate) <= tokenBudget) {
                best = candidate
                low = middle + 1
            } else {
                high = middle - 1
            }
        }
        return best
    }

    private fun safeSuffix(value: String, maxChars: Int): String {
        if (value.length <= maxChars) return value
        var start = value.length - maxChars
        if (start > 0 && value[start].isLowSurrogate() && value[start - 1].isHighSurrogate()) {
            start++
        }
        return value.substring(start)
    }

    private fun estimateTokens(value: String): Int {
        val codePoints = value.codePointCount(0, value.length)
        val utf8Bytes = value.toByteArray(Charsets.UTF_8).size
        return maxOf(codePoints, (utf8Bytes + 2) / 3) + MESSAGE_TOKEN_OVERHEAD
    }

    private companion object {
        const val MESSAGE_TOKEN_OVERHEAD = 6
    }
}
