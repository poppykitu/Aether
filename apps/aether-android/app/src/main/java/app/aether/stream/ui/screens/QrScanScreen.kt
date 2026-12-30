package app.aether.stream.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.OptIn
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ExperimentalGetImage
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview as CameraPreviewUseCase
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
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
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.FlashlightOff
import androidx.compose.material.icons.rounded.FlashlightOn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.aether.stream.ui.components.M3ExpressiveLoadingIndicator
import app.aether.stream.ui.theme.AetherColors
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.common.InputImage
import java.util.concurrent.Executors
import kotlinx.coroutines.delay

@Composable
fun QrScanScreen(
    isClaiming: Boolean,
    errorMessage: String?,
    onQrDetected: (String) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier
) {
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    val haptics = LocalHapticFeedback.current
    var hasCameraPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED
        )
    }
    var torchOn by remember { mutableStateOf(false) }
    var boundCamera by remember { mutableStateOf<Camera?>(null) }
    var showPasteDialog by remember { mutableStateOf(false) }
    var pendingQrSuccess by remember { mutableStateOf<String?>(null) }
    val qrSuccessActive = pendingQrSuccess != null

    LaunchedEffect(errorMessage) {
        if (!errorMessage.isNullOrBlank()) {
            pendingQrSuccess = null
        }
    }

    LaunchedEffect(pendingQrSuccess) {
        val raw = pendingQrSuccess ?: return@LaunchedEffect
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        delay(540L)
        onQrDetected(raw)
        pendingQrSuccess = null
    }

    val reticleColor by animateColorAsState(
        targetValue = if (qrSuccessActive) Color(0xFF34D399) else Color(0xFF6B8AFF),
        animationSpec = tween(durationMillis = 220),
        label = "qr_reticle_color"
    )
    val checkScale by animateFloatAsState(
        targetValue = if (qrSuccessActive) 1f else 0.45f,
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioMediumBouncy,
            stiffness = Spring.StiffnessMedium
        ),
        label = "qr_check_scale"
    )
    val checkAlpha by animateFloatAsState(
        targetValue = if (qrSuccessActive) 1f else 0f,
        animationSpec = tween(durationMillis = 180),
        label = "qr_check_alpha"
    )
    val pulseScale by animateFloatAsState(
        targetValue = if (qrSuccessActive) 1.38f else 0.7f,
        animationSpec = tween(durationMillis = 480),
        label = "qr_pulse_scale"
    )

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission()
    ) { granted ->
        hasCameraPermission = granted
    }

    LaunchedEffect(Unit) {
        if (!hasCameraPermission) {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    LaunchedEffect(torchOn, boundCamera) {
        runCatching { boundCamera?.cameraControl?.enableTorch(torchOn) }
    }

    val torchRadius by animateDpAsState(
        targetValue = if (torchOn) 14.dp else 22.dp,
        animationSpec = spring(stiffness = 430f, dampingRatio = 0.72f),
        label = "torch_radius"
    )
    val torchBg by animateColorAsState(
        targetValue = if (torchOn) AetherColors.Primary else Color.Black.copy(alpha = 0.55f),
        label = "torch_bg"
    )
    val torchFg by animateColorAsState(
        targetValue = if (torchOn) AetherColors.OnPrimary else Color.White,
        label = "torch_fg"
    )

    val scanAnim = rememberInfiniteTransition(label = "qr_scan_line")
    val scanY by scanAnim.animateFloat(
        initialValue = 16f,
        targetValue = 206f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 2200, easing = LinearEasing),
            repeatMode = RepeatMode.Reverse
        ),
        label = "qr_scan_y"
    )

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(Color(0xFF07080B))
    ) {
        if (hasCameraPermission) {
            QrCameraPreview(
                enabled = !isClaiming && !qrSuccessActive,
                onCameraReady = { boundCamera = it },
                onQrDetected = { raw ->
                    if (pendingQrSuccess == null) {
                        pendingQrSuccess = raw
                    }
                },
                modifier = Modifier.fillMaxSize()
            )
        } else {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Text(
                    text = "Cần quyền Camera để quét mã QR",
                    style = MaterialTheme.typography.titleMedium,
                    textAlign = TextAlign.Center
                )
                Spacer(modifier = Modifier.height(14.dp))
                Button(
                    onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = AetherColors.Primary,
                        contentColor = AetherColors.OnPrimary
                    )
                ) {
                    Text("Cấp quyền Camera", fontWeight = FontWeight.Bold)
                }
            }
        }

        // Measured Scrim Overlay
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        colors = listOf(
                            Color.Black.copy(alpha = 0.65f),
                            Color.Black.copy(alpha = 0.2f),
                            Color.Black.copy(alpha = 0.75f)
                        )
                    )
                )
        )

        // M3 Expressive Top Bar
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .systemBarsPadding()
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Surface(
                onClick = onClose,
                shape = CircleShape,
                color = Color.Black.copy(alpha = 0.55f),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.14f)),
                modifier = Modifier.size(44.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = "Đóng máy ảnh",
                        tint = Color.White,
                        modifier = Modifier.size(20.dp)
                    )
                }
            }

            Text(
                text = "Quét mã QR",
                color = Color.White,
                fontSize = 15.sp,
                fontWeight = FontWeight.Bold
            )

            Surface(
                onClick = { torchOn = !torchOn },
                shape = RoundedCornerShape(torchRadius),
                color = torchBg,
                border = BorderStroke(
                    1.dp,
                    if (torchOn) AetherColors.Primary else Color.White.copy(alpha = 0.14f)
                ),
                modifier = Modifier.size(44.dp)
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = if (torchOn) Icons.Rounded.FlashlightOn else Icons.Rounded.FlashlightOff,
                        contentDescription = if (torchOn) "Tắt đèn pin" else "Bật đèn pin",
                        tint = torchFg,
                        modifier = Modifier.size(19.dp)
                    )
                }
            }
        }

        // Center Corner-Bracket Reticle
        Column(
            modifier = Modifier.align(Alignment.Center),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(22.dp)
        ) {
            Box(modifier = Modifier.size(228.dp)) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val stroke = 3.dp.toPx()
                    val len = 28.dp.toPx()
                    val accent = reticleColor
                    val w = size.width
                    val h = size.height

                    // Top-left
                    drawLine(accent, Offset(0f, len), Offset(0f, 0f), stroke, StrokeCap.Round)
                    drawLine(accent, Offset(0f, 0f), Offset(len, 0f), stroke, StrokeCap.Round)
                    // Top-right
                    drawLine(accent, Offset(w - len, 0f), Offset(w, 0f), stroke, StrokeCap.Round)
                    drawLine(accent, Offset(w, 0f), Offset(w, len), stroke, StrokeCap.Round)
                    // Bottom-left
                    drawLine(accent, Offset(0f, h - len), Offset(0f, h), stroke, StrokeCap.Round)
                    drawLine(accent, Offset(0f, h), Offset(len, h), stroke, StrokeCap.Round)
                    // Bottom-right
                    drawLine(accent, Offset(w - len, h), Offset(w, h), stroke, StrokeCap.Round)
                    drawLine(accent, Offset(w, h - len), Offset(w, h), stroke, StrokeCap.Round)
                }

                if (qrSuccessActive) {
                    Surface(
                        shape = RoundedCornerShape(20.dp),
                        color = Color(0xE60B1813),
                        modifier = Modifier.fillMaxSize()
                    ) {
                        Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(72.dp)
                                    .graphicsLayer {
                                        scaleX = pulseScale
                                        scaleY = pulseScale
                                        alpha = (1f - (pulseScale - 0.7f) / 0.68f).coerceIn(0f, 0.45f)
                                    }
                                    .background(Color(0xFF34D399), CircleShape)
                            )
                            Column(
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.Center,
                                modifier = Modifier.graphicsLayer {
                                    scaleX = checkScale
                                    scaleY = checkScale
                                    alpha = checkAlpha
                                }
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.CheckCircle,
                                    contentDescription = "Đã quét thành công",
                                    tint = Color(0xFF34D399),
                                    modifier = Modifier.size(60.dp)
                                )
                                Spacer(Modifier.height(10.dp))
                                Text(
                                    text = "Đã nhận mã QR!",
                                    color = Color(0xFFD1FAE5),
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.Bold
                                )
                            }
                        }
                    }
                } else if (!isClaiming) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp)
                            .offset(y = scanY.dp)
                            .height(2.dp)
                            .background(
                                Brush.horizontalGradient(
                                    colors = listOf(
                                        Color.Transparent,
                                        Color(0xFF6B8AFF),
                                        Color.Transparent
                                    )
                                )
                            )
                    )
                } else {
                    Surface(
                        shape = RoundedCornerShape(20.dp),
                        color = Color(0xE60D1018),
                        modifier = Modifier.fillMaxSize()
                    ) {
                        Column(
                            modifier = Modifier.fillMaxSize(),
                            verticalArrangement = Arrangement.Center,
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            M3ExpressiveLoadingIndicator(size = 56.dp)
                            Spacer(Modifier.height(12.dp))
                            Text(
                                text = "Đang xác thực mã QR…",
                                color = Color.White,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                        }
                    }
                }
            }

            Text(
                text = "Hướng camera vào mã QR trên Aether Windows để ghép nối hoặc duyệt đăng nhập máy tính.",
                color = Color(0xFFE2E6F0),
                fontSize = 13.sp,
                lineHeight = 19.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(horizontal = 36.dp)
            )
        }

        // Bottom Error & Paste Link Fallback
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .systemBarsPadding()
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            if (!errorMessage.isNullOrBlank()) {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = AetherColors.ErrorContainer,
                    border = BorderStroke(1.dp, AetherColors.Error.copy(alpha = 0.35f))
                ) {
                    Text(
                        text = errorMessage,
                        color = AetherColors.Error,
                        fontSize = 12.5.sp,
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp)
                    )
                }
            }

            Surface(
                onClick = {
                    val clipText = clipboard.getText()?.text?.trim().orEmpty()
                    if (clipText.startsWith("aether://", ignoreCase = true)) {
                        if (pendingQrSuccess == null) pendingQrSuccess = clipText
                    } else {
                        showPasteDialog = true
                    }
                },
                shape = CircleShape,
                color = AetherColors.SurfaceContainerHigh.copy(alpha = 0.92f),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.12f))
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 11.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    Icon(
                        imageVector = Icons.Rounded.ContentPaste,
                        contentDescription = null,
                        tint = AetherColors.Primary,
                        modifier = Modifier.size(16.dp)
                    )
                    Text(
                        text = "Dán liên kết QR",
                        color = AetherColors.TextPrimary,
                        fontSize = 12.5.sp,
                        fontWeight = FontWeight.SemiBold
                    )
                }
            }
        }
    }

    if (showPasteDialog) {
        var rawLink by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { showPasteDialog = false },
            containerColor = AetherColors.SurfaceContainerHigh,
            shape = RoundedCornerShape(28.dp),
            title = { Text("Dán liên kết QR", fontWeight = FontWeight.Bold) },
            text = {
                OutlinedTextField(
                    value = rawLink,
                    onValueChange = { rawLink = it },
                    label = { Text("aether://pair?... hoặc aether://login?...") },
                    singleLine = true,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth()
                )
            },
            confirmButton = {
                Button(
                    onClick = {
                        showPasteDialog = false
                        if (pendingQrSuccess == null) pendingQrSuccess = rawLink
                    },
                    enabled = rawLink.isNotBlank(),
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = AetherColors.Primary,
                        contentColor = AetherColors.OnPrimary
                    )
                ) {
                    Text("Xác nhận", fontWeight = FontWeight.Bold)
                }
            },
            dismissButton = {
                TextButton(onClick = { showPasteDialog = false }) {
                    Text("Hủy", color = AetherColors.TextSecondary)
                }
            }
        )
    }
}

