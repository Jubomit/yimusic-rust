package com.yimusic.mobile

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.yimusic.mobile.core.CoreProvider
import com.yimusic.mobile.core.KeystoreCipher
import com.yimusic.mobile.core.parseSearch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Chama o Rust pelo Kotlin no aparelho. A busca precisa de internet. */
@RunWith(AndroidJUnit4::class)
class CoreTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun buscaRealVolta() = runBlocking {
        val result = parseSearch(CoreProvider.get(context).search("Despacito"))
        assertTrue(result.tracks.isNotEmpty() || result.videos.isNotEmpty())
    }

    @Test
    fun preferenciaGravadaVolta() {
        val core = CoreProvider.get(context)
        core.storeSet("theme", "\"oled\"")
        assertEquals("\"oled\"", core.storeGet("theme"))
    }

    @Test
    fun keystoreCifraEDecifra() {
        val cipher = KeystoreCipher("yimusic_teste")
        val plain = "SAPISID=segredo".toByteArray()
        val sealed = cipher.encrypt(plain)!!
        assertFalse(String(sealed).contains("segredo"))
        assertArrayEquals(plain, cipher.decrypt(sealed))
        sealed[sealed.size - 1] = (sealed.last() + 1).toByte()
        assertNull(cipher.decrypt(sealed))
    }
}
