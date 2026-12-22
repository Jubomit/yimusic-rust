package com.yimusic.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.player.AudioSettings
import kotlin.math.roundToInt

private val THEME_NAMES = listOf("auto" to "Automático", "dark" to "Escuro", "oled" to "Preto", "light" to "Claro", "sunset" to "Pôr do sol")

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
private const val MAX_GAIN = 12f

@Composable
fun SettingsScreen(model: AppModel, onSignIn: () -> Unit, version: String, extra: @Composable () -> Unit = {}) {
    Column(Modifier.fillMaxSize()) {
        Header("Ajustes", onBack = { model.back() })
        Column(Modifier.verticalScroll(rememberScrollState()).testTag("settings").padding(bottom = LocalBottomSpace.current)) {
            SectionTitle("Aparência", first = true)
            Row(
                Modifier.horizontalScroll(rememberScrollState()).selectableGroup().padding(horizontal = 20.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                THEME_NAMES.forEach { (id, name) -> ThemeTile(model, id, name) }
            }
            Text(
                "A cor do app vem da capa que está tocando. Só o Pôr do sol tem cor fixa.",
                Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = Yi.colors.dim,
            )
            SectionTitle("Som")
            val preset = EQ_PRESETS.firstOrNull { it.second == model.audio.eq }?.first ?: "Personalizado"
            LineItem("Equalizador", YiIcons.Equalizer, detail = preset) { model.open(Screen.Equalizer) }
            SectionTitle("Conta")
            if (model.signedIn) {
                Column(Modifier.padding(horizontal = 20.dp)) {
                    Text(model.account?.name?.ifEmpty { "Conta Google" } ?: "Conta Google", style = MaterialTheme.typography.bodyLarge)
                    Text(
                        model.account?.message?.ifEmpty { "Conectada" } ?: "Conectada",
                        style = MaterialTheme.typography.bodySmall,
                        color = Yi.colors.dim,
                    )
                    Spacer(Modifier.height(12.dp))
                    Button(
                        onClick = model::logout,
                        Modifier.height(48.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = Yi.colors.slab, contentColor = Yi.colors.ink),
                    ) { Text("Sair da conta") }
                }
            } else {
                Button(onClick = onSignIn, Modifier.padding(horizontal = 20.dp).height(56.dp)) { Text("Entrar com o Google") }
            }
            extra()
            Text(
                "YiMusic $version, projeto independente, sem vínculo com Google ou YouTube.",
                Modifier.padding(start = 20.dp, end = 20.dp, top = 32.dp),
                style = MaterialTheme.typography.bodySmall,
                color = Yi.colors.dim,
            )
        }
    }
}

/** Miniatura do app com as cores de cada tema, tiradas da capa atual. */
@Composable
private fun ThemeTile(model: AppModel, id: String, name: String) {
    val cover = model.playerUi.track?.artworkUrl
    val p = paletteOf(seedFor(id, rememberSeed(cover)), lookOf(id, isSystemInDarkTheme()))
    val selected = model.theme == id
    val shape = RoundedCornerShape(22.dp)
    Column(Modifier.width(108.dp).selectable(selected, role = Role.RadioButton) { model.chooseTheme(id) }) {
        Column(
            Modifier
                .fillMaxWidth()
                .height(156.dp)
                .border(if (selected) 3.dp else 1.dp, if (selected) Yi.colors.pop else Yi.colors.lift, shape)
                .padding(6.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(p.ground)
                .padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom),
        ) {
            Box(Modifier.fillMaxWidth().weight(1f).clip(RoundedCornerShape(10.dp)).background(p.fill)) {
                if (!cover.isNullOrEmpty()) Art(cover, Modifier.fillMaxSize())
            }
            Box(Modifier.fillMaxWidth(0.7f).height(8.dp).background(p.pop, CircleShape))
            Box(Modifier.fillMaxWidth().height(28.dp).background(p.lift, RoundedCornerShape(10.dp)))
        }
        Text(name, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleMedium, maxLines = 1)
    }
}

@Composable
fun EqualizerScreen(model: AppModel) {
    val audio = model.audio
    fun update(next: AudioSettings) = model.setAudioSettings(next)
    Column(Modifier.fillMaxSize()) {
        Header("Equalizador", onBack = { model.back() })
        Column(Modifier.verticalScroll(rememberScrollState()).testTag("equalizer").padding(bottom = LocalBottomSpace.current)) {
            Row(
                Modifier.horizontalScroll(rememberScrollState()).selectableGroup().padding(horizontal = 20.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                EQ_PRESETS.forEach { (name, gains) ->
                    val on = audio.eq == gains
                    Box(
                        Modifier
                            .height(48.dp)
                            .clip(CircleShape)
                            .background(if (on) Yi.colors.pop else Yi.colors.slab)
                            .selectable(on, role = Role.RadioButton) { update(audio.copy(eq = gains)) }
                            .padding(horizontal = 18.dp),
                        contentAlignment = Alignment.Center,
                    ) { Text(name, style = MaterialTheme.typography.titleMedium, color = if (on) Yi.colors.onPop else Yi.colors.ink) }
                }
            }
            Row(
                Modifier
                    .padding(20.dp)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(28.dp))
                    .background(Yi.colors.slab)
                    .padding(horizontal = 14.dp, vertical = 20.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                BANDS.forEachIndexed { i, band ->
                    Band(band, audio.eq[i]) { v -> update(audio.copy(eq = audio.eq.toMutableList().also { it[i] = v })) }
                }
            }
            Column(Modifier.padding(horizontal = 20.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Pré-amp", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                    Text("${gain(audio.preamp)} dB", style = MaterialTheme.typography.bodyMedium.steady, color = Yi.colors.dim)
                }
                BarSlider(
                    (audio.preamp + MAX_GAIN) / (2 * MAX_GAIN),
                    { update(audio.copy(preamp = (it * 2 * MAX_GAIN - MAX_GAIN).roundToInt().toFloat())) },
                    Modifier.semantics { contentDescription = "Pré-amp" },
                )
                Toggle("Normalizar volume", audio.normalize) { update(audio.copy(normalize = it)) }
                Toggle("Compressor", audio.compressor) { update(audio.copy(compressor = it)) }
            }
        }
    }
}

private fun gain(value: Float) = value.roundToInt().let { if (it > 0) "+$it" else "$it" }

/** Uma banda do equalizador: arrastar ou tocar em qualquer altura da coluna. */
@Composable
private fun Band(label: String, value: Float, onChange: (Float) -> Unit) {
    val change by rememberUpdatedState(onChange)
    val pop = Yi.colors.pop
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text(gain(value), style = MaterialTheme.typography.titleMedium.steady)
        Box(
            Modifier
                .size(48.dp, 230.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(Yi.colors.ground)
                .drawBehind {
                    // Sobra um pedaço mesmo no mínimo, para a coluna não sumir.
                    val height = size.height * (0.08f + 0.92f * (value + MAX_GAIN) / (2 * MAX_GAIN))
                    drawRoundRect(pop, Offset(0f, size.height - height), Size(size.width, height), CornerRadius(16.dp.toPx()))
                }
                .semantics {
                    contentDescription = label
                    stateDescription = "${gain(value)} decibéis"
                    progressBarRangeInfo = ProgressBarRangeInfo(value, -MAX_GAIN..MAX_GAIN, 23)
                    setProgress { change(it.roundToInt().toFloat().coerceIn(-MAX_GAIN, MAX_GAIN)); true }
                }
                .pointerInput(Unit) {
                    fun at(y: Float) = change(((1 - (y / size.height).coerceIn(0f, 1f)) * 2 * MAX_GAIN - MAX_GAIN).roundToInt().toFloat())
                    detectTapGestures { at(it.y) }
                }
                .pointerInput(Unit) {
                    fun at(y: Float) = change(((1 - (y / size.height).coerceIn(0f, 1f)) * 2 * MAX_GAIN - MAX_GAIN).roundToInt().toFloat())
                    detectVerticalDragGestures { touch, _ ->
                        touch.consume()
                        at(touch.position.y)
                    }
                },
        )
        Text(label, style = MaterialTheme.typography.labelMedium, color = Yi.colors.dim)
    }
}

@Composable
private fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(checked, role = Role.Switch, onValueChange = onChange).height(60.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked, null)
    }
}
