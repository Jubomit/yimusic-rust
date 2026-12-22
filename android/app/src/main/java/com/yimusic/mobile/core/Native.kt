package com.yimusic.mobile.core

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import uniffi.yimusic_android.Core
import uniffi.yimusic_android.Keystore
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Inicializa o TLS do Rust, que precisa do `Context` antes da primeira conexão. */
object Tls {
    init {
        System.loadLibrary("yimusic_android")
    }

    external fun init(context: Context)
}

/** AES-256-GCM com chave que não sai do Android Keystore. Formato: iv (12) + cifra. */
class KeystoreCipher(private val alias: String = "yimusic_vault") : Keystore {
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    override fun encrypt(data: ByteArray): ByteArray? = runCatching {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        cipher.iv + cipher.doFinal(data)
    }.getOrNull()

    override fun decrypt(data: ByteArray): ByteArray? = runCatching {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, 12))
        cipher.doFinal(data, 12, data.size - 12)
    }.getOrNull()
}

/** Uma instância do núcleo por processo. */
object CoreProvider {
    @Volatile
    private var core: Core? = null

    fun get(context: Context): Core = core ?: synchronized(this) {
        core ?: run {
            val app = context.applicationContext
            Tls.init(app)
            Core(app.filesDir.absolutePath, KeystoreCipher()).also { core = it }
        }
    }
}
