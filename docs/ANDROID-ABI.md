# Novelink Android / Rust 接口契约

本文件是 Kotlin 外壳与 Rust 核心之间**唯一的**约定。两侧都必须严格按此实现；
改动这里之前先改实现，不要各自发明。

- 包名：`cc.novelia.novelink`
- 原生库名：`novelink_core`（`System.loadLibrary("novelink_core")` → `libnovelink_core.so`）
- ABI：`arm64-v8a`、`x86_64`
- `minSdk 24` / `compileSdk 35` / `targetSdk 35`

## 1. Kotlin → Rust（`NovelinkNative` 的 external 方法）

Rust 侧导出符号：

```
Java_cc_novelia_novelink_NovelinkNative_nativeInit
Java_cc_novelia_novelink_NovelinkNative_nativeSetBitmap
Java_cc_novelia_novelink_NovelinkNative_nativeStart
Java_cc_novelia_novelink_NovelinkNative_nativeStop
Java_cc_novelia_novelink_NovelinkNative_nativePause
Java_cc_novelia_novelink_NovelinkNative_nativeResume
Java_cc_novelia_novelink_NovelinkNative_nativeSize
Java_cc_novelia_novelink_NovelinkNative_nativeTouch
Java_cc_novelia_novelink_NovelinkNative_nativeKey
Java_cc_novelia_novelink_NovelinkNative_nativeTextChanged
Java_cc_novelia_novelink_NovelinkNative_nativeEditorKey
Java_cc_novelia_novelink_NovelinkNative_nativeImeVisible
```

方法签名（Kotlin 写法）：

```kotlin
object NovelinkNative {
    init { System.loadLibrary("novelink_core") }
    /// filesDir 持久目录(cache 子目录在内部创建)；返回是否初始化成功
    external fun nativeInit(filesDir: String, cacheDir: String,
                            width: Int, height: Int, dpi: Int, sdk: Int): Boolean
    /// 把 View 要画的 Bitmap 交给 Rust（ARGB_8888，尺寸 = 内容 View 像素）
    external fun nativeSetBitmap(bitmap: android.graphics.Bitmap)
    /// 启动 UI 线程（立即返回；Rust 在自带线程里跑主循环）
    external fun nativeStart()
    /// 退出应用：停主循环
    external fun nativeStop()
    /// Activity.onPause / onResume
    external fun nativePause()
    external fun nativeResume()
    /// 窗口像素尺寸变化（旋转/分屏；首帧前必须调用一次）
    external fun nativeSize(width: Int, height: Int)
    /// 触摸。action: 0=DOWN, 1=MOVE, 2=UP, 3=CANCEL；坐标 = 内容 View 局部像素，已含多点主触点
    external fun nativeTouch(action: Int, x: Float, y: Float, timeMs: Long)
    /// 物理/系统按键。code: "back" | "page_forward" | "page_back" | "menu"
    external fun nativeKey(code: String, pressed: Boolean)
    /// 输入法提交后的完整文本与光标位置（单行，替换语义）
    external fun nativeTextChanged(text: String, cursor: Int)
    /// 输入法/软键盘上的非文本动作。cmd: "enter" | "backspace" | "left" | "right"
    external fun nativeEditorKey(cmd: String)
    /// 软键盘高度（像素）与是否可见；仅记录状态，不触发前台事件
    external fun nativeImeVisible(visible: Boolean, heightPx: Int)
}
```

## 2. Rust → Kotlin（`NovelinkBridge` 的静态方法）

Rust 通过 JNI 静态调用，类名必须是 `cc/novelia/novelink/NovelinkBridge`：

```kotlin
object NovelinkBridge {
    @JvmStatic fun requestRender()                       // View.invalidate()
    @JvmStatic fun showKeyboard(show: Boolean, text: String, selection: Int, sensitive: Boolean)
    @JvmStatic fun isKeyboardVisible(): Boolean
    @JvmStatic fun utcOffsetSeconds(): Int               // 本地时区相对 UTC 的秒数
    @JvmStatic fun openReleases()                        // 系统打开固定的项目发布页
    @JvmStatic fun finishApp()                           // Activity.finish()
}
```

## 3. 像素通路

系统状态栏始终可见。尺寸和触摸均相对 NovelinkView 的内容区，Rust 不再预留系统栏高度。
API 24–29 使用普通非全屏窗口与 adjustResize，API 30 以上用 WindowInsets 对系统栏、挖孔和 IME 取各边最大值。

1. Kotlin 创建 `Bitmap.createBitmap(w, h, ARGB_8888)` 交给 `nativeSetBitmap`。
2. Rust 用 `AndroidBitmap_lockPixels` 写入 RGBA_8888 像素。彩色封面和插图保留 RGB，透明部分先合成到白底。纯灰度像素 v 写作 `[v, v, v, 255]`。黑白屏的最终灰阶由 Android 和设备处理。
   渲染器仅在出现彩色内容时分配 RGB 通道。局部差分比较三个通道，等亮异色的替换也会触发更新。
3. 每帧只锁定一次 Bitmap，按实际 stride 写入变化区域。解锁后调用 `NovelinkBridge.requestRender()`；`NovelinkView.onDraw` 把该 Bitmap
   画满 View（硬件加速或软件均可，保持 `isFilterBitmap = false`）。

## 4. 线程与生命周期

- 首帧由 View 完成布局并调用 `nativeSetBitmap` 和 `nativeSize`，在首次绘制前启动主循环。Rust 在 `nativeStart()` 内部新建线程跑 UI 主循环；`nativeStart` 立即返回。
- `nativePause()` → Rust 视为进入后台：落盘进度、暂停重绘、释放输入。
- `nativeResume()` → Rust 恢复重绘并整屏重来。
- `nativeStop()` 请求主循环退出（不阻塞等待）。
- 触摸/按键/文本事件允许从任意线程调用，Rust 侧自行排队并唤醒主循环。

## 5. 输入法

- 应用**不再内置**输入法。文本输入走系统 IME。
- 页面打开编辑器时调用 `showKeyboard(true, text, selection, sensitive)`，关闭时传入空文本。第四个参数供密码和反代密钥使用。即使用户切换密码可见性，系统编辑器仍为密码类型。
- 光标在 JNI 边界按 Unicode 码点计数，Kotlin 在 EditText 一侧转换 UTF-16 偏移。删除和方向键由系统原生处理，再通过 nativeTextChanged 同步全文与光标。回车由 OnEditorActionListener 提交。
- 键盘高度仅供查询。实际排版以 nativeSize 为准，避免重复扣高、遮住输入框或把键盘事件误当作应用回前台。

## 6. 系统边界

设备亮度、色温、锁屏、屏保、截图、自动旋转和面板刷新策略由 Android 负责。应用仅处理内容区内的输入、排版、颜色和像素。Manifest 只申请 INTERNET。窗口尺寸变化会取消进行中的手势，尺寸相同但更换位图也会重新提交完整画面。
