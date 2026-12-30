package com.livephotostudio.bridge.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight

/** The roles of the Material 3 scheme by the names this app uses, and the colours of the verdicts. Derived from dynamic color (Android 12+) or darkroom fallback. */
@Immutable
data class Palette(
    val page: Color,
    val card: Color,
    /** Tonal wells inside a card. */
    val well: Color,
    val label: Color,
    val secondary: Color,
    val accent: Color,
    val green: Color,
    val yellow: Color,
    val orange: Color,
    val red: Color,
)

private val FallbackLightScheme = lightColorScheme(
    primary = Color(0xFF1565C0),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFD6E4FF),
    onPrimaryContainer = Color(0xFF001C3B),
    secondary = Color(0xFF535F70),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFD7E3F7),
    onSecondaryContainer = Color(0xFF101C2B),
    surface = Color(0xFFF8F9FC),
    onSurface = Color(0xFF191C20),
    surfaceVariant = Color(0xFFE0E2EC),
    onSurfaceVariant = Color(0xFF43474E),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFF2F3F8),
    surfaceContainer = Color(0xFFECEEF4),
    surfaceContainerHigh = Color(0xFFE6E8EE),
    surfaceContainerHighest = Color(0xFFE0E2E9),
    outline = Color(0xFF74777F),
    outlineVariant = Color(0xFFC4C6CF),
    error = Color(0xFFBA1A1A),
    onError = Color.White,
)

private val FallbackDarkScheme = darkColorScheme(
    primary = Color(0xFF8AB4F8),
    onPrimary = Color(0xFF002F65),
    primaryContainer = Color(0xFF00458F),
    onPrimaryContainer = Color(0xFFD6E4FF),
    secondary = Color(0xFFBBC7DB),
    onSecondary = Color(0xFF253140),
    secondaryContainer = Color(0xFF3B4858),
    onSecondaryContainer = Color(0xFFD7E3F7),
    surface = Color(0xFF111318),
    onSurface = Color(0xFFE2E2E9),
    surfaceVariant = Color(0xFF43474E),
    onSurfaceVariant = Color(0xFFC4C6CF),
    surfaceContainerLowest = Color(0xFF0C0E13),
    surfaceContainerLow = Color(0xFF191C20),
    surfaceContainer = Color(0xFF1D2025),
    surfaceContainerHigh = Color(0xFF282A2F),
    surfaceContainerHighest = Color(0xFF33353A),
    outline = Color(0xFF8E9099),
    outlineVariant = Color(0xFF43474E),
    error = Color(0xFFFFB4AB),
    onError = Color(0xFF690005),
)

private fun ColorScheme.toPalette(darkTheme: Boolean): Palette = Palette(
    page = surface,
    card = surfaceContainerLow,
    well = surfaceContainerHigh,
    label = onSurface,
    secondary = onSurfaceVariant,
    accent = primary,
    green = if (darkTheme) Color(0xFF5AD97C) else Color(0xFF1E8E3E),
    yellow = if (darkTheme) Color(0xFFFFD54F) else Color(0xFFD99B00),
    orange = if (darkTheme) Color(0xFFFFA726) else Color(0xFFE37400),
    red = error,
)

private val LocalPalette = staticCompositionLocalOf { FallbackLightScheme.toPalette(false) }

fun TextStyle.weight(weight: FontWeight) = copy(fontWeight = weight)

/** Tabular digits so timecodes never jitter horizontally while scrubbing. */
fun TextStyle.digits() = copy(fontFeatureSettings = "tnum")

object App {
    val colors: Palette
        @Composable get() = LocalPalette.current
}

@Composable
fun LivePhotoBridgeTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val scheme = when {
        dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> {
            if (darkTheme) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        }
        darkTheme -> FallbackDarkScheme
        else -> FallbackLightScheme
    }
    MaterialTheme(colorScheme = scheme) {
        CompositionLocalProvider(LocalPalette provides scheme.toPalette(darkTheme), LocalContentColor provides scheme.onSurface, content = content)
    }
}
