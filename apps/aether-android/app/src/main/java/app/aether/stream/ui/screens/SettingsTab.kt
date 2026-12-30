package app.aether.stream.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.aether.stream.HardwareCaps
import app.aether.stream.data.CodecPref
import app.aether.stream.data.NetworkProbeResult
import app.aether.stream.data.QualityPreset
import app.aether.stream.data.StreamConfig
import app.aether.stream.data.StreamScale
import app.aether.stream.data.VddResolution
import app.aether.stream.ui.components.M3ConnectedButtonGroup
import app.aether.stream.ui.components.M3ConnectedOption
import app.aether.stream.ui.components.M3ExpressiveSwitch
import app.aether.stream.ui.components.m3GroupedItemShape
import app.aether.stream.ui.theme.AetherColors
import kotlin.math.roundToInt

@Composable
fun SettingsTab(
    config: StreamConfig,
    hardwareCaps: HardwareCaps,
    isProbingNetwork: Boolean,
    networkProbe: NetworkProbeResult?,
    onUpdate: (StreamConfig) -> Unit,
    onRunNetworkProbe: () -> Unit,
    onApplyRecommendation: () -> Unit
) {
    var advancedOpen by remember { mutableStateOf(config.directIp.isNotBlank()) }
    val chevronRot by animateFloatAsState(
        targetValue = if (advancedOpen) 180f else 0f,
        label = "adv_chevron"
    )

    val supportedCodecs = buildList {
        if (hardwareCaps.hasAv1) add(if (hardwareCaps.supports10Bit) "AV1 10-bit" else "AV1")
        if (hardwareCaps.hasHevc) add(if (hardwareCaps.supports10Bit) "HEVC 10-bit" else "HEVC")
        if (hardwareCaps.hasH264) add("H.264")
    }.ifEmpty { listOf("H.264") }.joinToString(" · ")

    val conf = LocalConfiguration.current
    val density = LocalDensity.current
    val nativeW = with(density) { maxOf(conf.screenWidthDp.dp.roundToPx(), conf.screenHeightDp.dp.roundToPx()) }.coerceAtLeast(1280)
    val nativeH = with(density) { minOf(conf.screenWidthDp.dp.roundToPx(), conf.screenHeightDp.dp.roundToPx()) }.coerceAtLeast(720)
    val (baseW, baseH) = when {
        !config.useVdd -> 2560 to 1440
        config.vddResolution == VddResolution.QHD -> 2560 to 1440
        config.vddResolution == VddResolution.FHD -> 1920 to 1080
        config.vddResolution == VddResolution.HD -> 1280 to 720
        else -> nativeW to nativeH
    }
    val effectiveScale = config.streamScale.percent
    val streamW = (baseW * effectiveScale) / 100
    val streamH = (baseH * effectiveScale) / 100
    val reductionPct = ((1f - (effectiveScale / 100f) * (effectiveScale / 100f)) * 100f).roundToInt()
    val previewScale by animateFloatAsState(
        targetValue = effectiveScale / 100f,
        animationSpec = spring(stiffness = 430f, dampingRatio = 0.72f),
        label = "stream_scale_preview"
    )

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(AetherColors.Background)
            .statusBarsPadding(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 110.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp)
    ) {
        // Header
        item {
            Column(
                modifier = Modifier.padding(horizontal = 4.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp)
            ) {
                Text(
                    text = "Cài đặt",
                    color = AetherColors.TextPrimary,
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-0.4).sp
                )
                Text(
                    text = "Chất lượng hình ảnh, màn hình ảo và cấu hình mạng",
                    color = AetherColors.TextSecondary,
                    fontSize = 12.sp
                )
            }
        }

        // Group 1: Image & Decoder
        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Hình ảnh & Giải mã",
                    color = Color(0xFF9BA3BC),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = 4.dp)
                )

                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    // Quality Preset + Bitrate Slider + Network Quality Probe
                    Surface(
                        shape = m3GroupedItemShape(0, 3),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text(
                                    text = "Chất lượng hình ảnh",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = if (config.qualityPreset == QualityPreset.CUSTOM) {
                                        "${config.customBitrateMbps} Mbps"
                                    } else {
                                        config.qualityPreset.label
                                    },
                                    color = AetherColors.Primary,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Medium
                                )
                            }

                            M3ConnectedButtonGroup(
                                options = listOf(
                                    M3ConnectedOption(
                                        QualityPreset.AUTO,
                                        "Tự động",
                                        icon = Icons.Rounded.AutoAwesome,
                                        iconOnly = true
                                    ),
                                    M3ConnectedOption(QualityPreset.LOW, "Tiết kiệm"),
                                    M3ConnectedOption(QualityPreset.BALANCED, "Cân bằng"),
                                    M3ConnectedOption(QualityPreset.HIGH, "Sắc nét"),
                                    M3ConnectedOption(
                                        QualityPreset.CUSTOM,
                                        "Nâng cao",
                                        icon = Icons.Rounded.Tune,
                                        iconOnly = true
                                    )
                                ),
                                selected = config.qualityPreset,
                                onSelect = { onUpdate(config.copy(qualityPreset = it)) }
                            )

                            Text(
                                text = config.qualityPreset.description,
                                color = AetherColors.TextSecondary,
                                fontSize = 11.5.sp,
                                lineHeight = 16.sp
                            )

                            AnimatedVisibility(visible = config.qualityPreset == QualityPreset.CUSTOM) {
                                Surface(
                                    shape = RoundedCornerShape(16.dp),
                                    color = AetherColors.SurfaceInset,
                                    border = BorderStroke(1.dp, AetherColors.Border)
                                ) {
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 14.dp, vertical = 12.dp),
                                        verticalArrangement = Arrangement.spacedBy(6.dp)
                                    ) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween
                                        ) {
                                            Text(
                                                text = "Băng thông tối đa",
                                                color = Color(0xFFA4ABBC),
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.Medium
                                            )
                                            Text(
                                                text = "${config.customBitrateMbps} Mbps",
                                                color = AetherColors.Primary,
                                                fontSize = 12.sp,
                                                fontFamily = FontFamily.Monospace,
                                                fontWeight = FontWeight.SemiBold
                                            )
                                        }
                                        Slider(
                                            value = config.customBitrateMbps.toFloat(),
                                            onValueChange = {
                                                val snapped = ((it / 5f).roundToInt() * 5).coerceIn(5, 120)
                                                onUpdate(config.copy(customBitrateMbps = snapped))
                                            },
                                            valueRange = 5f..120f,
                                            colors = SliderDefaults.colors(
                                                thumbColor = AetherColors.Primary,
                                                activeTrackColor = AetherColors.Primary,
                                                inactiveTrackColor = Color(0xFF282F44)
                                            )
                                        )
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.SpaceBetween
                                        ) {
                                            Text("5 Mbps", color = AetherColors.TextMuted, fontSize = 10.5.sp, fontFamily = FontFamily.Monospace)
                                            Text("60 Mbps", color = AetherColors.TextMuted, fontSize = 10.5.sp, fontFamily = FontFamily.Monospace)
                                            Text("120 Mbps", color = AetherColors.TextMuted, fontSize = 10.5.sp, fontFamily = FontFamily.Monospace)
                                        }
                                    }
                                }
                            }

                            // Network Quality Measurement & Bitrate Advisor
                            Surface(
                                shape = RoundedCornerShape(16.dp),
                                color = AetherColors.SurfaceInset,
                                border = BorderStroke(1.dp, AetherColors.Border)
                            ) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(12.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp)
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Row(
                                            modifier = Modifier.weight(1f),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Speed,
                                                contentDescription = null,
                                                tint = AetherColors.Primary,
                                                modifier = Modifier.size(18.dp)
                                            )
                                            Column {
                                                Text(
                                                    text = "Đo đường truyền & Gợi ý Mbps",
                                                    color = AetherColors.TextPrimary,
                                                    fontSize = 12.sp,
                                                    fontWeight = FontWeight.SemiBold
                                                )
                                                Text(
                                                    text = "Đo độ trễ và mất gói thực tế",
                                                    color = AetherColors.TextMuted,
                                                    fontSize = 11.sp
                                                )
                                            }
                                        }

                                        Surface(
                                            onClick = onRunNetworkProbe,
                                            enabled = !isProbingNetwork,
                                            shape = CircleShape,
                                            color = AetherColors.SurfaceContainerHighest
                                        ) {
                                            Row(
                                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                                            ) {
                                                if (isProbingNetwork) {
                                                    CircularProgressIndicator(
                                                        modifier = Modifier.size(13.dp),
                                                        strokeWidth = 2.dp,
                                                        color = AetherColors.Primary
                                                    )
                                                    Text("Đang đo…", color = AetherColors.TextPrimary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                                                } else {
                                                    Text("Đo ngay", color = AetherColors.Primary, fontSize = 11.5.sp, fontWeight = FontWeight.Bold)
                                                }
                                            }
                                        }
                                    }

                                    if (networkProbe != null) {
                                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                            Text(
                                                text = "${networkProbe.grade} (${networkProbe.networkType}) · ${networkProbe.rttMs} ms · Dao động ${networkProbe.jitterMs} ms · Gợi ý ${networkProbe.recommendedBitrateMbps} Mbps",
                                                color = AetherColors.Success,
                                                fontSize = 11.5.sp,
                                                fontFamily = FontFamily.Monospace
                                            )
                                            Text(
                                                text = networkProbe.summary,
                                                color = AetherColors.TextSecondary,
                                                fontSize = 11.sp,
                                                lineHeight = 15.sp
                                            )
                                            Surface(
                                                onClick = onApplyRecommendation,
                                                shape = CircleShape,
                                                color = AetherColors.Primary,
                                                modifier = Modifier.fillMaxWidth()
                                            ) {
                                                Row(
                                                    modifier = Modifier.padding(vertical = 9.dp),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.Center
                                                ) {
                                                    Icon(
                                                        imageVector = Icons.Rounded.Check,
                                                        contentDescription = null,
                                                        tint = AetherColors.OnPrimary,
                                                        modifier = Modifier.size(15.dp)
                                                    )
                                                    Spacer(Modifier.width(6.dp))
                                                    Text(
                                                        text = "Áp dụng gợi ý (${networkProbe.recommendedBitrateMbps} Mbps · ${networkProbe.recommendedScale.label})",
                                                        color = AetherColors.OnPrimary,
                                                        fontSize = 12.sp,
                                                        fontWeight = FontWeight.Bold
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // FPS
                    Surface(
                        shape = m3GroupedItemShape(1, 3),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Text(
                                    text = "Tần số quét",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = "${config.fps} FPS",
                                    color = AetherColors.Primary,
                                    fontSize = 12.sp,
                                    fontFamily = FontFamily.Monospace
                                )
                            }
                            M3ConnectedButtonGroup(
                                options = listOf(
                                    M3ConnectedOption(60, "60 FPS"),
                                    M3ConnectedOption(90, "90 FPS"),
                                    M3ConnectedOption(120, "120 FPS")
                                ),
                                selected = config.fps,
                                onSelect = { onUpdate(config.copy(fps = it)) }
                            )
                        }
                    }

                    // Codec + Hardware Decoder summary
                    Surface(
                        shape = m3GroupedItemShape(2, 3),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Text(
                                    text = "Bộ giải mã video",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = "MediaCodec phần cứng",
                                    color = AetherColors.TextSecondary,
                                    fontSize = 11.sp
                                )
                            }
                            M3ConnectedButtonGroup(
                                options = CodecPref.entries.map { M3ConnectedOption(it, it.label) },
                                selected = config.codecPref,
                                onSelect = { onUpdate(config.copy(codecPref = it)) }
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Memory,
                                    contentDescription = null,
                                    tint = AetherColors.Success,
                                    modifier = Modifier.size(14.dp)
                                )
                                Text(
                                    text = "Hỗ trợ trên máy: $supportedCodecs · Độ trễ thấp",
                                    color = Color(0xFF8E96AD),
                                    fontSize = 11.sp
                                )
                            }
                        }
                    }
                }
            }
        }

        // Group 2: Virtual Display & In-Session UI
        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Màn hình ảo & Giao diện phiên",
                    color = Color(0xFF9BA3BC),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = 4.dp)
                )

                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    // VDD
                    Surface(
                        shape = m3GroupedItemShape(0, 4),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = "Màn hình ảo VDD",
                                        color = AetherColors.TextPrimary,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.SemiBold
                                    )
                                    Text(
                                        text = "Tự khớp tỉ lệ điện thoại trên máy Host",
                                        color = AetherColors.TextSecondary,
                                        fontSize = 11.5.sp
                                    )
                                }
                                Spacer(Modifier.width(12.dp))
                                M3ExpressiveSwitch(
                                    checked = config.useVdd,
                                    onCheckedChange = { onUpdate(config.copy(useVdd = it)) }
                                )
                            }

                            AnimatedVisibility(visible = config.useVdd) {
                                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text(
                                        text = "Độ phân giải màn ảo",
                                        color = Color(0xFF9BA3BC),
                                        fontSize = 11.5.sp,
                                        fontWeight = FontWeight.Medium
                                    )
                                    M3ConnectedButtonGroup(
                                        options = VddResolution.entries.map { M3ConnectedOption(it, it.label) },
                                        selected = config.vddResolution,
                                        onSelect = { onUpdate(config.copy(vddResolution = it)) }
                                    )
                                }
                            }
                        }
                    }

                    // Stream Scale
                    Surface(
                        shape = m3GroupedItemShape(1, 4),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = "Tỉ lệ luồng phát",
                                        color = AetherColors.TextPrimary,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.SemiBold
                                    )
                                    Text(
                                        text = "Giữ nguyên không gian Windows, chỉ thu nhỏ khung hình truyền về máy",
                                        color = AetherColors.TextSecondary,
                                        fontSize = 11.5.sp
                                    )
                                }
                                Spacer(Modifier.width(8.dp))
                                Text(
                                    text = config.streamScale.label,
                                    color = AetherColors.Primary,
                                    fontSize = 12.sp,
                                    fontFamily = FontFamily.Monospace
                                )
                            }

                            M3ConnectedButtonGroup(
                                options = StreamScale.entries.map { M3ConnectedOption(it, it.label) },
                                selected = config.streamScale,
                                onSelect = { onUpdate(config.copy(streamScale = it)) }
                            )

                            // Proportional preview
                            Surface(
                                shape = RoundedCornerShape(16.dp),
                                color = AetherColors.SurfaceInset,
                                border = BorderStroke(1.dp, AetherColors.Border)
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 12.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(width = 56.dp, height = 32.dp)
                                            .clip(RoundedCornerShape(6.dp))
                                            .background(AetherColors.SurfaceContainer)
                                            .border(1.dp, Color.White.copy(alpha = 0.16f), RoundedCornerShape(6.dp)),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .fillMaxSize()
                                                .scale(previewScale)
                                                .clip(RoundedCornerShape(4.dp))
                                                .background(AetherColors.Primary.copy(alpha = 0.28f))
                                                .border(1.dp, AetherColors.Primary.copy(alpha = 0.75f), RoundedCornerShape(4.dp))
                                        )
                                    }

                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = "${baseW}×${baseH} → ${streamW}×${streamH}",
                                            color = AetherColors.Primary,
                                            fontSize = 11.5.sp,
                                            fontFamily = FontFamily.Monospace,
                                            fontWeight = FontWeight.SemiBold
                                        )
                                        Text(
                                            text = if (config.streamScale == StreamScale.P100) {
                                                "Truyền nguyên độ phân giải gốc."
                                            } else {
                                                "Giảm ~$reductionPct% điểm ảnh & băng thông, vẫn sắc nét."
                                            },
                                            color = Color(0xFF848CA3),
                                            fontSize = 11.sp
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // Default Virtual Gamepad
                    Surface(
                        shape = m3GroupedItemShape(2, 4),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 14.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "Bật sẵn tay cầm ảo",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = "Hiện nút XInput ngay khi bắt đầu phiên",
                                    color = AetherColors.TextSecondary,
                                    fontSize = 11.5.sp
                                )
                            }
                            Spacer(Modifier.width(12.dp))
                            M3ExpressiveSwitch(
                                checked = config.showGamepad,
                                onCheckedChange = { onUpdate(config.copy(showGamepad = it)) }
                            )
                        }
                    }

                    // Default HUD
                    Surface(
                        shape = m3GroupedItemShape(3, 4),
                        color = AetherColors.SurfaceContainer
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 14.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "Hiện thông số trực tiếp",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = "Hiển thị định dạng hình ảnh và FPS thực tế",
                                    color = AetherColors.TextSecondary,
                                    fontSize = 11.5.sp
                                )
                            }
                            Spacer(Modifier.width(12.dp))
                            M3ExpressiveSwitch(
                                checked = config.showHud,
                                onCheckedChange = { onUpdate(config.copy(showHud = it)) }
                            )
                        }
                    }
                }
            }
        }

        // Group 3: Advanced Network
        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = "Mạng nâng cao",
                    color = Color(0xFF9BA3BC),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = 4.dp)
                )

                Surface(
                    shape = RoundedCornerShape(24.dp),
                    color = AetherColors.SurfaceContainer
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { advancedOpen = !advancedOpen }
                                .defaultMinSize(minHeight = 56.dp)
                                .padding(horizontal = 16.dp, vertical = 14.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = "Direct IP, Signaling & STUN",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold
                                )
                                Text(
                                    text = if (config.directIp.isNotBlank()) {
                                        "LAN trực tiếp: ${config.directIp.trim()}"
                                    } else {
                                        "Mặc định tự động qua P2P xuyên NAT"
                                    },
                                    color = AetherColors.TextSecondary,
                                    fontSize = 11.5.sp
                                )
                            }
                            Icon(
                                imageVector = Icons.Rounded.ExpandMore,
                                contentDescription = null,
                                tint = AetherColors.TextSecondary,
                                modifier = Modifier.rotate(chevronRot)
                            )
                        }

                        AnimatedVisibility(visible = advancedOpen) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                                verticalArrangement = Arrangement.spacedBy(12.dp)
                            ) {
                                val fieldColors = OutlinedTextFieldDefaults.colors(
                                    focusedContainerColor = AetherColors.SurfaceInset,
                                    unfocusedContainerColor = AetherColors.SurfaceInset,
                                    focusedBorderColor = AetherColors.Primary,
                                    unfocusedBorderColor = AetherColors.Border,
                                    focusedTextColor = AetherColors.TextPrimary,
                                    unfocusedTextColor = AetherColors.TextPrimary
                                )

                                OutlinedTextField(
                                    value = config.directIp,
                                    onValueChange = { onUpdate(config.copy(directIp = it)) },
                                    label = { Text("Direct IP", fontSize = 12.sp) },
                                    placeholder = { Text("VD: 192.168.1.25", fontSize = 12.sp) },
                                    singleLine = true,
                                    shape = RoundedCornerShape(16.dp),
                                    colors = fieldColors,
                                    modifier = Modifier.fillMaxWidth()
                                )

                                OutlinedTextField(
                                    value = config.signalUrl,
                                    onValueChange = { onUpdate(config.copy(signalUrl = it)) },
                                    label = { Text("Signaling URL", fontSize = 12.sp) },
                                    singleLine = true,
                                    shape = RoundedCornerShape(16.dp),
                                    colors = fieldColors,
                                    modifier = Modifier.fillMaxWidth()
                                )

                                OutlinedTextField(
                                    value = config.stunAddr,
                                    onValueChange = { onUpdate(config.copy(stunAddr = it)) },
                                    label = { Text("STUN Server", fontSize = 12.sp) },
                                    singleLine = true,
                                    shape = RoundedCornerShape(16.dp),
                                    colors = fieldColors,
                                    modifier = Modifier.fillMaxWidth()
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
