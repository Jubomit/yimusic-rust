package com.yimusic.mobile.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.player.AudioSettings
import kotlin.math.roundToInt

private val THEME_NAMES = listOf("auto" to "Automático", "dark" to "Escuro", "light" to "Claro", "oled" to "OLED", "sunset" to "Pôr do sol")

/** Mesmos presets do desktop (eq.rs). */
val EQ_PRESETS = listOf(
    "Plano" to listOf(0f, 0f, 0f, 0f, 0f),
    "Bass Boost" to listOf(8f, 6f, 2f, 0f, -1f),
    "Eletrônica" to listOf(6f, 4f, -1f, 3f, 5f),
    "Vocal" to listOf(-2f, 1f, 5f, 4f, 1f),
    "Rock" to listOf(5f, 3f, -2f, 4f, 6f),
    "Acústico" to listOf(3f, 2f, 1f, 3f, 3f),
)
private val BANDS = listOf("60 Hz", "250 Hz", "1 kHz", "4 kHz", "14 kHz")

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(model: AppModel, onSignIn: () -> Unit, version: String, extra: @Composable () -> Unit = {}) {
    Column(Modifier.fillMaxSize()) {
        Header("Configurações", onBack = { model.back() })
        Column(Modifier.verticalScroll(rememberScrollState()).testTag("settings")) {
            SectionTitle("Conta")
            if (model.signedIn) {
                ListItem(
                    headlineContent = { Text(model.account?.name?.ifEmpty { "Conta Google" } ?: "Conta Google") },
                    supportingContent = {
                        Text(model.account?.message?.ifEmpty { "Conectada" } ?: "Conectada")
                    },
                )
                OutlinedButton(onClick = model::logout, Modifier.padding(horizontal = 16.dp)) { Text("Sair da conta") }
            } else {
                OutlinedButton(onClick = onSignIn, Modifier.padding(horizontal = 16.dp)) { Text("Entrar com o Google") }
            }
            SectionTitle("Tema")
            androidx.compose.foundation.layout.FlowRow(
                Modifier.padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                THEME_NAMES.forEach { (id, name) ->
                    FilterChip(selected = model.theme == id, onClick = { model.chooseTheme(id) }, label = { Text(name) })
                }
            }
            SectionTitle("Áudio")
            ListItem(
                headlineContent = { Text("Equalizador") },
                modifier = Modifier.clickable { model.open(Screen.Equalizer) },
            )
            extra()
            Text(
                "YiMusic $version · projeto independente, sem vínculo com Google ou YouTube.",
                Modifier.padding(16.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
fun EqualizerScreen(model: AppModel) {
    val audio = model.audio
    fun update(next: AudioSettings) = model.setAudioSettings(next)
    Column(Modifier.fillMaxSize()) {
        Header("Equalizador", onBack = { model.back() })
        Column(Modifier.verticalScroll(rememberScrollState()).testTag("equalizer").padding(horizontal = 16.dp)) {
            androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                EQ_PRESETS.forEach { (name, gains) ->
                    FilterChip(selected = audio.eq == gains, onClick = { update(audio.copy(eq = gains)) }, label = { Text(name) })
                }
            }
            BANDS.forEachIndexed { i, band ->
                Band(band, audio.eq[i]) { v -> update(audio.copy(eq = audio.eq.toMutableList().also { it[i] = v })) }
            }
            Band("Pré-amp", audio.preamp) { update(audio.copy(preamp = it)) }
            Toggle("Normalizar volume", audio.normalize) { update(audio.copy(normalize = it)) }
            Toggle("Compressor", audio.compressor) { update(audio.copy(compressor = it)) }
        }
    }
}

@Composable
private fun Band(label: String, value: Float, onChange: (Float) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.width(72.dp), style = MaterialTheme.typography.bodySmall)
        Slider(value, { onChange(it.roundToInt().toFloat()) }, Modifier.weight(1f), valueRange = -12f..12f)
        Text("${value.roundToInt()} dB", Modifier.width(52.dp), style = MaterialTheme.typography.bodySmall)
    }
}

@Composable
private fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Switch(checked, onChange)
    }
}
