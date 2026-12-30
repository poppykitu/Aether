# Keep JNI bridge & callbacks called from native Rust (libaether_android_jni.so)
-keep class app.aether.stream.AetherNative { *; }
-keep interface app.aether.stream.AetherNative$FrameCallback { *; }
-keep class * implements app.aether.stream.AetherNative$FrameCallback {
    public <methods>;
}
-keep class app.aether.stream.HardwareCaps { *; }
-keep class app.aether.stream.HardwareDecoderProbe { *; }
-keep class app.aether.stream.data.** { *; }

# Keep Google Sign-In / Credential Manager & ML Kit barcode scanner
-keep class androidx.credentials.** { *; }
-keep class com.google.android.libraries.identity.googleid.** { *; }
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.** { *; }
-dontwarn com.google.mlkit.**
-dontwarn androidx.credentials.**
