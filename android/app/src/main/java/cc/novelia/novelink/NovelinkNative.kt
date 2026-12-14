package cc.novelia.novelink

/**
 * Kotlin → Rust 的唯一通道。方法名/签名与 `docs/ANDROID-ABI.md` §1 **逐字**一致；
 * Rust 侧导出的 JNI 符号是 `Java_cc_novelia_novelink_NovelinkNative_<method>`。
 *
 * 线程约定（见契约 §4）：触摸/按键/文本事件可以从任意线程调用，Rust 侧自行排队；
 * 其余生命周期方法都从主线程调用。
 */
object NovelinkNative {

    init {
        System.loadLibrary("novelink_core")
    }

    /// filesDir 持久目录(cache 子目录在内部创建)；返回是否初始化成功
    external fun nativeInit(
        filesDir: String,
        cacheDir: String,
        width: Int,
        height: Int,
        dpi: Int,
        sdk: Int,
    ): Boolean

    /// 把 View 要画的 Bitmap 交给 Rust（ARGB_8888，尺寸 = 屏幕像素）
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

    /// 触摸。action: 0=DOWN, 1=MOVE, 2=UP, 3=CANCEL；坐标 = 屏幕像素，已含多点主触点
    external fun nativeTouch(action: Int, x: Float, y: Float, timeMs: Long)

    /// 物理/系统按键。code: "back" | "page_forward" | "page_back" | "menu"
    external fun nativeKey(code: String, pressed: Boolean)

    /// 输入法提交后的完整文本与光标位置（单行，替换语义）
    external fun nativeTextChanged(text: String, cursor: Int)

    /// 输入法/软键盘上的非文本动作。cmd: "enter" | "backspace" | "left" | "right"
    external fun nativeEditorKey(cmd: String)

    /// 软键盘高度（像素）与是否可见；用于把页面视口缩到键盘上方
    external fun nativeImeVisible(visible: Boolean, heightPx: Int)
}
