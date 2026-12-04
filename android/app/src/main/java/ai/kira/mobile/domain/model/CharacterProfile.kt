package ai.kira.mobile.domain.model

data class CharacterProfile(
    val id: CharacterId,
    val displayName: String,
    val shortDescription: String
)

object CharacterCatalog {
    val profiles: List<CharacterProfile> = listOf(
        CharacterProfile(CharacterId.KIRA, "Kira", "دستیار اصلی کیرا"),
        CharacterProfile(CharacterId.REN, "Ren", "شخصیت مستقل رن"),
        CharacterProfile(CharacterId.MIKA, "Mika", "شخصیت مستقل میکا")
    )

    fun get(id: CharacterId): CharacterProfile = profiles.first { it.id == id }
}
