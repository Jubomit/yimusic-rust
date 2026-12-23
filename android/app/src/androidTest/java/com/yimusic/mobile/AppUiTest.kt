package com.yimusic.mobile

import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.unit.dp
import com.yimusic.mobile.data.LocalData
import com.yimusic.mobile.player.Track
import com.yimusic.mobile.ui.App
import com.yimusic.mobile.ui.AppModel
import com.yimusic.mobile.ui.FakePlayer
import com.yimusic.mobile.ui.FakeSource
import com.yimusic.mobile.ui.MemoryStore
import com.yimusic.mobile.ui.PlayerUi
import com.yimusic.mobile.ui.Screen
import com.yimusic.mobile.ui.Tab
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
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
        assertEquals(1, compose.onAllNodesWithText("1 música").fetchSemanticsNodes().size)
    }

    @Test
    fun menuDaFaixaAdicionaAFila() {
        show()
        compose.onNodeWithContentDescription("Opções de Primeira").performClick()
        compose.onNodeWithText("Adicionar à fila").performClick()
        assertEquals("add 1", player.calls.last())
    }

    private val fila = listOf("Uma", "Duas", "Tres", "Quatro").mapIndexed { i, t -> Track("faixa0$i", t, "A", durationMs = 60_000) }

    private fun tocar(index: Int = 1) = compose.runOnUiThread {
        model.onPlayer(PlayerUi(fila, index, playing = true, nextIndex = index + 1, previousIndex = index - 1))
    }

    @Test
    fun arrastarACapaTrocaDeFaixa() {
        show()
        // Fora do início, que também mostra o nome da faixa atual.
        compose.runOnUiThread { model.select(Tab.LIBRARY) }
        tocar()
        compose.onNodeWithTag("mini").performTouchInput { swipeLeft() }
        compose.waitForIdle()
        assertEquals("next", player.calls.last())
        compose.onNodeWithTag("mini").performTouchInput { swipeRight() }
        compose.waitForIdle()
        assertEquals("previous", player.calls.last())
        tocar(0)
        compose.onAllNodesWithText("Uma").assertCountEquals(1)
    }

    @Test
    fun miniPlayerTemAnteriorTocarProximaNessaOrdem() {
        show()
        tocar()
        compose.waitForIdle()
        fun left(label: String) = compose.onNodeWithContentDescription(label).fetchSemanticsNode().boundsInRoot.left
        assertTrue(left("Anterior") < left("Pausar"))
        assertTrue(left("Pausar") < left("Próxima"))
        compose.onNodeWithContentDescription("Anterior").performClick()
        assertEquals("previous", player.calls.last())
        compose.onNodeWithContentDescription("Próxima").performClick()
        assertEquals("next", player.calls.last())
    }

    private fun arrastarAba(from: Tab, to: Float) = compose.onNodeWithTag("tabs").performTouchInput {
        val slot = width / Tab.entries.size.toFloat()
        swipe(Offset(slot * (from.ordinal + 0.5f), centerY), Offset(slot * (to + 0.5f), centerY), durationMillis = 900)
    }

    @Test
    fun arrastarABarraTrocaDeAba() {
        show()
        arrastarAba(Tab.HOME, 2f)
        compose.waitForIdle()
        assertEquals(Tab.LIBRARY, model.tab)
        compose.onNodeWithText("Entrar").assertIsDisplayed()
        compose.onNodeWithTag("home").assertDoesNotExist()
        arrastarAba(Tab.LIBRARY, 5f)
        compose.waitForIdle()
        assertEquals(Tab.DOWNLOADS, model.tab)
    }

    @Test
    fun arrastarPoucoMantemATelaAberta() {
        show()
        compose.runOnUiThread { model.open(Screen.Settings) }
        arrastarAba(Tab.HOME, 0.3f)
        compose.waitForIdle()
        assertEquals(Tab.HOME, model.tab)
        assertEquals(listOf<Screen>(Screen.Settings), model.stack.toList())
    }

    @Test
    fun puxarFechaEPuxarPoucoDevolve() {
        show()
        tocar()
        compose.onNodeWithTag("mini").performClick()
        compose.onNodeWithTag("nowPlaying").performTouchInput { swipeDown(startY = centerY, endY = centerY + 60.dp.toPx(), durationMillis = 1500) }
        compose.onNodeWithTag("nowPlaying").assertIsDisplayed()
        compose.onNodeWithTag("nowPlaying").performTouchInput { swipeDown(startY = centerY, endY = centerY + 300.dp.toPx()) }
        compose.onNodeWithTag("nowPlaying").assertDoesNotExist()
        assertEquals(false, model.nowPlayingOpen)
    }

    @Test
    fun gestoDeVoltarMostraOPlayerDescendo() {
        lateinit var back: OnBackPressedDispatcher
        compose.runOnUiThread { model.start() }
        compose.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            App(model)
        }
        tocar()
        compose.onNodeWithTag("mini").performClick()
        compose.waitForIdle()
        fun top() = compose.onNodeWithContentDescription("Fechar").fetchSemanticsNode().positionInRoot.y
        fun event(progress: Float) = BackEventCompat(0f, 0f, progress, BackEventCompat.EDGE_LEFT)
        val rest = top()

        compose.runOnUiThread { back.dispatchOnBackStarted(event(0f)) }
        compose.runOnUiThread { back.dispatchOnBackProgressed(event(1f)) }
        compose.waitForIdle()
        assertTrue("o player não desceu", top() > rest)
        compose.runOnUiThread { back.dispatchOnBackCancelled() }
        compose.waitForIdle()
        assertEquals(rest, top())
        assertEquals(true, model.nowPlayingOpen)

        compose.runOnUiThread { back.onBackPressed() }
        compose.waitForIdle()
        compose.onNodeWithTag("nowPlaying").assertDoesNotExist()
    }

    @Test
    fun arrastarNaFilaMoveUmaVezSo() {
        show()
        tocar()
        compose.runOnUiThread { model.queueOpen = true }
        compose.onAllNodesWithContentDescription("Arrastar para reordenar", useUnmergedTree = true)[0].performTouchInput {
            swipeDown(startY = centerY, endY = centerY + 144.dp.toPx() + viewConfiguration.touchSlop, durationMillis = 1000)
        }
        compose.waitForIdle()
        assertEquals(listOf("move 0 2"), player.calls.filter { it.startsWith("move") })
    }

    @Test
    fun entraEVoltaDaTelaDeAjustes() {
        show()
        compose.onNodeWithContentDescription("Configurações").performClick()
        compose.onNodeWithContentDescription("Voltar").performClick()
        compose.onNodeWithTag("home").assertIsDisplayed()
    }

    @Test
    fun menuSaiDepoisDaAcao() {
        show()
        compose.onNodeWithContentDescription("Opções de Primeira").performClick()
        compose.onNodeWithText("Tocar em seguida").performClick()
        compose.onNodeWithTag("trackMenu").assertDoesNotExist()
        assertEquals(null, model.menuTrack)
    }
}
