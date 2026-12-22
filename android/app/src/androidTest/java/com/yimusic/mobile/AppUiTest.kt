package com.yimusic.mobile

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import com.yimusic.mobile.data.LocalData
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.ui.App
import com.yimusic.mobile.ui.AppModel
import com.yimusic.mobile.ui.FakePlayer
import com.yimusic.mobile.ui.FakeSource
import com.yimusic.mobile.ui.MemoryStore
import com.yimusic.mobile.ui.PlayerUi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/** Navegação e estados das telas, com catálogo e player falsos (sem rede). */
class AppUiTest {
    @get:Rule
    val compose = createComposeRule()

    private val source = FakeSource()
    private val player = FakePlayer()
    private val model = AppModel(source, player, LocalData(MemoryStore()), CoroutineScope(Dispatchers.Unconfined))

    private fun show() {
        compose.runOnUiThread { model.start() }
        compose.setContent { App(model) }
    }

    @Test
    fun inicioTocaAFaixaEscolhida() {
        show()
        compose.onNodeWithText("Segunda").performClick()
        assertEquals("play 1 false", player.calls.last())
    }

    @Test
    fun abasBuscaEBiblioteca() {
        show()
        compose.onNodeWithTag("tab-SEARCH").performClick()
        compose.onNodeWithTag("search").performTextInput("rock")
        compose.onNodeWithTag("search").performImeAction()
        compose.onNodeWithText("Achada rock").assertIsDisplayed()
        compose.onNodeWithTag("tab-LIBRARY").performClick()
        compose.onNodeWithText("Entrar").assertIsDisplayed()
    }

    @Test
    fun erroOfereceNovaTentativa() {
        source.fail = true
        show()
        source.fail = false
        compose.onNodeWithText("Tentar de novo").performClick()
        compose.onNodeWithText("Primeira").assertIsDisplayed()
    }

    @Test
    fun miniPlayerAbreTocandoAgoraEFila() {
        show()
        compose.runOnUiThread {
            model.onPlayer(PlayerUi(listOf(Track("aaaaaa", "Faixa atual", "A", durationMs = 60_000)), playing = true))
        }
        compose.onNodeWithTag("mini").performClick()
        compose.onNodeWithTag("nowPlaying").assertIsDisplayed()
        compose.onNodeWithContentDescription("Fila").performClick()
        compose.onNodeWithTag("queue").assertIsDisplayed()
        assertEquals(1, compose.onAllNodesWithText("Fila (1)").fetchSemanticsNodes().size)
    }

    @Test
    fun menuDaFaixaAdicionaAFila() {
        show()
        compose.onNodeWithContentDescription("Opções de Primeira").performClick()
        compose.onNodeWithText("Adicionar à fila").performClick()
        assertEquals("add 1", player.calls.last())
    }
}
