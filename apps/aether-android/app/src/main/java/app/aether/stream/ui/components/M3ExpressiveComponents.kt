package app.aether.stream.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.aether.stream.ui.state.AndroidMainTab
import app.aether.stream.ui.theme.AetherColors
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

val M3ExpressiveSpring = spring<Float>(
    stiffness = 430f,
    dampingRatio = 0.72f
)

fun m3GroupedItemShape(index: Int, total: Int): RoundedCornerShape {
    if (total <= 1) return RoundedCornerShape(24.dp)
    return when (index) {
        0 -> RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp, bottomStart = 8.dp, bottomEnd = 8.dp)
        total - 1 -> RoundedCornerShape(topStart = 8.dp, topEnd = 8.dp, bottomStart = 24.dp, bottomEnd = 24.dp)
        else -> RoundedCornerShape(8.dp)
    }
}

@Composable
fun AetherBrandMark(size: Dp = 28.dp, modifier: Modifier = Modifier) {
    Canvas(modifier = modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        drawRoundRect(
            color = Color(0xFF171A22),
            cornerRadius = CornerRadius(w * 0.27f, h * 0.27f)
        )
        drawRoundRect(
            color = Color.White.copy(alpha = 0.12f),
            cornerRadius = CornerRadius(w * 0.27f, h * 0.27f),
            style = Stroke(width = w * 0.045f)
        )
        val aPath = Path().apply {
            moveTo(w * 0.50f, h * 0.24f)
            lineTo(w * 0.73f, h * 0.71f)
            lineTo(w * 0.60f, h * 0.71f)
            lineTo(w * 0.50f, h * 0.49f)
            lineTo(w * 0.40f, h * 0.71f)
            lineTo(w * 0.27f, h * 0.71f)
            close()
        }
        drawPath(aPath, color = Color(0xFFECEEF2))
        drawCircle(
            color = Color(0xFF6B8AFF),
            radius = w * 0.064f,
            center = Offset(w * 0.50f, h * 0.67f)
        )
    }
}

/** Material 3 Expressive Switch with dynamic thumb sizing & embedded checkmark */
@Composable
fun M3ExpressiveSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true
) {
    val trackColor by animateColorAsState(
        targetValue = if (checked) AetherColors.Primary else AetherColors.SwitchOffTrack,
        label = "switch_track"
    )
    val borderColor by animateColorAsState(
        targetValue = if (checked) AetherColors.Primary else AetherColors.SwitchOffBorder,
        label = "switch_border"
    )
    val thumbSize by animateDpAsState(
        targetValue = if (checked) 22.dp else 16.dp,
        animationSpec = spring(stiffness = Spring.StiffnessMedium, dampingRatio = 0.65f),
        label = "switch_thumb_size"
    )
    val thumbOffset by animateDpAsState(
        targetValue = if (checked) 22.dp else 2.dp,
        animationSpec = spring(stiffness = 500f, dampingRatio = 0.68f),
        label = "switch_thumb_offset"
    )

    Box(
        modifier = modifier
            .size(width = 52.dp, height = 30.dp)
            .clip(CircleShape)
            .background(trackColor)
            .border(2.dp, borderColor, CircleShape)
            .clickable(
                enabled = enabled,
                role = Role.Switch,
                interactionSource = remember { MutableInteractionSource() },
                indication = null
            ) { onCheckedChange(!checked) }
            .padding(horizontal = 3.dp),
        contentAlignment = Alignment.CenterStart
    ) {
        Box(
            modifier = Modifier
                .offset(x = thumbOffset)
                .size(thumbSize)
                .clip(CircleShape)
                .background(if (checked) AetherColors.SwitchOnThumb else Color(0xFF9097AD)),
            contentAlignment = Alignment.Center
        ) {
            if (checked) {
                Icon(
                    imageVector = Icons.Rounded.Check,
                    contentDescription = null,
                    tint = Color(0xFFDDE3FF),
                    modifier = Modifier.size(14.dp)
                )
            }
        }
    }
}

data class M3ConnectedOption<T>(
    val value: T,
    val label: String,
    val icon: ImageVector? = null,
    val iconOnly: Boolean = false,
    val trailingIcon: ImageVector? = null,
    val trailingContentDescription: String? = null,
    val trailingAction: (() -> Unit)? = null
)

/**
 * Material 3 Expressive Connected Button Group:
 * Outer pill caps, tight inner 8dp radii, active segment morphs to full pill (#2E438B).
 */
