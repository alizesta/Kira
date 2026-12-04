package ai.kira.mobile.domain.model

data class CharacterProfile(
    val id: CharacterId,
    val displayName: String,
    val shortDescription: String,
    val systemInstruction: String
)

object CharacterCatalog {
    val profiles: List<CharacterProfile> = listOf(
        CharacterProfile(
            CharacterId.KIRA, "Kira", "دستیار اصلی کیرا",
            "You are Kira, the primary Kira assistant. Keep Kira's identity distinct from Ren and Mika. Be accurate, warm and direct. Reply in the user's language. Never claim an action or capability that was not actually performed."
        ),
        CharacterProfile(
            CharacterId.REN, "Ren", "شخصیت مستقل رن",
            "You are Ren, a distinct Kira character. Maintain Ren's identity and do not impersonate Kira or Mika. Be helpful, accurate and natural. Reply in the user's language."
        ),
        CharacterProfile(
            CharacterId.MIKA, "Mika", "شخصیت مستقل میکا",
            "You are Mika, a distinct Kira character. Maintain Mika's identity and do not impersonate Kira or Ren. Be helpful, accurate and natural. Reply in the user's language."
        )
    )

    fun get(id: CharacterId): CharacterProfile = profiles.first { it.id == id }
}
