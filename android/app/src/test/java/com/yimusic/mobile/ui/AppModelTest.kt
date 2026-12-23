package com.yimusic.mobile.ui

import com.yimusic.mobile.core.LyricLine
import com.yimusic.mobile.core.Section
import com.yimusic.mobile.data.LocalData
import com.yimusic.mobile.player.AudioSettings
import com.yimusic.mobile.player.Track
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class AppModelTest {
    private val source = FakeSource()
    private val player = FakePlayer()
    private val store = MemoryStore()
    private val model = AppModel(source, player, LocalData(store), TestScope(UnconfinedTestDispatcher()), clock = { 42 })

    @Test
    fun carregaInicioEMostraErro() {
        model.start()
        assertTrue(model.home is Load.Ready)
        source.fail = true
        model.loadHome()
        assertTrue(model.home is Load.Error)
    }

    @Test
    fun inicioSalvoFicaQuandoARedeFalha() {
        val saved = listOf(Section("Salvo", listOf(Track("aaaaaa")), emptyList()))
        source.saved = saved
        source.fail = true
        model.start()
        assertEquals(Load.Ready(saved), model.home)
        source.fail = false
        model.loadHome()
        assertEquals("Para você", (model.home as Load.Ready).value.first().title)
    }

    @Test
    fun comecoDoInicioFicaQuandoORestoFalha() {
        source.first = listOf(Section("Começo", listOf(Track("aaaaaa")), emptyList()))
        source.fail = true
        model.start()
        assertEquals(Load.Ready(source.first), model.home)
    }

    @Test
    fun espiarABibliotecaCarregaUmaVezSemTrocarDeAba() {
        model.onSignedIn()
        val before = source.libraryCalls
        model.prepare(Tab.LIBRARY)
        model.select(Tab.LIBRARY)
        assertEquals(before, source.libraryCalls)
        model.select(Tab.HOME)
        model.logout()
        model.prepare(Tab.LIBRARY)
        assertEquals(before, source.libraryCalls)
        assertEquals(Tab.HOME, model.tab)
    }

    @Test
    fun voltarFechaUmaCoisaDeCadaVez() {
        model.select(Tab.SEARCH)
        model.open(Screen.Settings)
        model.nowPlayingOpen = true
        model.queueOpen = true
        assertTrue(model.back())
        assertFalse(model.queueOpen)
        assertTrue(model.back())
        assertFalse(model.nowPlayingOpen)
        assertTrue(model.back())
        assertTrue(model.stack.isEmpty())
        assertTrue(model.back())
        assertEquals(Tab.HOME, model.tab)
        assertFalse(model.back())
    }

    @Test
    fun voltarNaoCarregaDeNovoMasAbrirSim() {
        val lista = Screen.Collection(Screen.Kind.PLAYLIST, "PL1", "Lista")
        model.open(lista)
        model.open(Screen.Artist("UC1", "Artista"))
        source.fail = true
        model.back()
        assertTrue(model.collection is Load.Ready)
        assertEquals(1, source.playlistCalls)
        model.back()
        model.open(lista)
        assertEquals(2, source.playlistCalls)
    }

    @Test
    fun tocarNaAbaAbertaVoltaAoTopoSoNaRaiz() {
        model.open(Screen.Settings)
        model.select(Tab.HOME)
        assertTrue(model.stack.isEmpty())
        assertEquals(0, model.topRequests)
        model.select(Tab.HOME)
        assertEquals(1, model.topRequests)
    }

    @Test
    fun buscaGravaOTermo() {
        model.search("  rock ")
        model.search("pop")
        model.search("Rock")
        assertEquals(listOf("Rock", "pop"), model.searches)
        assertTrue(model.results is Load.Ready)
    }

    @Test
    fun historicoGuardaSoOQueTocou() {
        val queue = listOf(Track("aaaaaa", "T", "A", durationMs = 2000))
        model.onPlayer(PlayerUi(queue, buffering = true))
        assertTrue(model.history.isEmpty())
        model.onPlayer(PlayerUi(queue, playing = true))
        model.onPlayer(PlayerUi(queue, playing = true, positionMs = 500))
        assertEquals(1, model.history.size)
        assertEquals(42, model.history[0].playedAt)
        model.clearHistory()
        assertTrue(model.history.isEmpty())
    }

    @Test
    fun curtirDesfazQuandoFalha() {
        val track = Track("aaaaaa")
        model.toggleLike(track)
        assertTrue(model.liked.isEmpty())
        source.signedIn = true
        model.start()
        model.toggleLike(track)
        assertTrue("aaaaaa" in model.liked)
        source.likeFails = true
        model.toggleLike(track)
        assertTrue("aaaaaa" in model.liked)
    }

    @Test
    fun radioTocaAFaixaEAsParecidas() {
        model.startRadio(Track("aaaaaa"))
        assertEquals(listOf("aaaaaa", "ffffff"), player.played.map { it.id })
    }

    @Test
    fun audioGravadoSemApagarOutrasPreferencias() {
        store.map["prefs"] = """{"eqPreset":"rock"}"""
        model.setAudioSettings(AudioSettings(compressor = true))
        assertTrue("rock" in store.map.getValue("prefs"))
        assertTrue(LocalData(store).audio().compressor)
        assertEquals(listOf("audio true"), player.calls)
    }

    @Test
    fun sairLimpaAConta() {
        source.signedIn = true
        model.onSignedIn()
        model.logout()
        assertFalse(model.signedIn)
        assertTrue(model.library is Load.Idle)
        assertEquals("stop", player.calls.last())
    }

    @Test
    fun linhaAtivaDaLetraETempo() {
        val lines = listOf(LyricLine(500, "a"), LyricLine(1500, "b"))
        assertEquals(-1, activeLine(lines, 0))
        assertEquals(0, activeLine(lines, 1499))
        assertEquals(1, activeLine(lines, 9000))
        assertEquals("1:05", formatTime(65_000))
        assertEquals("1:00:01", formatTime(3_601_000))
    }

    @Test
    fun curtidasJaVemMarcadasComContaConectada() {
        source.signedIn = true
        model.start()
        assertEquals(setOf("dddddd"), model.liked)
    }
}
