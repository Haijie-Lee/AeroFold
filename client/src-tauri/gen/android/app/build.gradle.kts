import java.util.Properties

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

android {
    compileSdk = 36
    namespace = "com.aerofold.app"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.aerofold.app"
        minSdk = 24
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            isMinifyEnabled = true
            proguardFiles(
                *fileTree(".") { include("**/*.pro") }
                    .plus(getDefaultProguardFile("proguard-android-optimize.txt"))
                    .toList().toTypedArray()
            )
        }
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    buildFeatures {
        buildConfig = true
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
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = "tauri.build.gradle.kts")

// KI-061 冷启白屏自愈补丁挂载点。时序实证（2026-10-17 T7 探针+构建复盘）：codegen 不发生在
// preBuild 之前，而在 gradle 图中段——rust 插件的 BuildTask 调 `tauri android android-studio-script`
// 全量重写生成 Kotlin（见 buildSrc RustPlugin.kt/BuildTask.kt），preBuild 时点的补丁会在编译前
// 被抹掉（实测生成物 mtime 05:37 晚于 preBuild、内容无补丁）。故取双时序约束：rustBuild* 完成
// 后（finalizedBy）且 compile*Kotlin 前（dependsOn）运行幂等补丁脚本
// client/scripts/patch-webview-client.mjs（已补丁则哨兵跳过），保证当次 APK 即含补丁。
val patchGeneratedKotlin by tasks.registering {
    doLast {
        exec {
            // node 必在 PATH（构建本身经 tauri CLI/npm 发起，gradle 继承同环境）
            commandLine("node", file("../../../../scripts/patch-webview-client.mjs").absolutePath)
        }
    }
}
tasks.matching { it.name.startsWith("rustBuild") }.configureEach {
    finalizedBy(patchGeneratedKotlin)
}
tasks.matching { it.name.matches(Regex("compile.*Kotlin")) }.configureEach {
    dependsOn(patchGeneratedKotlin)
}