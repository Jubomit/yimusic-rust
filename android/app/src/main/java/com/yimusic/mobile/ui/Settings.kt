package com.yimusic.mobile.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

private val THEME_NAMES = listOf("auto" to "Automático", "dark" to "Escuro", "oled" to "Preto", "light" to "Claro", "sunset" to "Pôr do sol")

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
            val audio = model.audio
            Column(Modifier.padding(horizontal = 20.dp)) {
                Toggle("Normalizar volume", audio.normalize) { model.setAudioSettings(audio.copy(normalize = it)) }
                Toggle("Compressor", audio.compressor) { model.setAudioSettings(audio.copy(compressor = it)) }
            }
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
private fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(checked, role = Role.Switch, onValueChange = onChange).height(60.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked, null)
    }
}
