package cc.novelia.novelink

import java.util.TimeZone

/**
 * Rust → Kotlin 的唯一通道。Rust 通过 JNI 静态调用 `cc/novelia/novelink/NovelinkBridge`
 * 的 **static** 方法，因此每个方法都必须是 `@JvmStatic`，并且只能操作可空的弱引用式句柄
 * （Activity 可能还没建好，或者已经销毁）—— 所有方法内部都做空判断，绝不抛异常给 Rust。
 *
 * 见 `docs/ANDROID-ABI.md` §2。
 */
object NovelinkBridge {

    /** 当前前台 Activity；由 MainActivity 在 onCreate/onDestroy 里置位/清空。 */
    @Volatile
    var activity: MainActivity? = null

    /** 当前自绘 View（负责 invalidate 与键盘态）。 */
    @Volatile
    var view: NovelinkView? = null

    /** IME 可见状态，由 MainActivity 的全局布局监听维护。 */
    @Volatile
    private var keyboardVisible: Boolean = false

    internal fun setKeyboardVisible(visible: Boolean) {
        keyboardVisible = visible
    }

    // ---------------------------------------------------------------- 渲染

    /** Rust 写完一块像素后调用。 */
    @JvmStatic
    fun requestRender() {
        view?.requestRender()
    }

    // ---------------------------------------------------------------- 输入法

    /**
     * Rust 请求弹出/收起系统输入法。`text`/`selection` 是该输入框的当前全文与光标，
     * 单行、替换语义（见契约 §5）。
     */
    @JvmStatic
    fun showKeyboard(show: Boolean, text: String, selection: Int, sensitive: Boolean) {
        activity?.showKeyboardFromNative(show, text, selection, sensitive)
    }

    @JvmStatic
    fun isKeyboardVisible(): Boolean = keyboardVisible

    /** 本地时区相对 UTC 的秒数（东区为正）。 */
    @JvmStatic
    fun utcOffsetSeconds(): Int {
        return try {
            TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
        } catch (_: Throwable) {
            0
        }
    }

    // Always open the project's fixed HTTPS URL, never a URL supplied by release notes.
    @JvmStatic
    fun openReleases() {
        val act = activity ?: return
        act.runOnUiThread {
            if (act.isFinishing || act.isDestroyed) return@runOnUiThread
            val url = android.net.Uri.parse("https://github.com/tusizi-ccc/novelink/releases")
            try {
                act.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, url))
            } catch (_: android.content.ActivityNotFoundException) {
                android.widget.Toast.makeText(act, "未找到可打开链接的浏览器", android.widget.Toast.LENGTH_LONG).show()
            } catch (_: SecurityException) {
                android.widget.Toast.makeText(act, "系统不允许打开浏览器", android.widget.Toast.LENGTH_LONG).show()
            }
        }
    }

    @JvmStatic
    fun finishApp() {
        val act = activity ?: return
        act.runOnUiThread {
            try {
                act.finish()
            } catch (_: Throwable) {
            }
        }
    }

}
