import org.jetbrains.kotlin.gradle.dsl.JvmTarget

// Novelink Android 外壳。
//
// 约束（见 docs/ANDROID-ABI.md）：
//   * 只用 Android 框架 API —— 不引 Compose / AppCompat / Material / 任何第三方库。
//   * 像素通路是 ARGB_8888 Bitmap，由 Rust 侧 lockPixels 直接写。
//   * 原生库 libnovelink_core.so 由 Rust 侧单独编出，这里只负责搬进 jniLibs。

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// rust/target/<target>/release/libnovelink_core.so
// android/app 的 projectDir 是 <Novelink-Android>/android/app，所以 ../../rust 就是 <Novelink-Android>/rust。
val novelinkRoot: File = rootProject.projectDir.resolve("..").canonicalFile
// Read the same workspace version that Cargo provides to the About and Update pages.
val cargoVersion = novelinkRoot.resolve("rust/Cargo.toml").readLines()
    .first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')
val appVersion = cargoVersion.substringAfter('-', "") + cargoVersion.substringBefore('-')
val rustTargetDir: File = novelinkRoot.resolve("rust/target")

/** Android ABI 名称 → Rust target triple。 */
val abiToRustTarget = linkedMapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "x86_64" to "x86_64-linux-android",
)

// 单架构构建只包含本次指定的库，避免另一架构混入旧 JNI 签名。
val requestedAbi = providers.gradleProperty("novelinkAbi").orNull ?: "all"
require(requestedAbi == "all" || requestedAbi in abiToRustTarget)
val packagedAbis = abiToRustTarget.keys.filter { requestedAbi == "all" || requestedAbi == it }

val rustLibFileName = "libnovelink_core.so"

android {
    namespace = "cc.novelia.novelink"
    compileSdk = 35
    buildToolsVersion = "35.0.0"
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "cc.novelia.novelink"
        minSdk = 24
        targetSdk = 35
        versionCode = 5
        versionName = appVersion

        // 只打包这两条 ABI；Rust 侧目前也只编这两个 target。
        ndk {
            abiFilters += packagedAbis
        }
    }

    buildTypes {
        debug {
            // 用 AGP 自动生成的默认 debug keystore，不做额外签名配置。
            isMinifyEnabled = false
        }
        release {
            isMinifyEnabled = false
            // 仍然用默认 debug 签名（外壳阶段不配置 release 密钥）。
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            // .so 直接从 APK 内的未压缩条目加载（targetSdk 35 要求 16KB 对齐/无旧式打包）。
            useLegacyPackaging = false
        }
    }

    buildFeatures {
        buildConfig = false
        aidl = false
        renderScript = false
        shaders = false
        viewBinding = false
        dataBinding = false
    }

    lint {
        abortOnError = false
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

// Sync the selected native libraries before assembling the APK.
val jniLibsDir: File = layout.projectDirectory.dir("src/main/jniLibs").asFile

val syncRustLibs = tasks.register("syncRustLibs") {
    group = "novelink"
    description = "Copy prebuilt libnovelink_core.so for each ABI into app/src/main/jniLibs/<abi>/"

    // 只有 .so 输入参与增量判断。
    val sourceFiles = packagedAbis.associateWith { abi ->
        fileTree(rustTargetDir.resolve("${abiToRustTarget[abi]}/release")) {
            include(rustLibFileName)
        }
    }
    inputs.files(sourceFiles.values)
    outputs.dir(jniLibsDir)

    outputs.upToDateWhen { false }

    doLast {
        packagedAbis.forEach { abi ->
            val rustTarget = abiToRustTarget.getValue(abi)
            val so = rustTargetDir.resolve("$rustTarget/release/$rustLibFileName")
            check(so.isFile && so.length() > 0) {
                "Missing $so. Run scripts/build-android.ps1 -Abi $requestedAbi first."
            }
            val destDir = jniLibsDir.resolve(abi)
            destDir.mkdirs()
            so.copyTo(destDir.resolve(rustLibFileName), overwrite = true)
        }
    }
}

tasks.named("preBuild") {
    dependsOn(syncRustLibs)
}

// 让 IDEA/AGP 知道 jniLibs 里可能被生成出来的目录也算源集内容。
dependencies {
    // 有意为空：本外壳不允许任何第三方依赖。
}
