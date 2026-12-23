import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Release signing. Tauri v2 does not read signing values from the environment:
// the documented path is a keystore.properties file that this script loads. CI
// writes that file from repository secrets, and a local build without it falls
// back to the debug key rather than failing, so `pnpm tauri android build`
// still works on a machine with no release keystore.
val keystoreProperties = Properties().apply {
    val propFile = rootProject.file("keystore.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}
val hasReleaseKeystore = keystoreProperties.getProperty("storeFile") != null

android {
    compileSdk = 37
    ndkVersion = "27.3.13750724"
    namespace = "com.atho.vnasyik"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.atho.vnasyik"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        minSdk = 24
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = file(keystoreProperties.getProperty("storeFile"))
                storePassword = keystoreProperties.getProperty("password")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
                    ?: keystoreProperties.getProperty("password")
            }
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            optimization {
               enable = true
            }
            isShrinkResources = true
            packaging {
                // Compress native .so libraries inside the APK (cuts arm64 download
                // size by ~60% at the cost of extracting .so on install).
                jniLibs.useLegacyPackaging = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))

// ort's prebuilt ONNX Runtime links libc++_shared.so, which ships with the
// NDK, not the repo. Copy it into jniLibs at build time (the directory is
// gitignored) so CI and local builds both package it; 32-bit ABIs have no
// ort prebuilt and honestly report Screen Translate as unsupported.
val copyLibcppShared by tasks.registering {
    val localProps = Properties().apply {
        val f = rootProject.file("local.properties")
        if (f.exists()) f.inputStream().use { load(it) }
    }
    val defaultSdk = System.getenv("ANDROID_HOME")
        ?: System.getenv("ANDROID_SDK_ROOT")
        ?: localProps.getProperty("sdk.dir")
    val pinnedNdk = defaultSdk?.let { File(it, "ndk/27.3.13750724") }?.takeIf { it.isDirectory }
    val ndkDir = File(
        localProps.getProperty("ndk.dir")
            ?: System.getenv("NDK_HOME")
            ?: System.getenv("ANDROID_NDK_HOME")
            ?: pinnedNdk?.absolutePath
            ?: error("NDK location unknown: set ndk.dir in local.properties or NDK_HOME")
    )
    val hostTag = if (System.getProperty("os.name").lowercase().contains("win")) {
        "windows-x86_64"
    } else if (System.getProperty("os.name").lowercase().contains("mac")) {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    }
    val sysrootLib = File(ndkDir, "toolchains/llvm/prebuilt/$hostTag/sysroot/usr/lib")
    val jniLibsDir = layout.projectDirectory.dir("src/main/jniLibs").asFile

    doLast {
        val sourceProps = File(ndkDir, "source.properties")
        val revision = if (sourceProps.isFile) {
            Properties().apply { sourceProps.inputStream().use { load(it) } }
                .getProperty("Pkg.Revision")
                ?: ndkDir.name
        } else {
            ndkDir.name
        }
        val major = revision.substringBefore('.').toIntOrNull()
        if (major != null && major >= 30) {
            throw GradleException(
                "NDK $revision is incompatible with prebuilt ort libc++_shared.so symbols; use NDK 27 (27.3.13750724)."
            )
        }
        val pairs = listOf(
            "arm64-v8a" to File(sysrootLib, "aarch64-linux-android/libc++_shared.so"),
            "x86_64" to File(sysrootLib, "x86_64-linux-android/libc++_shared.so"),
        )
        for ((abi, src) in pairs) {
            if (!src.isFile) {
                throw GradleException("Missing libc++_shared.so at ${src.absolutePath}")
            }
            if (src.length() <= 0L) {
                throw GradleException("libc++_shared.so is empty (0 bytes) at ${src.absolutePath}")
            }
            val magic = ByteArray(4)
            val read = src.inputStream().use { it.read(magic) }
            val isElf = read == 4 &&
                magic[0] == 0x7F.toByte() &&
                magic[1] == 0x45.toByte() &&
                magic[2] == 0x4C.toByte() &&
                magic[3] == 0x46.toByte()
            if (!isElf) {
                throw GradleException("libc++_shared.so is not a valid ELF binary at ${src.absolutePath}")
            }
            val dst = File(jniLibsDir, "$abi/libc++_shared.so")
            dst.parentFile.mkdirs()
            src.copyTo(dst, overwrite = true)
            if (!dst.isFile || dst.length() != src.length() || dst.length() <= 0L) {
                throw GradleException("Failed to copy valid libc++_shared.so to ${dst.absolutePath}")
            }
        }
    }
}
tasks.named("preBuild") { dependsOn(copyLibcppShared) }
