import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The shared rules in Rust (crates/livephoto-ffi) and the Kotlin code that calls them.
val mobileCore = rootDir.resolve("../target/mobile")
fun buildCore(name: String, part: String) = tasks.register<Exec>(name) {
    workingDir = rootDir.parentFile
    commandLine("bash", "packaging/build-mobile-core.sh", part)
}
val buildCoreKotlin = buildCore("buildCoreKotlin", "kotlin")
val buildCoreLibraries = buildCore("buildCoreLibraries", "android")
tasks.named("preBuild") { dependsOn(buildCoreKotlin) }
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach { dependsOn(buildCoreLibraries) }

android {
    namespace = "com.livephotostudio.bridge"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.livephotostudio.bridge"
        minSdk = 26
        targetSdk = 35
        versionCode = 10
        versionName = "0.10.0"

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // Those the Rust core is built for. JNA brings more, and the app would close on such a device.
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    val keystorePath = System.getenv("LP_KEYSTORE_PATH")
    val keystorePassword = System.getenv("LP_KEYSTORE_PASSWORD")
    val keyAliasName = System.getenv("LP_KEY_ALIAS")
    val keyPasswordValue = System.getenv("LP_KEY_PASSWORD")
    val hasReleaseKeystore = !keystorePath.isNullOrBlank() &&
        !keystorePassword.isNullOrBlank() &&
        !keyAliasName.isNullOrBlank() &&
        !keyPasswordValue.isNullOrBlank() &&
        File(keystorePath).isFile

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = File(keystorePath!!)
                storePassword = keystorePassword
                keyAlias = keyAliasName
                keyPassword = keyPasswordValue
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            isShrinkResources = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            // Always sign release APK so it installs directly on any Android device.
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
        debug {
            applicationIdSuffix = ".debug"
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
    }

    sourceSets["main"].apply {
        kotlin.srcDir(mobileCore.resolve("kotlin"))
        jniLibs.srcDir(mobileCore.resolve("jniLibs"))
    }

    testOptions.unitTests.all { it.systemProperty("jna.library.path", mobileCore.resolve("host").path) }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.12.01")
    implementation(composeBom)

    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.8.7")
    implementation("androidx.activity:activity-ktx:1.9.3")
    implementation("androidx.activity:activity-compose:1.9.3")

    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")

    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")

    // CameraX 1.4.1 (open-source, zero Google Play Services)
    val cameraXVersion = "1.4.1"
    implementation("androidx.camera:camera-core:$cameraXVersion")
    implementation("androidx.camera:camera-camera2:$cameraXVersion")
    implementation("androidx.camera:camera-lifecycle:$cameraXVersion")
    implementation("androidx.camera:camera-view:$cameraXVersion")

    // ZXing Core (open-source QR code encoding & decoding, zero GMS dependency)
    implementation("com.google.zxing:core:3.5.3")

    // Calls the Rust core.
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    testImplementation("net.java.dev.jna:jna:5.17.0")

    testImplementation("junit:junit:4.13.2")
    debugImplementation("androidx.compose.ui:ui-tooling")
}
