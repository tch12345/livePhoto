# Keep ZXing and CameraX classes intact if minification is ever enabled.
-keep class com.google.zxing.** { *; }
-keep class androidx.camera.** { *; }

# JNA and the Rust core call these by name.
-keep class com.sun.jna.** { *; }
-keep class com.livephotostudio.core.** { *; }
