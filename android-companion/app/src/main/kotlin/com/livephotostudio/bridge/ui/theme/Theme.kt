package com.livephotostudio.bridge.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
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
import androidx.compose.ui.unit.sp

/** Native Material 3 semantic palette derived from dynamic color (Android 12+) or darkroom fallback. */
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
    /** Subtle tonal button and track fills. */
    val fill: Color,
    val segment: Color,
    val switchOff: Color,
    val separator: Color,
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
    fill = surfaceContainerHighest,
    segment = secondaryContainer,
    switchOff = outlineVariant,
    separator = outlineVariant.copy(alpha = 0.65f),
)

private val LocalPalette = staticCompositionLocalOf { FallbackLightScheme.toPalette(false) }

/** Material 3 typography scale mapped cleanly for media tools. */
object Type {
    private fun style(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) =
        TextStyle(fontSize = size.sp, lineHeight = line.sp, fontWeight = weight)

    val largeTitle = style(28, 36, FontWeight.SemiBold)
    val title2 = style(22, 28, FontWeight.SemiBold)
    val title3 = style(18, 24, FontWeight.SemiBold)
    val headline = style(16, 22, FontWeight.SemiBold)
    val body = style(15, 22)
    val subheadline = style(14, 20)
    val footnote = style(13, 18)
    val caption = style(12, 16)
    val caption2 = style(11, 14)
}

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
    val palette = scheme.toPalette(darkTheme)
    MaterialTheme(
        colorScheme = scheme,
        typography = Typography(
            headlineMedium = Type.largeTitle,
            headlineSmall = Type.title2,
            titleLarge = Type.title3,
            titleMedium = Type.headline,
            bodyLarge = Type.body,
            bodyMedium = Type.subheadline,
            bodySmall = Type.caption,
            labelLarge = Type.subheadline.weight(FontWeight.SemiBold),
            labelMedium = Type.caption.weight(FontWeight.Medium),
            labelSmall = Type.caption2.weight(FontWeight.Medium),
        ),
    ) {
        CompositionLocalProvider(
            LocalPalette provides palette,
            LocalContentColor provides palette.label,
            LocalTextStyle provides Type.body,
            content = content,
        )
    }
}
