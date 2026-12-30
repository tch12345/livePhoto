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
    primary = Color(0xFF0066FF),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFDCEAFF),
    onPrimaryContainer = Color(0xFF001D4A),
    secondary = Color(0xFF525866),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFE4E8F0),
    onSecondaryContainer = Color(0xFF111827),
    surface = Color(0xFFF5F6F8),
    onSurface = Color(0xFF111318),
    surfaceVariant = Color(0xFFE5E7EB),
    onSurfaceVariant = Color(0xFF525866),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFFFFFFF),
    surfaceContainer = Color(0xFFF0F2F5),
    surfaceContainerHigh = Color(0xFFE6E9EF),
    surfaceContainerHighest = Color(0xFFDCE0E8),
    outline = Color(0xFF8C92A0),
    outlineVariant = Color(0xFFD5D9E2),
    error = Color(0xFFDC2626),
    onError = Color.White,
)

private val FallbackDarkScheme = darkColorScheme(
    primary = Color(0xFF3B82F6),
    onPrimary = Color.White,
    primaryContainer = Color(0xFF1D3557),
    onPrimaryContainer = Color(0xFFDBEAFE),
    secondary = Color(0xFFA0A7B4),
    onSecondary = Color(0xFF14161B),
    secondaryContainer = Color(0xFF262A34),
    onSecondaryContainer = Color(0xFFF1F5F9),
    surface = Color(0xFF0B0C0F),
    onSurface = Color(0xFFF3F5F8),
    surfaceVariant = Color(0xFF242830),
    onSurfaceVariant = Color(0xFF9CA3AF),
    surfaceContainerLowest = Color(0xFF07080A),
    surfaceContainerLow = Color(0xFF14161B),
    surfaceContainer = Color(0xFF1B1E24),
    surfaceContainerHigh = Color(0xFF242830),
    surfaceContainerHighest = Color(0xFF2F343F),
    outline = Color(0xFF6B7280),
    outlineVariant = Color(0xFF2E333E),
    error = Color(0xFFF87171),
    onError = Color(0xFF450A0A),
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
    dynamicColor: Boolean = false,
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
