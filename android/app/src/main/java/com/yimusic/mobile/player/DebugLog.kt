package com.yimusic.mobile.player

import android.content.Context
import android.content.pm.ApplicationInfo
import android.util.Log
import java.io.File

/**
 * Diário do player, só em build de debug: alguns fabricantes filtram o logcat dos apps.
 * Leitura: `adb shell run-as com.yimusic.mobile cat files/player.log`. Nunca gravar URL, cookie ou token.
 */
class DebugLog(context: Context) {
    private val file = File(context.filesDir, "player.log")
        .takeIf { context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0 }

    fun add(line: String) {
        val target = file ?: return
        Log.w("YiPlayer", line)
        if (target.length() > 512 * 1024) target.delete()
        target.appendText("${System.currentTimeMillis() / 1000} $line\n")
    }
}
