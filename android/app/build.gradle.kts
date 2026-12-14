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
        versionCode = 1
        versionName = "beta0.0.1"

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

/**
 * 把 Rust 侧编好的 libnovelink_core.so 搬进 app/src/main/jniLibs/<abi>/。
 *
 * 源文件缺失时**只警告不失败** —— 这样在没有 .so 的机器上也能先单独验证 Kotlin/Gradle 侧
 * （例如 `gradlew :app:compileDebugKotlin` 或产出一个空 APK），Rust 编完后再跑一次即可。
 *
 * 故意写成普通 task（而不是 Copy）：Copy 在没有 source 时会 NO-SOURCE 并跳过整个 action，
 * 那样连警告都打不出来。
 */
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

    // 这个 task 极廉价（只是拷贝几个 .so）。强制每次都跑，保证缺库的警告永远可见 ——
    // 否则输入为空时 Gradle 会判定 UP-TO-DATE，警告就被静默吞掉了。
    outputs.upToDateWhen { false }

    doLast {
        var anyMissing = false
        var anyCopied = false

        packagedAbis.forEach { abi ->
            val rustTarget = abiToRustTarget.getValue(abi)
            val so = rustTargetDir.resolve("$rustTarget/release/$rustLibFileName")
            if (!so.isFile) {
                anyMissing = true
                logger.warn(
                    "[Novelink] 警告：缺少 $rustLibFileName for $abi —— 预期在 " +
                        "rust/target/$rustTarget/release/$rustLibFileName。" +
                        "本次构建不会包含该 ABI 的原生库（构建继续，不失败）。"
                )
                // 顺手清掉上一次构建残留的同名 .so，避免打包进过期的库。
                val stale = jniLibsDir.resolve("$abi/$rustLibFileName")
                if (stale.exists()) {
                    stale.delete()
                    logger.lifecycle("[Novelink] 已移除过期的 $abi/$rustLibFileName")
                }
            } else {
                val destDir = jniLibsDir.resolve(abi)
                destDir.mkdirs()
                so.copyTo(destDir.resolve(rustLibFileName), overwrite = true)
                anyCopied = true
                logger.lifecycle("[Novelink] $abi <- $so (${so.length()} bytes)")
            }
        }

        if (anyMissing && !anyCopied) {
            logger.warn("[Novelink] 没有任何原生库被同步：APK 里不会有 jniLibs（Kotlin 侧仍可编译）。")
        }
        if (anyMissing) {
            logger.warn("[Novelink] 提示：先跑 scripts/build-android.ps1 或 cargo build --release --target <triple> -p kn-app。")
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
