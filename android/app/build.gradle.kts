import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

fun parseVersionTuple(rawVersion: String): Pair<Int, String> {
    val clean = rawVersion.trim()
    val match = Regex("""^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$""").matchEntire(clean)
        ?: return 1 to "dev"
    val major = match.groupValues[1].toInt()
    val minor = match.groupValues[2].toInt()
    val patch = match.groupValues[3].toInt()
    val code = (major * 10000 + minor * 100 + patch).coerceAtLeast(1)
    return code to clean
}

val rawVersion = System.getenv("SCRIVI_VERSION")?.takeIf { it.isNotBlank() } ?: "dev"
val (computedVersionCode, computedVersionName) = parseVersionTuple(rawVersion)
val releaseRepository = System.getenv("SCRIVI_REPOSITORY")?.takeIf { it.isNotBlank() } ?: "vespoli95/scrivi"

val releaseKeystorePath = System.getenv("SCRIVI_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
val releaseKeystorePassword = System.getenv("SCRIVI_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
    ?: System.getenv("SCRIVI_KEY_PASSWORD")?.takeIf { it.isNotBlank() }
    ?: ""
val releaseKeyAlias = System.getenv("SCRIVI_KEY_ALIAS")?.takeIf { it.isNotBlank() } ?: ""
val releaseKeyPassword = System.getenv("SCRIVI_KEY_PASSWORD")?.takeIf { it.isNotBlank() }
    ?: releaseKeystorePassword
val hasReleaseKeystore = releaseKeystorePath != null && File(releaseKeystorePath).exists()

android {
    namespace = "com.scrivi.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.scrivi.app"
        minSdk = 26
        targetSdk = 35
        versionCode = computedVersionCode
        versionName = computedVersionName

        buildConfigField("String", "APP_VERSION", "\"$computedVersionName\"")
        buildConfigField("String", "RELEASE_REPOSITORY", "\"$releaseRepository\"")
    }

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = File(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                it.jvmArgs("-Xmx2048m")
                it.systemProperty(
                    "scrivi.screenshots.dir",
                    rootProject.projectDir.parentFile.resolve("screenshots").absolutePath
                )
            }
        }
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(composeBom)
    androidTestImplementation(composeBom)

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.6")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")

    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    implementation("androidx.security:security-crypto:1.1.0-alpha06")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation(composeBom)
    testImplementation("org.robolectric:robolectric:4.14.1")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-tooling")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
