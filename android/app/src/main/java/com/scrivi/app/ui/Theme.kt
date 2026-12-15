package com.scrivi.app.ui

import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.TextFieldColors
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

@Immutable
data class ScriviPalette(
    val background: Color,
    val surface: Color,
    val input: Color,
    val button: Color,
    val overlay: Color,
    val foreground: Color,
    val muted: Color,
    val primary: Color,
    val onPrimary: Color,
    val border: Color,
    val light: Boolean,
)

@Immutable
data class PriorityHighlightColors(
    val fill: Color,
    val border: Color,
    val icon: Color,
)

private val PASTEL = ScriviPalette(
    background = Color(29, 29, 38),
    surface = Color(42, 41, 54),
    input = Color(53, 51, 67),
    button = Color(63, 60, 77),
    overlay = Color(39, 38, 51),
    foreground = Color(241, 237, 246),
    muted = Color(173, 166, 188),
    primary = Color(186, 171, 218),
    onPrimary = Color(29, 25, 38),
    border = Color(83, 77, 98),
    light = false,
)

private val OCEAN = ScriviPalette(
    background = Color(24, 31, 39),
    surface = Color(34, 46, 57),
    input = Color(44, 58, 70),
    button = Color(53, 68, 80),
    overlay = Color(31, 42, 52),
    foreground = Color(232, 241, 245),
    muted = Color(163, 183, 192),
    primary = Color(151, 199, 215),
    onPrimary = Color(22, 36, 41),
    border = Color(71, 94, 105),
    light = false,
)

private val SAGE = ScriviPalette(
    background = Color(27, 33, 30),
    surface = Color(39, 49, 43),
    input = Color(49, 61, 54),
    button = Color(58, 72, 63),
    overlay = Color(36, 46, 40),
    foreground = Color(235, 242, 235),
    muted = Color(170, 187, 172),
    primary = Color(170, 203, 174),
    onPrimary = Color(25, 37, 27),
    border = Color(77, 100, 82),
    light = false,
)

private val ROSE = ScriviPalette(
    background = Color(36, 28, 33),
    surface = Color(51, 39, 46),
    input = Color(64, 49, 57),
    button = Color(76, 58, 67),
    overlay = Color(48, 36, 43),
    foreground = Color(246, 235, 240),
    muted = Color(192, 170, 180),
    primary = Color(220, 170, 190),
    onPrimary = Color(40, 24, 31),
    border = Color(102, 77, 89),
    light = false,
)

private val LIGHT = ScriviPalette(
    background = Color(247, 245, 249),
    surface = Color(235, 231, 240),
    input = Color(255, 253, 255),
    button = Color(225, 219, 234),
    overlay = Color(250, 248, 252),
    foreground = Color(44, 38, 52),
    muted = Color(103, 95, 112),
    primary = Color(111, 84, 146),
    onPrimary = Color(255, 255, 255),
    border = Color(181, 171, 191),
    light = true,
)

fun scriviPalette(name: String): ScriviPalette = when (name) {
    "Ocean" -> OCEAN
    "Sage" -> SAGE
    "Rose" -> ROSE
    "Light" -> LIGHT
    else -> PASTEL
}

fun categoryCardColor(colorName: String, appTheme: String): Color {
    val p = scriviPalette(appTheme)
    if (colorName.isEmpty()) return p.surface
    return if (p.light) {
        when (colorName) {
            "Lavender" -> Color(231, 222, 241)
            "Ocean" -> Color(216, 234, 239)
            "Sage" -> Color(222, 236, 221)
            "Rose" -> Color(242, 222, 231)
            "Amber" -> Color(242, 232, 213)
            else -> p.surface
        }
    } else {
        when (colorName) {
            "Lavender" -> Color(61, 52, 74)
            "Ocean" -> Color(36, 61, 70)
            "Sage" -> Color(45, 64, 51)
            "Rose" -> Color(72, 48, 60)
            "Amber" -> Color(71, 60, 42)
            else -> p.surface
        }
    }
}

private val PRIORITY_HIGHLIGHT_LIGHT = PriorityHighlightColors(
    fill = Color(248, 206, 206),
    border = Color(229, 152, 155),
    icon = Color(198, 78, 86),
)

private val PRIORITY_HIGHLIGHT_DARK = PriorityHighlightColors(
    fill = Color(132, 66, 70),
    border = Color(196, 118, 122),
    icon = Color(244, 154, 158),
)

fun priorityHighlightColors(appTheme: String): PriorityHighlightColors {
    return if (scriviPalette(appTheme).light) PRIORITY_HIGHLIGHT_LIGHT else PRIORITY_HIGHLIGHT_DARK
}

fun scriviColorScheme(palette: ScriviPalette): ColorScheme = if (palette.light) {
    lightColorScheme(
        primary = palette.primary,
        onPrimary = palette.onPrimary,
        secondary = palette.primary,
        onSecondary = palette.onPrimary,
        background = palette.background,
        onBackground = palette.foreground,
        surface = palette.surface,
        onSurface = palette.foreground,
        surfaceVariant = palette.input,
        onSurfaceVariant = palette.muted,
        surfaceContainerLowest = palette.background,
        surfaceContainerLow = palette.surface,
        surfaceContainer = palette.overlay,
        surfaceContainerHigh = palette.overlay,
        surfaceContainerHighest = palette.button,
        outline = palette.border,
        outlineVariant = palette.border,
    )
} else {
    darkColorScheme(
        primary = palette.primary,
        onPrimary = palette.onPrimary,
        secondary = palette.primary,
        onSecondary = palette.onPrimary,
        background = palette.background,
        onBackground = palette.foreground,
        surface = palette.surface,
        onSurface = palette.foreground,
        surfaceVariant = palette.input,
        onSurfaceVariant = palette.muted,
        surfaceContainerLowest = palette.background,
        surfaceContainerLow = palette.surface,
        surfaceContainer = palette.overlay,
        surfaceContainerHigh = palette.overlay,
        surfaceContainerHighest = palette.button,
        outline = palette.border,
        outlineVariant = palette.border,
    )
}

@Composable
fun ScriviTheme(
    themeName: String,
    content: @Composable () -> Unit,
) {
    val palette = scriviPalette(themeName)
    val selectionColors = TextSelectionColors(
        handleColor = palette.primary,
        backgroundColor = palette.primary.copy(alpha = 0.35f),
    )
    MaterialTheme(colorScheme = scriviColorScheme(palette)) {
        CompositionLocalProvider(LocalTextSelectionColors provides selectionColors) {
            content()
        }
    }
}

@Composable
fun scriviOutlinedTextFieldColors(palette: ScriviPalette): TextFieldColors {
    val selectionColors = TextSelectionColors(
        handleColor = palette.primary,
        backgroundColor = palette.primary.copy(alpha = 0.35f),
    )
    return OutlinedTextFieldDefaults.colors(
        focusedTextColor = palette.foreground,
        unfocusedTextColor = palette.foreground,
        disabledTextColor = palette.muted,
        cursorColor = palette.primary,
        focusedContainerColor = palette.input,
        unfocusedContainerColor = palette.input,
        disabledContainerColor = palette.input,
        focusedBorderColor = palette.primary,
        unfocusedBorderColor = palette.border,
        disabledBorderColor = palette.border,
        focusedPlaceholderColor = palette.muted,
        unfocusedPlaceholderColor = palette.muted,
        focusedLabelColor = palette.primary,
        unfocusedLabelColor = palette.muted,
        selectionColors = selectionColors,
    )
}
