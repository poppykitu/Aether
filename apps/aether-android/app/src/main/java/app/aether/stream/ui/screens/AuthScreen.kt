package app.aether.stream.ui.screens

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.aether.stream.ui.components.AetherBrandMark
import app.aether.stream.ui.components.M3ExpressiveSwitch
import app.aether.stream.ui.components.m3GroupedItemShape
import app.aether.stream.ui.theme.AetherColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AuthScreen(
    isLoading: Boolean,
    rememberSession: Boolean,
    errorMessage: String?,
    onToggleRememberSession: (Boolean) -> Unit,
    onGoogleSignIn: () -> Unit,
    onScanQr: () -> Unit,
    onQuickLogin: () -> Unit
) {
    var acceptedTerms by remember { mutableStateOf(true) }
    var termsAlert by remember { mutableStateOf(false) }
    var termsSheetOpen by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(AetherColors.Background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        // Top Brand & Expressive Hero Typography
        Column(
            modifier = Modifier.padding(top = 20.dp, start = 4.dp, end = 4.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp)
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                AetherBrandMark(size = 40.dp)
                Text(
                    text = "Aether",
                    color = AetherColors.TextPrimary,
                    fontSize = 21.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-0.4).sp
                )
            }

            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = "Điều khiển máy tính ngay trên điện thoại",
                    color = AetherColors.TextPrimary,
                    fontSize = 28.sp,
                    lineHeight = 34.sp,
                    fontWeight = FontWeight.Bold,
                    letterSpacing = (-0.6).sp
                )
                Text(
                    text = "Truy cập máy tính ở nhà, làm việc hoặc chơi game mượt mà với hình ảnh sắc nét và độ trễ thấp.",
                    color = AetherColors.TextSecondary,
                    fontSize = 13.5.sp,
                    lineHeight = 20.sp
                )
            }
        }

        // Bottom Ergonomic Thumb-Zone Actions
        Column(
            modifier = Modifier.padding(top = 32.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            if (!errorMessage.isNullOrBlank()) {
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    color = AetherColors.ErrorContainer,
                    border = BorderStroke(1.dp, AetherColors.Error.copy(alpha = 0.25f))
                ) {
                    Text(
                        text = errorMessage,
                        color = AetherColors.Error,
                        fontSize = 12.5.sp,
                        lineHeight = 18.sp,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp)
                    )
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = {
                        if (!acceptedTerms) {
                            termsAlert = true
                        } else {
                            termsAlert = false
                            onGoogleSignIn()
                        }
                    },
                    enabled = !isLoading,
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 54.dp),
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = AetherColors.Primary,
                        contentColor = AetherColors.OnPrimary
                    )
                ) {
                    if (isLoading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(18.dp),
                            strokeWidth = 2.2.dp,
                            color = AetherColors.OnPrimary
                        )
                        Spacer(Modifier.width(10.dp))
                        Text("Đang đăng nhập…", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    } else {
                        Text("Tiếp tục với Google", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    }
                }

                Surface(
                    onClick = {
                        if (!acceptedTerms) {
                            termsAlert = true
                        } else {
                            termsAlert = false
                            onScanQr()
                        }
                    },
                    enabled = !isLoading,
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 54.dp),
                    shape = RoundedCornerShape(18.dp),
                    color = AetherColors.SurfaceContainerHighest
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.Center
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.QrCodeScanner,
                            contentDescription = null,
                            tint = AetherColors.Primary,
                            modifier = Modifier.size(18.dp)
                        )
                        Spacer(Modifier.width(10.dp))
                        Text(
                            text = "Quét mã QR từ máy tính",
                            color = AetherColors.TextPrimary,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold
                        )
                    }
                }
            }

            // Grouped Preference Cards
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Surface(
                    shape = m3GroupedItemShape(0, 2),
                    color = AetherColors.SurfaceContainer
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Ghi nhớ đăng nhập",
                                color = AetherColors.TextPrimary,
                                fontSize = 13.5.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                            Text(
                                text = "Tự mở vào trang chủ cho lần sau",
                                color = AetherColors.TextSecondary,
                                fontSize = 11.5.sp
                            )
                        }
                        Spacer(Modifier.width(12.dp))
                        M3ExpressiveSwitch(
                            checked = rememberSession,
                            onCheckedChange = onToggleRememberSession
                        )
                    }
                }

                Surface(
                    shape = m3GroupedItemShape(1, 2),
                    color = AetherColors.SurfaceContainer
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp)
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(20.dp)
                                    .clip(RoundedCornerShape(6.dp))
                                    .background(
                                        if (acceptedTerms) AetherColors.Primary
                                        else AetherColors.SurfaceContainerHighest
                                    )
                                    .clickable {
                                        acceptedTerms = !acceptedTerms
                                        if (acceptedTerms) termsAlert = false
                                    },
                                contentAlignment = Alignment.Center
                            ) {
                                if (acceptedTerms) {
                                    Icon(
                                        imageVector = Icons.Rounded.Check,
                                        contentDescription = null,
                                        tint = AetherColors.OnPrimary,
                                        modifier = Modifier.size(14.dp)
                                    )
                                }
                            }
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                modifier = Modifier.clickable { termsSheetOpen = true }
                            ) {
                                Text(
                                    text = "Tôi đồng ý với ",
                                    color = AetherColors.TextSecondary,
                                    fontSize = 12.sp
                                )
                                Text(
                                    text = "Điều khoản & Quyền riêng tư",
                                    color = AetherColors.Primary,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Medium,
                                    textDecoration = TextDecoration.Underline
                                )
                            }
                        }
                        if (termsAlert) {
                            Text(
                                text = "Vui lòng đồng ý điều khoản trước khi tiếp tục.",
                                color = AetherColors.Error,
                                fontSize = 11.sp,
                                modifier = Modifier.padding(start = 32.dp, top = 6.dp)
                            )
                        }
                    }
                }
            }

            Box(modifier = Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                TextButton(onClick = onQuickLogin, enabled = !isLoading) {
                    Text(
                        text = "Đăng nhập Dev nhanh",
                        color = AetherColors.TextMuted,
                        fontSize = 12.sp
                    )
                }
            }
        }
    }

    if (termsSheetOpen) {
        ModalBottomSheet(
            onDismissRequest = { termsSheetOpen = false },
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = Color(0xFF141720)
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .navigationBarsPadding()
                    .padding(horizontal = 20.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Text(
                    text = "Điều khoản & Quyền riêng tư",
                    color = AetherColors.TextPrimary,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold
                )
                Text(
                    text = "• Aether chỉ kết nối giữa các máy tính bạn đã đăng nhập hoặc chủ động quét mã ghép nối.",
                    color = AetherColors.TextSecondary,
                    fontSize = 13.sp,
                    lineHeight = 19.sp
                )
                Text(
                    text = "• Hình ảnh màn hình và thao tác điều khiển được mã hóa đầu cuối Noise_XX trực tiếp giữa điện thoại và máy tính.",
                    color = AetherColors.TextSecondary,
                    fontSize = 13.sp,
                    lineHeight = 19.sp
                )
                Text(
                    text = "• Bạn có thể đăng xuất hoặc hủy liên kết thiết bị bất kỳ lúc nào.",
                    color = AetherColors.TextSecondary,
                    fontSize = 13.sp,
                    lineHeight = 19.sp
                )
                Spacer(Modifier.height(4.dp))
                Button(
                    onClick = {
                        acceptedTerms = true
                        termsAlert = false
                        termsSheetOpen = false
                    },
                    modifier = Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 50.dp),
                    shape = CircleShape,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = AetherColors.Primary,
                        contentColor = AetherColors.OnPrimary
                    )
                ) {
                    Text("Đã hiểu và đồng ý", fontWeight = FontWeight.Bold)
                }
                Spacer(Modifier.height(8.dp))
            }
        }
    }
}
