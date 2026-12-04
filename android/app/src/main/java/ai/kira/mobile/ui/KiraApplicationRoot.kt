package ai.kira.mobile.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.domain.model.CharacterCatalog
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.ui.components.KiraCard
import ai.kira.mobile.ui.theme.KiraPalette
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private enum class AppDestination(val label: String, val symbol: String) {
    CHAT("گفت‌وگو", "◉"), CHARACTERS("شخصیت‌ها", "✦"), SETTINGS("تنظیمات", "⚙")
}

@Composable
fun KiraApplicationRoot(container: KiraContainer) {
    var destination by rememberSaveable { mutableStateOf(AppDestination.CHAT) }
    var selectedCharacter by rememberSaveable { mutableStateOf(CharacterId.KIRA.value) }
    var localIdentity by remember { mutableStateOf<LocalIdentity?>(null) }
    var identityLoaded by remember { mutableStateOf(false) }
    var storageError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(container) {
        try {
            val loaded = withContext(Dispatchers.IO) {
                val identity = container.localIdentityRepository.getOrCreate()
                val selected = container.localPreferencesRepository.get(
                    identity.accountId, identity.deviceId, SELECTED_CHARACTER_KEY
                )
                identity to selected
            }
            localIdentity = loaded.first
            CharacterId.fromValue(loaded.second.orEmpty())?.let { selectedCharacter = it.value }
            storageError = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            storageError = "ذخیره‌سازی محلی در دسترس نیست."
        } finally {
            identityLoaded = true
        }
    }

    LaunchedEffect(localIdentity, selectedCharacter, identityLoaded) {
        val identity = localIdentity ?: return@LaunchedEffect
        if (!identityLoaded) return@LaunchedEffect
        val character = CharacterId.fromValue(selectedCharacter) ?: CharacterId.KIRA
        try {
            withContext(Dispatchers.IO) {
                container.localPreferencesRepository.put(
                    identity.accountId, identity.deviceId, SELECTED_CHARACTER_KEY, character.value
                )
            }
            storageError = null
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            storageError = "ذخیرهٔ انتخاب شخصیت انجام نشد."
        }
    }

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        bottomBar = {
            NavigationBar(containerColor = KiraPalette.surface) {
                AppDestination.entries.forEach { item ->
                    NavigationBarItem(
                        selected = destination == item,
                        onClick = { destination = item },
                        icon = { Text(item.symbol) },
                        label = { Text(item.label) }
                    )
                }
            }
        }
    ) { contentPadding ->
        Surface(Modifier.fillMaxSize().padding(contentPadding), color = MaterialTheme.colorScheme.background) {
            when (destination) {
                AppDestination.CHAT -> ChatLanding(selectedCharacter)
                AppDestination.CHARACTERS -> CharacterPicker(
                    selectedCharacter,
                    canChange = localIdentity != null,
                    onSelect = { selectedCharacter = it.value }
                )
                AppDestination.SETTINGS -> SettingsLanding(
                    container.appContext.packageName,
                    identityLoaded,
                    storageError
                )
            }
        }
    }
}

@Composable
private fun ChatLanding(characterId: String) {
    val profile = CharacterCatalog.get(CharacterId.fromValue(characterId) ?: CharacterId.KIRA)
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)
    ) {
        Text("Kira", style = MaterialTheme.typography.headlineLarge, color = MaterialTheme.colorScheme.onBackground)
        Text("همراه هوشمندت", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        KiraCard {
            Text("شخصیت فعال", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(6.dp))
            Text(profile.displayName, style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(8.dp))
            Text(
                "پوستهٔ بومی آماده است. گفت‌وگوی واقعی پس از اتصال درگاه مدل و چرخهٔ چت فعال می‌شود.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

@Composable
private fun CharacterPicker(selected: String, canChange: Boolean, onSelect: (CharacterId) -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("شخصیت‌ها", style = MaterialTheme.typography.headlineMedium)
        CharacterCatalog.profiles.forEach { profile ->
            KiraCard {
                Row(
                    Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(profile.displayName, style = MaterialTheme.typography.titleMedium)
                        Text(
                            if (profile.id.value == selected) "انتخاب‌شده" else profile.shortDescription,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    TextButton(onClick = { onSelect(profile.id) }, enabled = canChange && profile.id.value != selected) {
                        Text(if (profile.id.value == selected) "فعال" else "انتخاب")
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsLanding(packageName: String, identityLoaded: Boolean, storageError: String?) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("تنظیمات", style = MaterialTheme.typography.headlineMedium)
        KiraCard {
            Text("هستهٔ اندروید", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(6.dp))
            Text("پوسته و Composition Root راه‌اندازی شده‌اند؛ اتصال Core و Provider هنوز پیکربندی نشده است.")
            Spacer(Modifier.height(8.dp))
            Text(
                storageError ?: if (identityLoaded) "ذخیره‌سازی محلی آماده است." else "در حال آماده‌سازی ذخیره‌سازی محلی…",
                style = MaterialTheme.typography.bodySmall,
                color = if (storageError == null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error
            )
            Spacer(Modifier.height(8.dp))
            Text(packageName, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private const val SELECTED_CHARACTER_KEY = "selected_character"
