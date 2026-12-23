# JNA e as ligações do UniFFI são chamadas por reflexão a partir do código nativo.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.** { *; }
-dontwarn java.awt.**
# Verificador de certificados usado pelo Rust via JNI.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class com.yimusic.mobile.core.Tls { *; }
