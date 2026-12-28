package com.livephotostudio.bridge.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

/** The system colours of iOS 26 and later, measured in pictures of the iPhone app. */
@Immutable
data class Palette(
    val page: Color,
    val card: Color,
    /** Wells inside a card. */
    val well: Color,
    val label: Color,
    val secondary: Color,
    val accent: Color,
    val green: Color,
    val yellow: Color,
    val orange: Color,
    val red: Color,
    /** Grey buttons and tracks. */
    val fill: Color,
    val segment: Color,
    val switchOff: Color,
    val separator: Color,
)

private val LightPalette = Palette(
    page = Color(0xFFF2F2F7),
    card = Color.White,
    well = Color(0xFFF2F2F7),
    label = Color.Black,
    secondary = Color(0x993C3C43),
    accent = Color(0xFF0088FF),
    green = Color(0xFF34C759),
    yellow = Color(0xFFFFCC00),
    orange = Color(0xFFFF8D28),
    red = Color(0xFFFF383C),
    fill = Color(0x1F767680),
    segment = Color.White,
    switchOff = Color(0x29787880),
    separator = Color(0x4A3C3C43),
)

private val DarkPalette = Palette(
    page = Color.Black,
    card = Color(0xFF1C1C1E),
    well = Color(0xFF2C2C2E),
    label = Color.White,
    secondary = Color(0x99EBEBF5),
    accent = Color(0xFF0091FF),
    green = Color(0xFF30D158),
    yellow = Color(0xFFFFD600),
    orange = Color(0xFFFF9230),
    red = Color(0xFFFF4245),
    fill = Color(0x3D767680),
    segment = Color(0xFF636366),
    switchOff = Color(0x52787880),
    separator = Color(0x99545458),
)

private val LocalPalette = staticCompositionLocalOf { LightPalette }

/** iOS text styles by their iOS names. */
object Type {
    private fun style(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) =
        TextStyle(fontSize = size.sp, lineHeight = line.sp, fontWeight = weight)

    val largeTitle = style(34, 41, FontWeight.Bold)
    val title2 = style(22, 28, FontWeight.Bold)
    val title3 = style(20, 25, FontWeight.Bold)
    val headline = style(17, 22, FontWeight.SemiBold)
    val body = style(17, 22)
    val subheadline = style(15, 20)
    val footnote = style(13, 18)
    val caption = style(12, 16)
    val caption2 = style(11, 13)
}

fun TextStyle.weight(weight: FontWeight) = copy(fontWeight = weight)

/** Digits of one width, so a changing number does not move. */
fun TextStyle.digits() = copy(fontFeatureSettings = "tnum")

object App {
    val colors: Palette
        @Composable get() = LocalPalette.current
}

@Composable
fun LivePhotoBridgeTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    val palette = if (darkTheme) DarkPalette else LightPalette
    // Every Material role is set, so menus, dialogs and text fields show no other tint.
    val base = if (darkTheme) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = palette.accent,
        onPrimary = Color.White,
        primaryContainer = palette.accent,
        onPrimaryContainer = Color.White,
        inversePrimary = palette.accent,
        secondary = palette.accent,
        onSecondary = Color.White,
        secondaryContainer = palette.well,
        onSecondaryContainer = palette.label,
        tertiary = palette.accent,
        onTertiary = Color.White,
        tertiaryContainer = palette.well,
        onTertiaryContainer = palette.label,
        background = palette.page,
        onBackground = palette.label,
        surface = palette.card,
        onSurface = palette.label,
        surfaceVariant = palette.well,
        onSurfaceVariant = palette.secondary,
        surfaceTint = palette.card,
        inverseSurface = palette.label,
        inverseOnSurface = palette.page,
        error = palette.red,
        onError = Color.White,
        errorContainer = palette.card,
        onErrorContainer = palette.red,
        outline = palette.separator,
        outlineVariant = palette.separator,
        surfaceBright = palette.card,
        surfaceDim = palette.page,
        surfaceContainerLowest = palette.card,
        surfaceContainerLow = palette.card,
        surfaceContainer = palette.card,
        surfaceContainerHigh = palette.card,
        surfaceContainerHighest = palette.well,
    )
    MaterialTheme(
        colorScheme = scheme,
        typography = Typography(
            bodyLarge = Type.body,
            bodyMedium = Type.subheadline,
            bodySmall = Type.caption,
            titleLarge = Type.headline,
            titleMedium = Type.headline,
            headlineSmall = Type.headline,
            labelLarge = Type.subheadline.weight(FontWeight.SemiBold),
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
