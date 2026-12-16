# Novelink

**在安卓墨水屏上读 [Novelia](https://novelia.cc) 的 Web 小说和文库轻小说。**

Novelink 把找书和读书都做成了翻页操作。点一次「下一页」就能换一整页书目。打开正文后，点屏幕两侧或按实体键翻页。遇到整页插图，手指仍然可以落在同一个位置。

**[下载 beta0.0.3 APK](https://github.com/tusizi-ccc/novelink/releases/download/beta0.0.3/Novelink-beta0.0.3.apk)**　·　[版本记录](https://github.com/tusizi-ccc/novelink/releases)　·　[项目致谢](CREDITS.md)

Android 7.0 及以上　·　ARM64 / x86_64　·　约 18 MiB　·　GPL-3.0-or-later

> Novelink 是独立维护的第三方客户端，目前处于测试阶段。账号、在线书目和可用译文由 Novelia 提供。

| Web 小说 · 一页五本 | 筛选 · 勾选站点 | 文库 · 一页六本 |
| :---: | :---: | :---: |
| <img src="docs/screenshots/poke3-discover.png" width="280" alt="Poke3 上的 Web 小说列表，顶部是搜索、排序和筛选，底部是翻页按钮"> | <img src="docs/screenshots/poke3-filters.png" width="280" alt="Poke3 上的筛选页，已选站点带有勾号和灰底"> | <img src="docs/screenshots/poke3-wenku.png" width="280" alt="Poke3 上的文库大封面视图，三列两行，书名在封面下方"> |

*文石 Poke3 实机截图。Android 截图会保留原图色彩，Poke3 的黑白面板实际显示灰阶。右侧圆形悬浮按钮来自设备系统。*

## 为什么适合墨水屏

### 一次点按，换一页内容

在墨水屏上拖动长列表时，文字和封面会在移动中反复重绘。Novelink 按窗口剩余高度计算一页能放下多少本书，把「上一页」「下一页」固定在列表下方。收起键盘后，书目重新用满可用高度。

「发现」顶部的搜索框在 Web 小说和文库之间保持同一位置。Web 小说可以按更新、点击或相关度排序。文库点「视图」就能在列表和大封面之间切换。想多看几行书名用列表，想凭封面找书就切换到网格。

切换视图或旋转屏幕时，应用按原页第一本书的位置重新计算页码。例如每页 5 本的第 3 页从第 11 本开始，改成每页 6 本后会跳到第 2 页，第 11 本仍在眼前。点开详情再返回，刚才选择的视图也会保留。

### 黑白屏上也能看清选中了什么

- **看选项**　当前栏目有灰底和边框，筛选项有勾号。「已完结」「连载中」直接写在书名前。按下按钮时，按钮会短暂反色。
- **看正文**　字号合适但笔画偏细时，打开「我的 → 设置 → 阅读」增加字体粗细。行高、段间距、首行缩进和页边距可以分别调整。
- **看中日对照**　想突出中文译文，可以在「我的 → 设置 → 内容」减小日语字号、调浅日语灰度。灰度值为 0 时字色最深。

### 只把变化的区域写回 Android

点一下书签，页面上往往只有一个小图标发生变化。Novelink 会逐行比较新画面和上次提交的画面，把有变化的部分合并成几个矩形，再写入 Android 位图。画面完全相同时就跳过这次提交。

纯文字页用灰度绘制。遇到彩色封面或插图时，渲染器才为相关位图分配颜色通道。即使两张图亮度相同，颜色变化也会触发更新。黑白屏由设备转换为灰阶，手机和彩色墨水屏可以使用原图的颜色。

翻正文时，应用会在空闲时预先绘制相邻文字页。插图按显示尺寸解码，邻页预取受内存预算限制。文库只请求当前页需要的封面，缩略图和大封面分别按实际尺寸缓存。

**应用能减少重复写入的像素，面板何时全刷、何时局刷仍由设备决定。** 如果翻页后还能看到上一页的字迹，请在阅读器的系统设置里调整针对 Novelink 的刷新策略。不同机型提供的选项有所区别。

## 从 Kindle 到 Android，哪些地方变了

Novelink 沿用 [Kindlia](https://github.com/mmnnwjw/Kindlia) 的 Rust 阅读核心，用 Kotlin 接入 Android 的窗口、输入法、按键和应用生命周期。原来依赖 Kindle 的屏保、刷新模式、锁屏密码及对应调用已经移除。应用不调用特定阅读器品牌的私有刷新接口。

| 使用场景 | Android 上的处理方式 |
| --- | --- |
| 查看时间、电量和通知 | 保留系统状态栏，书页顶部不再重复绘制时钟和电量 |
| 搜索、登录和写评论 | 调用当前系统输入法，沿用常用键盘、拼音和候选词。搜索时按回车提交 |
| 旋转、分屏或弹出键盘 | 按可用窗口重新排版，给系统栏、屏幕开孔和输入法留出空间 |
| 使用实体翻页键 | 接收标准的 `Page Up` 和 `Page Down`。设备支持按键映射时，可将上一页、下一页分别映射到这两个键。音量键保留系统行为 |
| 调整前光、色温和刷新模式 | 使用阅读器的控制中心或系统设置。应用里的「夜间模式」只改变页面配色 |
| 休眠、屏保和解锁 | 沿用 Android 的安全与休眠设置，应用内不再单独设置锁屏密码 |
| 保存阅读数据 | 书签、偏好和缓存保存在应用私有目录。[应用清单](android/app/src/main/AndroidManifest.xml)只声明联网权限 `INTERNET` |

应用内设置集中在「我的 → 设置」的**阅读、显示、内容、网络**四组。换一台阅读器后，可以继续用熟悉的系统操作调节屏幕。

## 第一次使用

1. **找书。** 在欢迎页点「先逛逛」，进入「发现」搜索书名。想读完结作品，到 Web 小说的「筛选」里把类型设为「已完结」。找文库作品可以先点「分类」缩小范围。
2. **开始阅读。** Web 小说从目录进入章节。文库作品在详情页点「选卷」，下载后的 EPUB 可以从「我的 → 本地书籍」再次打开。
3. **调整译文。** 点书页中间打开菜单，在「译源」里选择章节已有的译文，在「显示」里切换中日双语对照。不同作品和章节的可选译源会有差异。
4. **离线带走。** 先缓存需要的章节或下载卷册，再到「我的 → 设置 → 网络」开启离线模式，试着打开要读的内容。离线期间只读已有缓存，并暂停更新检查。

| 想做什么 | 怎么操作 |
| --- | --- |
| 前后翻页 | 点左侧回到上一页，点右侧进入下一页，也可以左右滑动。整页插图和图文混排遵循相同手势 |
| 打开阅读菜单 | 点屏幕中间，或从页面顶部向下滑动 |
| 标记位置、管理书签 | 点阅读菜单中的书签按钮添加标记，长按按钮管理书签。长按一条书签可以删除 |
| 查看注释 | 点正文里的「注」 |
| 整理收藏 | 登录 Novelia 后，在书架切换 Web 收藏和文库收藏。长按书籍可以移动到其他收藏夹或移出 |
| 接着读 | 有阅读记录时，点书架顶部的续读卡片。Web 小说的云端阅读历史可在「设置 → 内容」管理 |

## 安装与更新

从 [GitHub Releases](https://github.com/tusizi-ccc/novelink/releases) 下载以 `.apk` 结尾的安装包，在设备上打开安装。一个安装包包含 `arm64-v8a` 和 `x86_64` 两种架构。仅支持 32 位应用的设备无法安装。

**从 beta0.0.2 升级请直接覆盖安装。** beta0.0.3 沿用包名 `cc.novelia.novelink` 和原调试签名。卸载会删除应用私有目录里的本地数据。如果系统提示签名冲突，先核对旧包来源，保留原应用。

已安装 Kindlia 的用户可以同时保留两个应用。登录同一 Novelia 账号可访问云端收藏，Kindlia 的本地缓存和偏好不会自动迁移。

在「我的 → 检查更新」可以手动查询新版本。启动时的自动检查可在「我的 → 设置 → 内容」关闭。下载和安装由用户决定。

<details>
<summary>核对 beta0.0.3 安装包与实机测试结果</summary>

`Novelink-beta0.0.3.apk` 的 SHA-256

```text
4eb3c1ed6c3961fd993564112dfe591c5e45b7e994059a51c7c2878af6579306
```

| 设备 | 系统 | 测试时的文库布局 |
| --- | --- | --- |
| 文石 Poke3 · 黑白墨水屏 | Android 10 | 竖屏列表每页 5 本，大封面每页 6 本 |
| Motorola Edge 70 · 手机 | Android 16 | 竖屏大封面每页 9 本，横屏每页 7 本 |

两台设备均从 beta0.0.2 覆盖升级，各通过 169 项 ARM64 Rust 测试。两台设备上安装的 APK 与发布包哈希一致。每页容量随窗口尺寸变化。x86_64 和彩色墨水屏尚未做对应实机验证。

| 手机上的 Web 小说 | 搜索与筛选 | 文库大封面 |
| :---: | :---: | :---: |
| <img src="docs/screenshots/discover.png" width="220" alt="手机上的 Web 小说列表"> | <img src="docs/screenshots/filters.png" width="220" alt="手机上的来源、类型和排序筛选"> | <img src="docs/screenshots/wenku.png" width="220" alt="手机上的文库大封面，每页九本"> |

</details>

## 开发与反馈

反馈问题时，请写明设备型号、Android 版本、Novelink 版本、复现步骤和预期结果。排版问题可以附系统截图。遇到残影或闪烁，请注明设备的刷新模式，尽量用另一台设备拍摄屏幕。分享前请遮住账号等个人信息。

<details>
<summary>从 Windows 构建 Android 安装包</summary>

准备 JDK 21、Android SDK Platform 35、Build Tools 35.0.0、NDK 27.2.12479018、CMake 3.22.1 和 Rust。项目包含 Gradle Wrapper。

按本机路径调整 [构建脚本](scripts/build-android.ps1) 中的 `$JdkHome`、`$SdkRoot` 和 [Gradle 配置](android/gradle.properties) 中的 `org.gradle.java.home`。如果有 `android/local.properties`，也请核对 `sdk.dir`。

在仓库根目录执行

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\build-android.ps1
```

脚本默认重编两种架构的 Rust 原生库，再生成 `android/app/build/outputs/apk/debug/app-debug.apk`。只构建 ARM64 时可加 `-Abi arm64-v8a`。修改 Rust 源码后需要重编对应原生库。自行构建的安装包可能与已发布版本签名不同。

| 想了解的实现 | 源码入口 |
| --- | --- |
| Android 窗口、输入法和实体键 | [Kotlin 外壳](android/README.md) · [JNI 接口约定](docs/ANDROID-ABI.md) |
| 页面差分与 Android 位图提交 | [帧缓存](rust/crates/kn-ui/src/frame_cache.rs) · [Android 显示](rust/crates/kn-platform/src/android/display.rs) |
| 图像解码、缩放与色彩 | [解码器](rust/crates/kn-render/src/image.rs) · [位图合成](rust/crates/kn-render/src/bitmap.rs) |
| 章节排版、翻页与缓存 | [文本引擎](rust/crates/kn-text) · [阅读页](rust/crates/kn-app/src/pages/reader.rs) |
| 文库视图和分页 | [文库页面](rust/crates/kn-app/src/pages/cloud.rs) · [网格绘制](rust/crates/kn-app/src/pages/cloud/view.rs) |

</details>

## 来源、贡献与许可

Novelink 由 [tusizi-ccc](https://github.com/tusizi-ccc) 维护，基于 [mmnnwjw/Kindlia](https://github.com/mmnnwjw/Kindlia) 的 Android 移植版继续开发。感谢 [mmnnwjw](https://github.com/mmnnwjw) 开源 Kindlia 与 [KinNovel](https://github.com/mmnnwjw/KinNovel)，为本项目提供阅读、排版、渲染、EPUB 解析和网络实现。

**DeepSeek** 参与了早期 Android 移植和首个测试版开发。**OpenAI Codex** 协助精简设备设置、适配 Android 交互、改进排版和彩色渲染，并参与双机测试与发布。

项目采用 [GPL-3.0-or-later](LICENSE) 许可。更多来源与第三方组件见[完整致谢](CREDITS.md)和 [Rust 依赖清单](docs/RUST-CREDITS.md)。
