# Novelink Android 外壳（Kotlin + Gradle）

应用版本 **beta0.0.1**（包名 `cc.novelia.novelink`）。

纯原生 Android 外壳：**只有 Android 框架 API**，没有 Compose / AppCompat / Material / 任何第三方依赖。
Rust 核心 `libnovelink_core.so` 由 Rust 侧单独编译，这里只负责搬进 `jniLibs` 并打包。

接口契约见 [`docs/ANDROID-ABI.md`](../docs/ANDROID-ABI.md)（**唯一**依据，改动前先改实现）。

## 版本矩阵（已验证通过）

| 组件 | 版本 |
| --- | --- |
| Gradle | 8.9（wrapper） |
| AGP | 8.7.3 |
| Kotlin 插件 | 2.0.21 |
| JDK | Temurin 21.0.13.1+2（`D:\jdk21\jdk-21.0.13.1+2`） |
| compileSdk / targetSdk | 35 |
| minSdk | 24 |
| Build Tools | 35.0.0 |
| NDK | 27.2.12479018 |
| Java / Kotlin target | 17 |

## 直接构建

```bat
cd android
gradlew.bat :app:assembleDebug
```

不需要预先设置 `JAVA_HOME`：`gradlew.bat` 在 `JAVA_HOME` 为空时回落到上面那个 JDK 21 路径
（外部已设置则完全不干预），`gradle.properties` 里的 `org.gradle.java.home` 再把守护进程钉到 JDK 21。

SDK 位置写在 `local.properties`（`sdk.dir=D:/AndroidSDK`）。

## 产物

- Debug：`android/app/build/outputs/apk/debug/app-debug.apk`
- Release：`android/app/build/outputs/apk/release/app-release.apk`（用默认 debug 签名）

## 与 Rust 的衔接

`app/build.gradle.kts` 里的 `syncRustLibs` 会把

```
rust/target/<rust-target>/release/libnovelink_core.so
```

复制到 `app/src/main/jniLibs/<abi>/`：

| Android ABI | Rust target |
| --- | --- |
| `arm64-v8a` | `aarch64-linux-android` |
| `x86_64` | `x86_64-linux-android` |

**源文件不存在时只警告、不让构建失败**，所以没有 `.so` 的机器上也能先单独验证 Kotlin/Gradle 侧。
该任务挂着 `preBuild` 依赖，并且每次都会重新执行，保证缺库警告不被 Gradle 的 UP-TO-DATE 吞掉。

## 一键全流程

```powershell
# 编 Rust（两个 ABI）+ 打 debug APK
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1

# 只编 arm64，打 release
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1 -Abi arm64-v8a -Release

# 跳过 cargo，直接打包现有 .so
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1 -SkipRust
```

脚本会设置 `JAVA_HOME`、`CC_<target>`/`AR_<target>`/`CARGO_TARGET_<TARGET>_LINKER`，
并把 `TMP`/`TEMP` 指到 `Novelink-Android\build-tmp`（否则 `AWS-LC` 的 C 编译会 `Permission denied`）。

> 本机 `ExecutionPolicy` 是 `Restricted`，直接 `.\scripts\build-android.ps1` 会被拒绝，
> 需要像上面那样用 `-ExecutionPolicy Bypass -File` 调用。

## 源码结构

```
app/src/main/java/cc/novelia/novelink/
├── NovelinkNative.kt    # Kotlin → Rust，12 个 external fun（逐字对应契约 §1）
├── NovelinkBridge.kt    # Rust → Kotlin，5 个 @JvmStatic（契约 §2）
├── NovelinkView.kt      # 自绘 View：ARGB_8888 Bitmap 通路、触摸、按键
└── MainActivity.kt     # 生命周期、系统通知栏和键盘避让、隐藏 EditText 承接系统 IME
```

### 几个刻意的取舍

- **Manifest 不写 `configChanges`**：旋转/分屏让系统重建 Activity（简单可靠）。
  Rust 侧处理尺寸；Kotlin 侧用进程级 `@Volatile` 标记保证 `nativeInit` 只跑一次、
  `nativeStart` 只调一次，`nativeSize` 只在像素尺寸变化时调。
- 返回键、菜单键和 Page Up / Page Down 交给 Rust。音量键保留系统行为。
- 1dp EditText 承接输入法。API 24–29 由 adjustResize 调整视口，API 30 以上使用 WindowInsets。
- `showKeyboard` 的 `sensitive` 参数（密码 / 反代密钥）与原生库必须同时更新，否则 JNI 签名不匹配。
- 版本号同时出现在两处：`app/build.gradle.kts` 的 `versionName`（APK 元数据）
  与 `rust/crates/kn-app/src/update.rs` 的 `APP_VERSION`（界面显示与更新比较）。
- **图标**：纯 XML vector（`mipmap-anydpi-v26` 自适应 + `mipmap-anydpi` 兜底），不引用任何 png。
