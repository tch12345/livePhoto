package com.livephotostudio.bridge.ui.theme

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext

private val LightColors = lightColorScheme(
    primary = Color(0xFF007AFF),
    onPrimary = Color.White,
    primaryContainer = Color(0xFFDCEEFF),
    onPrimaryContainer = Color(0xFF002B5C),
    secondary = Color(0xFF1F9D55),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFD8F5E3),
    onSecondaryContainer = Color(0xFF063A1D),
    background = Color(0xFFF3F5F9),
    onBackground = Color(0xFF0F172A),
    surface = Color.White,
    onSurface = Color(0xFF0F172A),
    surfaceVariant = Color(0xFFE7ECF3),
    onSurfaceVariant = Color(0xFF475569),
    error = Color(0xFFD93025),
    onError = Color.White,
)

private val DarkColors = darkColorScheme(
    primary = Color(0xFF4DA3FF),
    onPrimary = Color(0xFF00254D),
    primaryContainer = Color(0xFF00438A),
    onPrimaryContainer = Color(0xFFD6EAFF),
    secondary = Color(0xFF4CD97B),
    onSecondary = Color(0xFF003819),
    secondaryContainer = Color(0xFF0A5229),
    onSecondaryContainer = Color(0xFFC8F7D6),
    background = Color(0xFF0C0E12),
    onBackground = Color(0xFFF1F5F9),
    surface = Color(0xFF161B22),
    onSurface = Color(0xFFF1F5F9),
    surfaceVariant = Color(0xFF232A35),
    onSurfaceVariant = Color(0xFF94A3B8),
    error = Color(0xFFFF6B6B),
    onError = Color(0xFF490000),
)

@Composable
fun LivePhotoBridgeTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val colorScheme = when {
        dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> {
            if (darkTheme) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        }
        darkTheme -> DarkColors
        else -> LightColors
    }

    MaterialTheme(
        colorScheme = colorScheme,
        content = content,
    )
}
