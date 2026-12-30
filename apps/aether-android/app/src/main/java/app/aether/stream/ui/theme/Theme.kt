package app.aether.stream.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable

private val AetherDarkScheme = darkColorScheme(
    primary = AetherColors.Primary,
    onPrimary = AetherColors.OnPrimary,
    primaryContainer = AetherColors.SecondaryContainer,
    onPrimaryContainer = AetherColors.OnSecondaryContainer,
    secondary = AetherColors.Primary,
    onSecondary = AetherColors.OnPrimary,
    secondaryContainer = AetherColors.SecondaryContainer,
    onSecondaryContainer = AetherColors.OnSecondaryContainer,
    tertiary = AetherColors.Success,
    background = AetherColors.Background,
    onBackground = AetherColors.TextPrimary,
    surface = AetherColors.SurfaceContainer,
    onSurface = AetherColors.TextPrimary,
    surfaceVariant = AetherColors.SurfaceContainerHigh,
    onSurfaceVariant = AetherColors.TextSecondary,
    outline = AetherColors.Border,
    outlineVariant = AetherColors.BorderStrong,
    error = AetherColors.Error,
    onError = AetherColors.ErrorContainer,
    errorContainer = AetherColors.ErrorContainer,
    onErrorContainer = AetherColors.Error
)

@Composable
fun AetherTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = AetherDarkScheme,
        typography = AetherTypography,
        content = content
    )
}
