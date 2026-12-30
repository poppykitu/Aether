package app.aether.stream.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.util.Base64
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.OutputStreamWriter
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom

data class GoogleSessionResult(
    val deviceToken: String,
    val userSub: String,
    val email: String
)

data class PendingAndroidOAuth(
    val codeVerifier: String,
    val state: String
)

/**
 * RFC 8252 native Android OAuth 2.0 PKCE flow using reversed Android Client ID custom scheme.
 * Works reliably on all Android ROMs (including vivo OriginOS) without background sockets
 * or GMS CredentialManager dependencies, and requires no client_secret in the APK.
 */
object GoogleAuthClient {
    const val ANDROID_CLIENT_ID =
        "1080210990502-9vtdk1tfr68iaeh97hflktdousoqgpi2.apps.googleusercontent.com"
    const val REDIRECT_SCHEME =
        "com.googleusercontent.apps.1080210990502-9vtdk1tfr68iaeh97hflktdousoqgpi2"
    const val REDIRECT_URI = "$REDIRECT_SCHEME:/oauth2redirect"

    private fun signalHttpBase(signalUrl: String): String {
        val trimmed = signalUrl.trim().trimEnd('/')
        val withoutWs = if (trimmed.endsWith("/ws")) trimmed.dropLast(3) else trimmed
        val base = when {
            withoutWs.startsWith("wss://") -> "https://" + withoutWs.removePrefix("wss://")
            withoutWs.startsWith("ws://") -> "http://" + withoutWs.removePrefix("ws://")
            else -> withoutWs
        }
        return if (base.contains(".supabase.co") && !base.contains("/functions/v1/")) {
            "$base/functions/v1/signaling-api"
        } else {
            base
        }
    }

    private fun urlEncode(v: String): String = URLEncoder.encode(v, "UTF-8")

    private fun randomUrlSafe(numBytes: Int): String {
        val bytes = ByteArray(numBytes)
        SecureRandom().nextBytes(bytes)
        return Base64.encodeToString(bytes, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
    }

    private fun sha256UrlSafe(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.US_ASCII))
        return Base64.encodeToString(digest, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
    }

    fun isOAuthRedirect(uri: Uri?): Boolean {
        return uri?.scheme?.equals(REDIRECT_SCHEME, ignoreCase = true) == true
    }

    fun launchBrowserSignIn(activityContext: Context): PendingAndroidOAuth {
        val codeVerifier = randomUrlSafe(32)
        val codeChallenge = sha256UrlSafe(codeVerifier)
        val state = randomUrlSafe(16)

        val authUrl = "https://accounts.google.com/o/oauth2/v2/auth" +
            "?client_id=${urlEncode(ANDROID_CLIENT_ID)}" +
            "&redirect_uri=${urlEncode(REDIRECT_URI)}" +
            "&response_type=code" +
            "&scope=openid%20email%20profile" +
            "&code_challenge=${urlEncode(codeChallenge)}" +
            "&code_challenge_method=S256" +
            "&state=${urlEncode(state)}" +
            "&prompt=select_account"

        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(authUrl)).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        activityContext.startActivity(intent)
        return PendingAndroidOAuth(codeVerifier = codeVerifier, state = state)
    }

    private suspend fun exchangeCodeForIdToken(
        code: String,
        codeVerifier: String
    ): String = withContext(Dispatchers.IO) {
        val url = URL("https://oauth2.googleapis.com/token")
        val conn = (url.openConnection() as HttpURLConnection).apply {
            requestMethod = "POST"
            doOutput = true
            connectTimeout = 10000
            readTimeout = 10000
            setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
        }
        try {
            val form = listOf(
                "code" to code,
                "client_id" to ANDROID_CLIENT_ID,
                "redirect_uri" to REDIRECT_URI,
                "grant_type" to "authorization_code",
                "code_verifier" to codeVerifier
            ).joinToString("&") { (k, v) -> "${urlEncode(k)}=${urlEncode(v)}" }

            OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use { it.write(form) }

            val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
            val text = stream?.bufferedReader()?.use { it.readText() }.orEmpty()
            val obj = JSONObject(text.ifBlank { "{}" })
            if (conn.responseCode !in 200..299) {
                val err = obj.optString("error_description", obj.optString("error", "Đổi mã Google thất bại"))
                throw IllegalStateException(err)
            }
            obj.getString("id_token")
        } finally {
            conn.disconnect()
        }
    }

    private suspend fun exchangeForDeviceToken(
        signalUrl: String,
        idToken: String
    ): GoogleSessionResult = withContext(Dispatchers.IO) {
        val deviceId = "android-${Build.MODEL.lowercase().replace(Regex("[^a-z0-9]+"), "-")}".take(32)
        val url = URL("${signalHttpBase(signalUrl)}/auth/google/session")
        val conn = (url.openConnection() as HttpURLConnection).apply {
            requestMethod = "POST"
            doOutput = true
            connectTimeout = 10000
            readTimeout = 10000
            setRequestProperty("Content-Type", "application/json")
        }
        try {
            val payload = JSONObject()
                .put("id_token", idToken)
                .put("device_id", deviceId)
                .toString()
            OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use { it.write(payload) }

            val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
            val text = stream?.bufferedReader()?.use { it.readText() }.orEmpty()
            val obj = JSONObject(text.ifBlank { "{}" })
            if (conn.responseCode !in 200..299) {
                throw IllegalStateException(
                    obj.optString("error", "Xác thực Google với server thất bại")
                )
            }
            GoogleSessionResult(
                deviceToken = obj.getString("device_token"),
                userSub = obj.optString("user_sub", ""),
                email = obj.optString("email", "")
            )
        } finally {
            conn.disconnect()
        }
    }

    suspend fun completeRedirectSignIn(
        redirectUri: Uri,
        pending: PendingAndroidOAuth,
        signalUrl: String
    ): Result<GoogleSessionResult> = runCatching {
        val err = redirectUri.getQueryParameter("error")
        if (!err.isNullOrBlank()) {
            throw IllegalStateException("Google từ chối đăng nhập: $err")
        }
        val state = redirectUri.getQueryParameter("state")
        val code = redirectUri.getQueryParameter("code")
        if (state != pending.state || code.isNullOrBlank()) {
            throw IllegalStateException("Phản hồi xác thực Google không hợp lệ")
        }
        val idToken = exchangeCodeForIdToken(code, pending.codeVerifier)
        exchangeForDeviceToken(signalUrl, idToken)
    }
}
