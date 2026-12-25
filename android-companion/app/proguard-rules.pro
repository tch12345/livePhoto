# Keep ZXing and CameraX classes intact if minification is ever enabled.
-keep class com.google.zxing.** { *; }
-keep class androidx.camera.** { *; }
