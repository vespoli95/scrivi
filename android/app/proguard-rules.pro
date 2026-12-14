-keepattributes *Annotation*, InnerClasses, Signature
-dontnote kotlinx.serialization.SerializationKt

# Keep kotlinx.serialization companions and generated serializers for app models
-keepclassmembers class com.scrivi.app.** {
    *** Companion;
}
-keepclasseswithmembers class com.scrivi.app.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.scrivi.app.**$$serializer { *; }

# Compile-time ErrorProne annotations referenced by Google Tink in security-crypto
-dontwarn com.google.errorprone.annotations.CanIgnoreReturnValue
-dontwarn com.google.errorprone.annotations.CheckReturnValue
-dontwarn com.google.errorprone.annotations.Immutable
-dontwarn com.google.errorprone.annotations.RestrictedApi
