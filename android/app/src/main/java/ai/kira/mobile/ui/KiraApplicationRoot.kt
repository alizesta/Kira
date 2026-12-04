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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.ui.components.KiraCard
import ai.kira.mobile.ui.theme.KiraPalette

private enum class AppDestination(val label: String, val symbol: String) {
    CHAT("گفت‌وگو", "◉"),
    CHARACTERS("شخصیت‌ها", "✦"),
    SETTINGS("تنظیمات", "⚙")
}

/** Native app shell; feature behavior is connected by the subsequent implementation tasks. */
@Composable
fun KiraApplicationRoot(container: KiraContainer) {
    var destination by rememberSaveable { mutableStateOf(AppDestination.CHAT) }
    var selectedCharacter by rememberSaveable { mutableStateOf("kira") }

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
        Surface(
            modifier = Modifier.fillMaxSize().padding(contentPadding),
            color = MaterialTheme.colorScheme.background
        ) {
            when (destination) {
                AppDestination.CHAT -> ChatLanding(selectedCharacter)
                AppDestination.CHARACTERS -> CharacterPicker(selectedCharacter) {
                    selectedCharacter = it
                    destination = AppDestination.CHAT
                }
                AppDestination.SETTINGS -> SettingsLanding(container.appContext.packageName)
            }
        }
    }
}

@Composable
private fun ChatLanding(characterId: String) {
    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)
    ) {
        Text("Kira", style = MaterialTheme.typography.headlineLarge, color = MaterialTheme.colorScheme.onBackground)
        Text("همراه هوشمندت", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        KiraCard {
            Text("شخصیت فعال", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(6.dp))
            Text(characterTitle(characterId), style = MaterialTheme.typography.titleLarge)
            Spacer(Modifier.height(8.dp))
            Text(
                "پوستهٔ بومی و مسیر ناوبری آماده است. گفت‌وگوی واقعی پس از اتصال ذخیره‌سازی، پروفایل و درگاه مدل فعال می‌شود.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
    }
}

@Composable
private fun CharacterPicker(selected: String, onSelect: (String) -> Unit) {
    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("شخصیت‌ها", style = MaterialTheme.typography.headlineMedium)
        listOf("kira", "ren", "mika").forEach { id ->
            KiraCard {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(characterTitle(id), style = MaterialTheme.typography.titleMedium)
                        Text(
                            if (id == selected) "انتخاب‌شده" else "انتخاب برای گفت‌وگو",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    TextButton(onClick = { onSelect(id) }, enabled = id != selected) {
                        Text(if (id == selected) "فعال" else "انتخاب")
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsLanding(packageName: String) {
    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("تنظیمات", style = MaterialTheme.typography.headlineMedium)
        KiraCard {
            Text("هستهٔ اندروید", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(6.dp))
            Text("پوسته و Composition Root راه‌اندازی شده‌اند؛ اتصال Core و Provider هنوز پیکربندی نشده است.")
            Spacer(Modifier.height(8.dp))
            Text(packageName, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private fun characterTitle(id: String): String = when (id) {
    "ren" -> "Ren"
    "mika" -> "Mika"
    else -> "Kira"
}
