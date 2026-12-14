# Novelink

Novelia（轻小说机翻机器人）的第三方 Android 客户端。

Novelink 是 [Kindlia](https://github.com/mmnnwjw/Kindlia) 的 fork：Rust 核心的渲染、
排版、EPUB 解析、网络与业务逻辑沿用上游，Android 原生外壳在上游移植版基础上改名。
本项目在此之上调整了版本线、把更新检查接到本仓库的 GitHub Releases，并继续开发。

- 当前版本：**beta0.0.2**
- 仓库：<https://github.com/tusizi-ccc/novelink>
- 上游：<https://github.com/mmnnwjw/Kindlia>（作者 **mmnnwjw**）
- 许可：**GPL-3.0-or-later**（与上游一致）
- 致谢：详见 [`CREDITS.md`](CREDITS.md)

> Novelink / Kindlia 都是 Novelia 的**第三方**客户端，与官方无隶属关系。

## 特性

- **书架**：Web 收藏与文库收藏分栏，收藏夹管理、排序、分页，本地 EPUB 一并列出。
- **阅读**：立即模式渲染 + 像素差分重画；点按/滑动翻页、系统返回键接管页面栈、
  Page Up / Page Down 翻页；菜单内快捷切换译源与双语显示；进度条跳页。
- **版面**：正文字号、字体粗细、行高、段间距、页边距、首行缩进；阅读字体可选系统字体或导入字体，支持 WOFF2。
- **翻译**：原文/译文独立开关，日语字号与灰度单独调节；按偏好优选有道 / GPT / Sakura / 百度。
- **发现与搜索**：多来源筛选、榜单、搜索历史词条。
- **文库与 EPUB**：卷册下载状态、断点续传、章内跳转、插图查看与「原图」下载。
- **本地数据**：阅读进度、书签、阅读统计、存储空间统计与清理；崩溃日志留在本地。
- **更新检查**：向本仓库的 GitHub Releases 查询新版本，只提示不自动安装。

## 下载

已发布版本可在 Releases 查看。本地构建的版本可能更高。

<https://github.com/tusizi-ccc/novelink/releases>

产物是双架构（`arm64-v8a` + `x86_64`）的 debug 签名 APK。沿用同一签名覆盖安装即可，
同包名升级保留阅读偏好、登录会话与书架。旧版 Kindlia 的包名不同，与 Novelink 各自保存数据。

## 系统要求

| 项目 | 值 |
| --- | --- |
| 最低版本 | Android 7.0（API 24） |
| 目标版本 | API 35 |
| ABI | `arm64-v8a`、`x86_64` |
| 权限 | 仅 `INTERNET` |
| 存储 | 全部数据落在应用私有目录，不申请存储权限 |

## 构建

需要 **JDK 21**、**Android SDK**（platform 35、build-tools 35.0.0）、
**NDK 27.2.12479018**、**CMake 3.22.1** 与 Rust（含 `aarch64-linux-android`、
`x86_64-linux-android` target）。

一键构建（Rust 原生库 + Gradle 打包）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1

# 只编某个 ABI / 打 release 变体：
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1 -Abi arm64-v8a -Release

# 跳过 cargo，直接用已有的 .so 打包：
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1 -SkipRust
```

脚本会自己设置 `JAVA_HOME`、`CC_<target>` / `AR_<target>` / `CARGO_TARGET_<TARGET>_LINKER`，
并把 `TMP`/`TEMP` 指到工程内的 `build-tmp`（否则 AWS-LC 的 C 编译会 `Permission denied`）。
在 `ExecutionPolicy` 为 `Restricted` 的机器上，直接 `.\scripts\build-android.ps1` 会被拒绝，
需要像上面那样用 `-ExecutionPolicy Bypass -File` 调用。

已有当前版本的原生库时可单独打包。

```bat
cd android
gradlew.bat :app:assembleDebug
```

`syncRustLibs` 会检查原生库是否齐全，缺少任一目标 ABI 的库将中止打包。

### 关于 `rust/third_party`

上游把 libwebp 与 FBInk 作为 git 子模块放在 `rust/third_party/`。Android 构建**不需要**它们：
`kn-render/build.rs` 只在 `target_os = "linux"`（Kindle 主机预览）时才编译 libwebp 解码器，
Android 目标走纯 Rust 的 `image-webp`；FBInk 只服务于 Kindle 的墨水屏通路。
因此本仓库的 `rust/third_party/` 是空的，`cargo build --target *-linux-android` 不受影响。

## 产物

| 项目 | 值 |
| --- | --- |
| Debug APK | `android/app/build/outputs/apk/debug/app-debug.apk` |
| Release APK | `android/app/build/outputs/apk/release/app-release.apk`（默认 debug 签名） |
| 包名 / 入口 | `cc.novelia.novelink` / `MainActivity` |
| 原生库 | `libnovelink_core.so`（Rust，两个 ABI 都在 `lib/<abi>/` 内） |
| 依赖 | **零第三方 Android 依赖**（无 AndroidX / AppCompat / Compose / Material） |

## 架构

```
MainActivity (android.app.Activity, 无 AndroidX)
  ├─ NovelinkView       自绘 View：持有一块 ARGB_8888 Bitmap，onDraw 直接贴到屏幕
  └─ 隐藏 EditText      承接系统输入法（1dp、alpha 0.01、非 GONE）

        │ JNI（12 个 native 方法，见 docs/ANDROID-ABI.md）
        ▼
kn-android（cdylib = libnovelink_core.so）
  └─ kn_ui::run  ← 跑在 Rust 自己的 "novelink-ui" 线程上，绝不占 Android 主线程
        ├─ kn-app        页面 / EPUB / 网络 / 进度 / 更新检查
        ├─ kn-ui         页面栈、立即模式渲染、像素差分、按下反馈
        ├─ kn-render     L8 位图、字体栅格化、图片解码
        └─ kn-platform   平台层（Android 实现）
              ├─ android::display   灰度 → ARGB8888 写进 Bitmap（AndroidBitmap_lockPixels）
              ├─ input              MotionEvent/KeyEvent → 手势识别（纯逻辑）
              ├─ android::power     Activity.onPause/onResume + 窗口尺寸
              ├─ android::bridge    JNI 回调（缓存 class/methodID）
              ├─ android::logcat    日志走 logcat
              └─ android::runtime   事件总线（Condvar，无 fd）
```

事件流：

```
Kotlin 任意线程 ──nativeTouch/Key/TextChanged──▶ kn-platform 事件总线
                                                      │ Condvar
Rust UI 线程 ◀──wait_for_events──┘
   ├─ Touch  → InputReader（View 内容区坐标）→ Gesture → 页面
   └─ Editor → 页面里的 TextEditor（系统输入法文本/光标/回车）
Rust UI 线程 ──present──▶ 写 Bitmap ──▶ NovelinkBridge.requestRender() ──▶ View.invalidate()
```

## 更新检查

「我的 → 检查更新」或「关于 → 检查更新」会查询

```
https://api.github.com/repos/tusizi-ccc/novelink/releases
```

只读公开数据（不带账号、Cookie、书名或阅读路径），**只提示、不自动下载、不自动安装**。
启动时会自动查一次，可在「设置 → 内容 → 自动检查更新」关掉；同一个版本只提示一次。离线模式暂停检查。点击「打开发布页」会调用系统浏览器。

版本比较是保守的：远端版本必须严格高于本地才会提示。预发布写法（`beta0.0.1`）会先规范化成
`0.0.1` + `beta` 再比较，因此 `beta0.0.1` 与 `0.0.1` 视为同一版本线的预发布/正式版关系。

## 真机测试

在 Poke3（Android 10）和 Motorola Edge 70（Android 16）上分别从 beta0.0.1 覆盖升级，检查启动、关于、更新检查和系统浏览器跳转。手机验证了已登录书架、收藏和历史。Poke3 验证了离线检查与游客阅读、翻页及菜单。Kindlia 和 Novelink 各自保存数据。

每台设备均通过 159 项 ARM64 Rust 单元测试，覆盖业务、网络、平台、界面、渲染和排版。未实测 x86_64 设备。

## 目录

```
novelink/
├── android/               Gradle 工程（AGP 8.7.3 / Gradle 8.9 / JDK 21）
│   └── app/src/main/
│       ├── java/cc/novelia/novelink/  MainActivity / NovelinkView / NovelinkNative / NovelinkBridge
│       └── AndroidManifest.xml
├── rust/                  Rust workspace
│   └── crates/{kn-app,kn-ui,kn-platform,kn-render,kn-text,kn-net,kn-android}
├── scripts/build-android.ps1
├── docs/ANDROID-ABI.md    Kotlin ↔ Rust 契约
├── CREDITS.md             致谢与第三方组件
└── LICENSE                GPL-3.0
```

## 许可与致谢

本项目以 **GPL-3.0-or-later** 发布，与上游 Kindlia 一致。完整文本见 [`LICENSE`](LICENSE)。

特别感谢 **mmnnwjw** 以 GPL-3.0-or-later 发布
[Kindlia](https://github.com/mmnnwjw/Kindlia)——正是这个许可让本项目可以 fork、改名并继续分发。
第三方组件与素材的清单见 [`CREDITS.md`](CREDITS.md)。

按照 GPL-3.0-or-later 的要求，分发本项目的修改版本时请同样提供完整源代码。