@Composable
fun <T> M3ConnectedButtonGroup(
    options: List<M3ConnectedOption<T>>,
    selected: T,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
    showCheckIcon: Boolean = true
) {
    Row(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        options.forEachIndexed { index, opt ->
            val active = opt.value == selected
            val isFirst = index == 0
            val isLast = index == options.lastIndex

            val startRadius by animateDpAsState(
                targetValue = if (active || isFirst) 21.dp else 8.dp,
                animationSpec = spring(stiffness = 430f, dampingRatio = 0.72f),
                label = "conn_start_$index"
            )
            val endRadius by animateDpAsState(
                targetValue = if (active || isLast) 21.dp else 8.dp,
                animationSpec = spring(stiffness = 430f, dampingRatio = 0.72f),
                label = "conn_end_$index"
            )
            val bgColor by animateColorAsState(
                targetValue = if (active) AetherColors.SecondaryContainer else AetherColors.ConnectedInactive,
                label = "conn_bg_$index"
            )
            val fgColor by animateColorAsState(
                targetValue = if (active) AetherColors.OnSecondaryContainer else Color(0xFFA2A8BC),
                label = "conn_fg_$index"
            )

            val shape = RoundedCornerShape(
                topStart = startRadius,
                bottomStart = startRadius,
                topEnd = endRadius,
                bottomEnd = endRadius
            )

            val itemModifier = if (opt.iconOnly) {
                Modifier
                    .width(44.dp)
                    .height(42.dp)
            } else {
                Modifier
                    .weight(1f)
                    .defaultMinSize(minHeight = 42.dp)
            }

            Box(
                modifier = itemModifier
                    .clip(shape)
                    .background(bgColor)
                    .clickable(role = Role.RadioButton) { onSelect(opt.value) }
                    .padding(horizontal = if (opt.iconOnly) 0.dp else 8.dp),
                contentAlignment = Alignment.Center
            ) {
                if (opt.iconOnly && opt.icon != null) {
                    Icon(
                        imageVector = opt.icon,
                        contentDescription = opt.label,
                        tint = fgColor,
                        modifier = Modifier.size(18.dp)
                    )
                } else {
                    val hasTrailing = opt.trailingIcon != null && opt.trailingAction != null
                    Row(
                        modifier = if (hasTrailing) Modifier.padding(horizontal = 26.dp) else Modifier,
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center
                    ) {
                        if (showCheckIcon && active) {
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                tint = fgColor,
                                modifier = Modifier.size(14.dp)
                            )
                            Spacer(Modifier.width(3.dp))
                        }
                        Text(
                            text = opt.label,
                            color = fgColor,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                    if (hasTrailing) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.CenterEnd)
                                .size(26.dp)
                                .clip(CircleShape)
                                .background(fgColor.copy(alpha = if (active) 0.18f else 0.12f))
                                .clickable(onClick = opt.trailingAction!!),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(
                                imageVector = opt.trailingIcon!!,
                                contentDescription = opt.trailingContentDescription,
                                tint = fgColor,
                                modifier = Modifier.size(14.dp)
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Material 3 Expressive Large Toggle Button:
 * OFF = full pill (#1F2433), ON = squircle 18dp (#B7C4FF).
 */
@Composable
fun M3LargeToggleButton(
    checked: Boolean,
    label: String,
    icon: ImageVector,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    trailingIcon: ImageVector? = null,
    trailingContentDescription: String? = null,
    trailingAction: (() -> Unit)? = null
) {
    val cornerRadius by animateDpAsState(
        targetValue = if (checked) 18.dp else 28.dp,
        animationSpec = spring(stiffness = 430f, dampingRatio = 0.72f),
        label = "large_toggle_radius"
    )
    val bgColor by animateColorAsState(
        targetValue = if (checked) AetherColors.Primary else Color(0xFF1F2433),
        label = "large_toggle_bg"
    )
    val fgColor by animateColorAsState(
        targetValue = if (checked) AetherColors.OnPrimary else Color(0xFFD4DBEE),
        label = "large_toggle_fg"
    )

    Surface(
        onClick = onClick,
        modifier = modifier.defaultMinSize(minHeight = 54.dp),
        shape = RoundedCornerShape(cornerRadius),
        color = bgColor,
        border = if (checked) null else BorderStroke(1.dp, Color.White.copy(alpha = 0.06f))
    ) {
        val hasTrailing = trailingIcon != null && trailingAction != null
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = if (hasTrailing) 10.dp else 12.dp, vertical = 12.dp),
            contentAlignment = Alignment.Center
        ) {
            Row(
                modifier = if (hasTrailing) Modifier.padding(end = 28.dp) else Modifier,
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = fgColor,
                    modifier = Modifier.size(19.dp)
                )
                Spacer(Modifier.width(7.dp))
                Text(
                    text = label,
                    color = fgColor,
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }
            if (hasTrailing) {
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .size(26.dp)
                        .clip(CircleShape)
                        .background(fgColor.copy(alpha = if (checked) 0.16f else 0.12f))
                        .clickable(onClick = trailingAction!!),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(
                        imageVector = trailingIcon!!,
                        contentDescription = trailingContentDescription,
                        tint = fgColor,
                        modifier = Modifier.size(14.dp)
                    )
                }
            }
        }
    }
}

/** Material 3 Expressive Detached Floating Capsule Dock (3 tabs) */
@Composable
fun M3FloatingNavigationBar(
    activeTab: AndroidMainTab,
    onSelectTab: (AndroidMainTab) -> Unit,
    modifier: Modifier = Modifier
) {
    val items = listOf(
        Triple(AndroidMainTab.HOME, "Trang chủ", Icons.Rounded.Home),
        Triple(AndroidMainTab.SETTINGS, "Cài đặt", Icons.Rounded.Tune),
        Triple(AndroidMainTab.ACCOUNT, "Tài khoản", Icons.Rounded.Person)
    )

    Surface(
        modifier = modifier,
        shape = CircleShape,
        color = AetherColors.SurfaceContainerHigh.copy(alpha = 0.94f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.09f)),
        shadowElevation = 14.dp
    ) {
        Row(
            modifier = Modifier.padding(6.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            items.forEach { (tab, label, icon) ->
                val active = activeTab == tab
                val bg by animateColorAsState(
                    targetValue = if (active) AetherColors.Primary else Color.Transparent,
                    animationSpec = spring(stiffness = 430f, dampingRatio = 0.78f),
                    label = "dock_bg_${tab.name}"
                )
                val fg by animateColorAsState(
                    targetValue = if (active) AetherColors.OnPrimary else Color(0xFFA4ACC4),
                    label = "dock_fg_${tab.name}"
                )

                Row(
                    modifier = Modifier
                        .defaultMinSize(minHeight = 46.dp)
                        .clip(CircleShape)
                        .background(bg)
                        .clickable { onSelectTab(tab) }
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Icon(
                        imageVector = icon,
                        contentDescription = label,
                        tint = fg,
                        modifier = Modifier.size(18.dp)
                    )
                    Text(
                        text = label,
                        color = fg,
                        fontSize = 12.sp,
                        fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                        maxLines = 1
                    )
                }
            }
        }
    }
}

/** Material 3 Expressive Contained Shape-Morphing Loading Indicator */
@Composable
fun M3ExpressiveLoadingIndicator(
    size: Dp = 64.dp,
    modifier: Modifier = Modifier
) {
    val infinite = rememberInfiniteTransition(label = "m3e_loader")
    val angle by infinite.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 3600, easing = LinearEasing),
            repeatMode = RepeatMode.Restart
        ),
        label = "m3e_loader_angle"
    )
    val morph by infinite.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1240, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse
        ),
        label = "m3e_loader_morph"
    )

    Box(
        modifier = modifier
            .size(size)
            .clip(CircleShape)
            .background(Color(0xFF26356A)),
        contentAlignment = Alignment.Center
    ) {
        Canvas(
            modifier = Modifier
                .size(size * 0.62f)
                .rotate(angle)
        ) {
            val cx = this.size.width / 2f
            val cy = this.size.height / 2f
            val baseR = this.size.minDimension * 0.38f
            val lobes = 6
            val amp = baseR * (0.14f + 0.14f * morph)
            val path = Path()
            val steps = 72
            for (i in 0..steps) {
                val theta = (i.toFloat() / steps) * (2.0 * PI)
                val r = baseR + amp * cos(lobes * theta).toFloat()
                val x = cx + r * cos(theta).toFloat()
                val y = cy + r * sin(theta).toFloat()
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            path.close()
            drawPath(path, color = Color(0xFFC5D1FF))
        }
    }
}

