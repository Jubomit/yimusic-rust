package com.yimusic.mobile.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** Cores do desktop (theme.css). */
private fun dark(background: Color, surface: Color, card: Color, accent: Color) = darkColorScheme(
    primary = accent,
    onPrimary = Color.White,
    primaryContainer = accent.copy(alpha = 0.28f),
    onPrimaryContainer = Color.White,
    secondary = accent,
    secondaryContainer = accent.copy(alpha = 0.22f),
    onSecondaryContainer = Color.White,
    background = background,
    onBackground = Color.White,
    surface = background,
    onSurface = Color.White,
    surfaceVariant = card,
    onSurfaceVariant = Color(0xFFA1A1AA),
    surfaceContainer = surface,
    surfaceContainerLow = surface,
    surfaceContainerHigh = card,
    surfaceContainerHighest = card,
)

private val DARK = dark(Color(0xFF030305), Color(0xFF14141C), Color(0xFF1A1A20), Color(0xFFFF0033))
private val OLED = dark(Color.Black, Color(0xFF0A0A0C), Color(0xFF101014), Color(0xFFFF0033))
private val SUNSET = dark(Color(0xFF0F0705), Color(0xFF1D0F0A), Color(0xFF200F0B), Color(0xFFFF6B35))
private val LIGHT = lightColorScheme(
    primary = Color(0xFFD4002B),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFFFDADB),
    secondaryContainer = Color(0xFFFFDADB),
    background = Color(0xFFF4F4F7),
    onBackground = Color(0xFF111114),
    surface = Color(0xFFF4F4F7),
    onSurface = Color(0xFF111114),
    surfaceVariant = Color.White,
    onSurfaceVariant = Color(0xFF4A4A55),
    surfaceContainer = Color.White,
    surfaceContainerLow = Color.White,
    surfaceContainerHigh = Color.White,
)

@Composable
fun YiTheme(theme: String, content: @Composable () -> Unit) {
    val colors = when (theme) {
        "light" -> LIGHT
        "dark" -> DARK
        "oled" -> OLED
        "sunset" -> SUNSET
        else -> if (isSystemInDarkTheme()) DARK else LIGHT
    }
    MaterialTheme(colorScheme = colors, content = content)
}
