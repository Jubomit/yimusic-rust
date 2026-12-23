package com.yimusic.mobile

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.os.Bundle
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.lifecycleScope
import com.yimusic.mobile.core.CoreProvider
import com.yimusic.mobile.data.CoreSource
import com.yimusic.mobile.ui.YiTheme
import com.yimusic.mobile.ui.userMessage
import kotlinx.coroutines.launch

private const val MUSIC = "https://music.youtube.com"
private const val LOGIN = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com%2F"

/**
 * Login na própria página do Google. A senha é digitada lá; o app só lê, ao final,
 * os cookies do YouTube Music e os guarda cifrados no cofre.
 */
class LoginActivity : ComponentActivity() {
    private var busy by mutableStateOf(false)
    private var status by mutableStateOf("")
    private var lastTried = ""

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            var pasting by remember { mutableStateOf(false) }
            YiTheme("dark") {
                Surface(Modifier.fillMaxSize()) {
                    Column(Modifier.safeDrawingPadding()) {
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            TextButton(onClick = { finish() }) { Text("Cancelar") }
                            Text(status, Modifier.weight(1f).padding(horizontal = 8.dp), maxLines = 3)
                            TextButton(onClick = { pasting = true }) { Text("Colar cookie") }
                        }
                        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
                        AndroidView(
                            factory = { context ->
                                WebView(context).apply {
                                    settings.javaScriptEnabled = true
                                    settings.domStorageEnabled = true
                                    settings.allowFileAccess = false
                                    settings.allowContentAccess = false
                                    webViewClient = object : WebViewClient() {
                                        override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                                            busy = true
                                        }

                                        override fun onPageFinished(view: WebView, url: String?) {
                                            busy = false
                                            if (url?.startsWith("$MUSIC/") == true) finishIfSignedIn()
                                        }
                                    }
                                    loadUrl(LOGIN)
                                }
                            },
                            modifier = Modifier.fillMaxSize(),
                            onRelease = { it.destroy() },
                        )
                    }
                }
                if (pasting) {
                    var cookie by remember { mutableStateOf("") }
                    AlertDialog(
                        onDismissRequest = { pasting = false },
                        title = { Text("Colar cookie") },
                        text = {
                            OutlinedTextField(
                                cookie,
                                { cookie = it.take(20_000) },
                                placeholder = { Text("SAPISID=...; SID=...") },
                                visualTransformation = PasswordVisualTransformation(),
                                singleLine = true,
                            )
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    pasting = false
                                    save(cookie, fromPaste = true)
                                },
                                enabled = cookie.isNotBlank(),
                            ) { Text("Entrar") }
                        },
                        dismissButton = { TextButton(onClick = { pasting = false }) { Text("Cancelar") } },
                    )
                }
            }
        }
    }

    private fun finishIfSignedIn() {
        val cookie = CookieManager.getInstance().getCookie(MUSIC).orEmpty()
        if ("SAPISID=" in cookie && cookie != lastTried) save(cookie, fromPaste = false)
    }

    private fun save(cookie: String, fromPaste: Boolean) {
        lastTried = cookie
        busy = true
        status = "Conferindo a conta..."
        lifecycleScope.launch {
            try {
                CoreSource(null) { CoreProvider.get(applicationContext) }.importCookie(cookie)
                // O player usa o mesmo pote de cookies das WebViews.
                if (fromPaste) shareWithPlayer(cookie)
                CookieManager.getInstance().flush()
                setResult(RESULT_OK)
                finish()
            } catch (e: Exception) {
                status = e.userMessage()
                busy = false
            }
        }
    }

    private fun shareWithPlayer(header: String) {
        val jar = CookieManager.getInstance()
        header.split(';').map(String::trim).filter { '=' in it && '\n' !in it }.forEach {
            jar.setCookie(MUSIC, "$it; Domain=.youtube.com; Path=/; Secure")
        }
    }
}