/** Material 3 Expressive Wavy Linear Progress Indicator */
@Composable
fun M3WavyLinearProgress(
    progress: Float,
    modifier: Modifier = Modifier
) {
    val clamped by animateFloatAsState(
        targetValue = progress.coerceIn(0.06f, 1f),
        animationSpec = tween(durationMillis = 420),
        label = "wavy_progress"
    )
    val infinite = rememberInfiniteTransition(label = "wavy_drift")
    val phase by infinite.animateFloat(
        initialValue = 0f,
        targetValue = (2.0 * PI).toFloat(),
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 850, easing = LinearEasing),
            repeatMode = RepeatMode.Restart
        ),
        label = "wavy_phase"
    )

    Canvas(
        modifier = modifier
            .width(220.dp)
            .height(14.dp)
    ) {
        val midY = size.height / 2f
        val activeW = size.width * clamped
        val wavelength = 24.dp.toPx()
        val amp = 3.dp.toPx()

        // Inactive flat track
        val trackStart = (activeW + 6.dp.toPx()).coerceAtMost(size.width - 4.dp.toPx())
        if (trackStart < size.width - 4.dp.toPx()) {
            drawLine(
                color = Color(0xFF2E354B),
                start = Offset(trackStart, midY),
                end = Offset(size.width - 2.dp.toPx(), midY),
                strokeWidth = 3.5.dp.toPx(),
                cap = StrokeCap.Round
            )
            drawCircle(
                color = AetherColors.Primary,
                radius = 2.dp.toPx(),
                center = Offset(size.width - 2.dp.toPx(), midY)
            )
        }

        // Active animated sine wave
        val path = Path()
        var x = 0f
        val step = 2.dp.toPx()
        while (x <= activeW) {
            val y = midY + sin((x / wavelength) * 2.0 * PI + phase).toFloat() * amp
            if (x == 0f) path.moveTo(x, y) else path.lineTo(x, y)
            x += step
        }
        drawPath(
            path = path,
            color = AetherColors.Primary,
            style = Stroke(width = 3.5.dp.toPx(), cap = StrokeCap.Round)
        )
    }
}