@OptIn(ExperimentalGetImage::class)
@Composable
private fun QrCameraPreview(
    enabled: Boolean,
    onCameraReady: (Camera) -> Unit,
    onQrDetected: (String) -> Unit,
    modifier: Modifier = Modifier
) {
    val lifecycleOwner = LocalLifecycleOwner.current
    val executor = remember { Executors.newSingleThreadExecutor() }
    val scanner = remember { BarcodeScanning.getClient() }
    var lastScanned by remember { mutableStateOf("") }

    DisposableEffect(Unit) {
        onDispose {
            executor.shutdown()
            scanner.close()
        }
    }

    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            val previewView = PreviewView(ctx)
            val cameraProviderFuture = ProcessCameraProvider.getInstance(ctx)
            cameraProviderFuture.addListener({
                val cameraProvider = cameraProviderFuture.get()
                val preview = CameraPreviewUseCase.Builder().build().apply {
                    surfaceProvider = previewView.surfaceProvider
                }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                    .apply {
                        setAnalyzer(executor) { imageProxy ->
                            val mediaImage = imageProxy.image
                            if (!enabled || mediaImage == null) {
                                imageProxy.close()
                                return@setAnalyzer
                            }
                            val input = InputImage.fromMediaImage(
                                mediaImage,
                                imageProxy.imageInfo.rotationDegrees
                            )
                            scanner.process(input)
                                .addOnSuccessListener { barcodes ->
                                    val raw = barcodes.firstOrNull { !it.rawValue.isNullOrBlank() }
                                        ?.rawValue
                                        ?.trim()
                                    if (!raw.isNullOrBlank() && raw != lastScanned) {
                                        lastScanned = raw
                                        onQrDetected(raw)
                                    }
                                }
                                .addOnCompleteListener {
                                    imageProxy.close()
                                }
                        }
                    }

                runCatching {
                    cameraProvider.unbindAll()
                    val cam = cameraProvider.bindToLifecycle(
                        lifecycleOwner,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        analysis
                    )
                    onCameraReady(cam)
                }
            }, ContextCompat.getMainExecutor(ctx))
            previewView
        }
    )
}
