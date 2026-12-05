# Pece Android R8 / ProGuard keep rules

-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod

# Native bridge, notification listener, and @Command / @InvokeArg models
-keep class com.pece.nativebridge.** { *; }
-keepclassmembers class com.pece.nativebridge.** { *; }

# Tauri Android runtime & app classes
-keep class app.tauri.** { *; }
-keepclassmembers class app.tauri.** { *; }
-keep class com.pece.app.** { *; }

# ML Kit / Play Services Barcode Scanner
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.** { *; }

-dontwarn kotlinx.coroutines.**
-dontwarn javax.annotation.**
