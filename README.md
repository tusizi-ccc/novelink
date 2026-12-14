# Novelink

**专为安卓墨水屏阅读器设计的 [Novelia](https://novelia.cc) 第三方客户端。**

从书架到正文，Novelink 都按页显示。轻点屏幕或按实体翻页键就能往下读。笔画粗细、行距和中日双语排版在应用里调，前光、屏保和刷新模式沿用阅读器的系统设置。

**[下载 beta0.0.2 APK](https://github.com/tusizi-ccc/novelink/releases/download/beta0.0.2/Novelink-beta0.0.2.apk)**　·　[全部版本与更新记录](https://github.com/tusizi-ccc/novelink/releases)　·　[首次使用](#第一次在墨水屏上读书)

Android 7.0 及以上 · ARM64 / x86_64 · 约 18.1 MiB · GPL-3.0-or-later

> 当前为测试版，由社区独立维护，与 Novelia 官方无隶属关系。账号、在线书目和译文由 Novelia 提供。

## 为墨水屏设计的阅读体验

| 发现 Web 小说 | 搜索与筛选 | 文库小说 |
| :---: | :---: | :---: |
| <img src="docs/screenshots/poke3-discover.png" alt="文石 Poke3 上的发现页，单页列出五本 Web 小说" width="285"> | <img src="docs/screenshots/poke3-filters.png" alt="文石 Poke3 上的筛选页，已选站点用勾号和灰底标记" width="285"> | <img src="docs/screenshots/poke3-wenku.png" alt="文石 Poke3 上的文库列表，底部有上一页和下一页" width="285"> |

*文石 Poke3 · Android 10 · beta0.0.2 实机截图。右侧圆形悬浮按钮来自文石系统。*

- **按页找书，点按翻页。** 书目按屏幕可用高度分页，底部有「上一页」「下一页」。读正文时，点右侧看下一页，点左侧回到上一页，不必拖动长文找位置。
- **用明暗和形状区分状态。** 选中的栏目用灰底和粗边框标记，筛选项带勾号，书名前的标签直接写明「连载中」或「已完结」。按下按钮时，按钮本身会短暂反色。
- **让正文和日文原文各有层次。** 正文可以调字号、笔画粗细、行高和页边距。看中日对照时，还能单独缩小、调浅日文，保留清晰醒目的中文译文。
- **支持实体翻页键。** Novelink 识别 Android 标准的 `Page Down` 和 `Page Up`。如果设备允许自定义按键，可把前进、后退分别映射到这两个键值。

## 系统层面精简了什么

从 Kindle 移植到 Android 时，Novelink 移除了 Kindle 专属的屏保、刷新模式和锁屏密码设置，以及对应的系统调用。**应用负责排版和翻页，设备负责屏幕和锁屏。**「我的 → 设置」只保留阅读、显示、内容、网络四组。

| 要调整的内容 | 在哪里操作 |
| --- | --- |
| 字号、字重、行距、缩进、页边距 | Novelink → 我的 → 设置 → 阅读 |
| 夜间配色、操作提示 | Novelink → 我的 → 设置 → 显示。夜间模式只改变应用配色 |
| 全刷、局刷、刷新频率、残影清理 | 设备系统的墨水屏或应用优化设置，具体选项由机型决定 |
| 前光亮度、色温、自动旋转 | Android 系统或设备控制中心 |
| 锁屏密码、休眠屏保 | 设备系统设置。应用内已移除原有的「隐私」分组和独立锁屏设置 |
| 时间、电量、通知 | Android 原生状态栏。应用顶部不再重复绘制时钟和电量 |
| 搜索、登录时的键盘和候选词 | 当前 Android 输入法。收起键盘后，列表恢复到可用高度 |

**翻页时，应用实际做了什么？** Novelink 在内存中绘制灰度页面，再和上一帧比较。画面相同时跳过提交，只有一部分发生变化时，只把变化区域写入 Android 位图。例如点按按钮时，可以只更新按钮所在的区域。

这一步减少了应用重复写入的像素。墨水屏面板何时全刷、何时局刷，仍由设备系统决定。Novelink 不调用特定品牌的私有刷新接口。

<details>
<summary>查看 Android 实现和权限</summary>

- [画面比较](rust/crates/kn-ui/src/frame_cache.rs)与[位图提交](rust/crates/kn-platform/src/android/display.rs)分别处理变化区域和 Android 位图写入。
- Android 外壳使用框架自带的 Activity、View 和 EditText。系统状态栏、窗口尺寸和输入法通过标准 Android 接口处理，详见 [Android 接口说明](docs/ANDROID-ABI.md)。
- [应用清单](android/app/src/main/AndroidManifest.xml)只声明联网权限 `INTERNET`。书签、阅读偏好和缓存存放在应用私有目录，无需申请共享存储权限。

</details>

## 第一次在墨水屏上读书

1. **先找一本书。** 打开应用点「先逛逛」，进入「发现」浏览 Web 小说、文库小说和排行。搜索时用系统键盘的回车键提交。想一口气读完，可以在「筛选」里把类型设为「已完结」。
2. **把字调到看着舒服。** 打开章节，点屏幕中间调出菜单，用「A＋」「A－」调整字号。如果字够大但笔画偏淡，去「我的 → 设置 → 阅读」增加字体粗细。若翻过几页后仍看得见上一页的字迹，去设备系统调整刷新模式。
3. **遇到译文不通顺的地方。** 在支持切换的章节里，点屏幕中间，选「显示 → 中日双语对照」。原文太抢眼时，到「我的 → 设置 → 内容」调整日语字号和灰度，灰度值为 0 时最深。也可点「译源」切换有道、GPT、Sakura 或百度，实际选择取决于章节已有的译文。
4. **下次接着读。** 有阅读记录时，点书架顶部的续读卡片。点阅读菜单的书签按钮可以标记当前位置，长按可管理书签。想快速跳页，可以拖动阅读进度条。

### 书架、文库与离线阅读

- **云端收藏**　登录 Novelia 账号后，在书架切换「Web收藏」与「文库收藏」。长按书籍可以移动到其他收藏夹或移出收藏。Web 小说的云端阅读历史可在「我的 → 设置 → 内容」同步、暂停或恢复。
- **文库与插图**　下载过的 EPUB 可在「我的 → 本地书籍」里打开。点插图可全屏查看，用加减按钮缩放，放大后滑动查看细节。
- **离线阅读**　出门前先缓存要读的章节或下载卷册。「我的 → 设置 → 网络」里的离线模式只读取已有缓存，同时暂停更新检查。可在「我的 → 存储空间」查看和清理缓存。

<details>
<summary>也可以在普通安卓手机上使用，点击查看手机实机截图</summary>

| Web 小说 | 筛选条件 | 文库小说 |
| :---: | :---: | :---: |
| <img src="docs/screenshots/discover.png" alt="手机上的 Web 小说分页列表" width="235"> | <img src="docs/screenshots/filters.png" alt="手机上的来源和类型筛选" width="235"> | <img src="docs/screenshots/wenku.png" alt="手机上的文库小说列表" width="235"> |

</details>

## 安装与更新

- **首次安装**　前往 [Releases](https://github.com/tusizi-ccc/novelink/releases)，展开对应版本的 **Assets**，下载以 `.apk` 结尾的文件。安装包同时包含 `arm64-v8a` 和 `x86_64`，仅能运行 32 位应用的设备无法安装。
- **从 beta0.0.1 升级**　beta0.0.2 沿用相同包名和调试签名，可直接覆盖安装。请保留原应用，卸载会清除应用私有目录中的本地数据。
- **已安装 Kindlia**　两个应用可以共存。登录同一 Novelia 账号可查看云端收藏，旧应用的本地缓存和偏好不会自动迁移。
- **后续更新**　打开「我的 → 检查更新」。默认启动时也会查询一次 GitHub Releases，可在「我的 → 设置 → 内容」关闭「自动检查更新」。应用只提示新版本，下载和安装由你决定。

### 已验证的设备

| 设备 | 系统 | 实测情况 |
| --- | --- | --- |
| 文石 Poke3 · 墨水屏 | Android 10 | 游客阅读、翻页、阅读菜单、搜索和筛选。搜索返回后，发现页恢复为每页 5 本 |
| Motorola Edge 70 · 手机 | Android 16 | 登录后的书架、收藏与历史。搜索返回后，发现页恢复为每页 9 本 |

两台设备均完成了覆盖安装测试，各通过 160 项 ARM64 Rust 单元测试。上表的每页书目数来自测试时的窗口大小。x86_64 版本尚未在对应设备上实测。

反馈问题时，请附上设备型号、Android 版本、Novelink 版本和复现步骤。若遇到残影或闪烁，请说明设备使用的刷新模式，最好用另一台设备拍下屏幕。系统截图适合查看排版，但通常看不到面板上残留的字迹。发图前记得遮住私人信息。

## 从源码构建

<details>
<summary>Windows 构建步骤与项目结构</summary>

准备 JDK 21、Android SDK Platform 35、Build Tools 35.0.0、NDK 27.2.12479018、CMake 3.22.1 和 Rust。项目自带 Gradle Wrapper。

构建脚本使用 Windows 本机路径。先将 [构建脚本](scripts/build-android.ps1) 中的 `$JdkHome`、`$SdkRoot` 和 [Gradle 配置](android/gradle.properties) 中的 `org.gradle.java.home` 改为自己的安装路径。如有 `android/local.properties`，也请核对 `sdk.dir`。

在仓库根目录运行以下命令。

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1
```

默认编译两种架构，生成 `android/app/build/outputs/apk/debug/app-debug.apk`。可追加 `-Abi arm64-v8a` 只构建 ARM64，或追加 `-Release` 生成 `android/app/build/outputs/apk/release/app-release.apk`。当前两个变体都使用本机调试签名，自行构建的 APK 可能与发布版签名不同。

仅在 `rust/target/<目标架构>/release/` 已有对应的 `libnovelink_core.so` 时使用 `-SkipRust`。Gradle 的 `syncRustLibs` 会检查并复制所选架构的库。Android 图片解码使用 `image-webp`，构建时无需拉取 Kindle 平台子模块。

| 入口 | 负责的部分 |
| --- | --- |
| [android/](android/README.md) | Kotlin 外壳、系统输入法、触摸与按键、位图显示 |
| [kn-android](rust/crates/kn-android) · [kn-platform](rust/crates/kn-platform) | JNI 桥接、窗口尺寸和生命周期，详见 [Android 接口说明](docs/ANDROID-ABI.md) |
| [kn-app](rust/crates/kn-app) · [kn-net](rust/crates/kn-net) | 页面、书架、EPUB、阅读进度、网络和更新 |
| [kn-ui](rust/crates/kn-ui) · [kn-render](rust/crates/kn-render) · [kn-text](rust/crates/kn-text) | 控件、灰度渲染、字体栅格化、正文排版和分页 |

Android 包名为 `cc.novelia.novelink`，入口为 `MainActivity`。版本号由 [Rust 工作区配置](rust/Cargo.toml) 提供。

</details>

## 贡献者

[**tusizi-ccc**](https://github.com/tusizi-ccc) 维护 Novelink，确定安卓墨水屏版的功能取舍，提供测试设备并反馈实际阅读中的问题。阅读引擎和排版基础来自 [**mmnnwjw**](https://github.com/mmnnwjw) 的 Kindlia 与 KinNovel。

开发过程中使用了两款 AI 编程助手。

| AI 编程助手 | 参与的工作 |
| --- | --- |
| **DeepSeek** | 协助早期 Android 移植和 Novelink 首个测试版的开发 |
| **OpenAI Codex** | 协助精简设备控制、修复排版和搜索分页，在墨水屏与手机上回归测试，并整理文档和发布版本 |

[查看贡献说明与项目致谢](CREDITS.md)

## 项目来源与许可

Novelink 从 [mmnnwjw/Kindlia](https://github.com/mmnnwjw/Kindlia) 的 Android 移植版继续开发。Kindlia 复用了同一作者的 [KinNovel](https://github.com/mmnnwjw/KinNovel)。感谢 **mmnnwjw** 开源阅读引擎、排版、渲染和网络实现，也感谢 [Novelia](https://novelia.cc) 提供在线服务。

项目采用 [GPL-3.0-or-later](LICENSE) 许可。字体、素材及第三方组件详见 [致谢](CREDITS.md) 和 [Rust 依赖清单](docs/RUST-CREDITS.md)。
