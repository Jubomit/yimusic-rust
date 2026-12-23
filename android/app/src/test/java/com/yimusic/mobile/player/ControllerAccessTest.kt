package com.yimusic.mobile.player

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ControllerAccessTest {
    private fun may(own: Boolean = false, trusted: Boolean = false, unknown: Boolean = false, sdk: Int = 34) =
        mayControl(own, trusted, unknown, sdk)

    @Test
    fun `o proprio app e o sistema controlam`() {
        assertTrue(may(own = true))
        assertTrue(may(trusted = true))
    }

    @Test
    fun `outro app nao controla em nenhuma versao`() {
        for (sdk in 26..37) assertFalse("sdk $sdk", may(sdk = sdk))
    }

    @Test
    fun `remetente desconhecido so passa antes do Android 9`() {
        assertTrue(may(unknown = true, sdk = 26))
        assertTrue(may(unknown = true, sdk = 27))
        assertFalse(may(unknown = true, sdk = 28))
    }
}
