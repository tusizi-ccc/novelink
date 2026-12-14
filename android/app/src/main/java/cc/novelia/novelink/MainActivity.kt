package cc.novelia.novelink

import android.app.Activity
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.util.Log
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout

/**
 * 唯一的 Activity：一块铺满的 [NovelinkView] + 一个 1x1 透明的 [EditText] 承接系统 IME。
 *
 * 无 AppCompat / 无 AndroidX —— 只用 `android.app.Activity` 与平台视图，由系统显示时间、电量与通知。
 *
 * Activity 会在旋转/分屏时被系统重建（Manifest 里**没有** configChanges）：Rust 侧负责
 * 处理尺寸变化，这里保证 `nativeInit` 只真正初始化一次、`nativeSize` 只在像素尺寸变化时调。
 */
class MainActivity : Activity() {

    private lateinit var rootLayout: FrameLayout
    private lateinit var surfaceView: NovelinkView
    private lateinit var imeInput: EditText
    private var layoutListener: ViewTreeObserver.OnGlobalLayoutListener? = null

    /** 上一次测到的 IME 高度，避免每次都回调 Rust。 */
    private var lastImeHeight = -1
    private var lastImeVisible = false

    /** 正在把 Rust 给的文本写进 EditText 时置位，TextWatcher 里据此忽略回环。 */
    @Volatile
    private var syncing = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        NovelinkBridge.activity = this

        rootLayout = FrameLayout(this).apply {
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        }

        surfaceView = NovelinkView(this).apply {
            layoutParams = FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
            isFocusableInTouchMode = true
        }
        rootLayout.addView(surfaceView)

        imeInput = buildHiddenInput()
        rootLayout.addView(imeInput)

        setContentView(rootLayout)

        configureSystemBars()

        NovelinkBridge.view = surfaceView
        surfaceView.requestFocus()

        installImeWatcher()

        // 初始化 JNI 后先让 View 完成布局。nativeSize 会把扣除系统栏后的内容区尺寸
        // 写入状态，首页即可按真实可用高度请求收藏分页。
        val metrics = resources.displayMetrics
        if (!initOnce(metrics.widthPixels, metrics.heightPixels)) {
            Log.w(TAG, "nativeInit 失败，跳过 nativeStart")
            return
        }
        surfaceView.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                if (surfaceView.currentBitmap() == null) return true
                surfaceView.viewTreeObserver.removeOnPreDrawListener(this)
                if (isFinishing || isDestroyed) return true
                synchronized(InitLock) {
                    if (!started) {
                        NovelinkNative.nativeStart()
                        started = true
                    }
                }
                return true
            }
        })
    }

    // Android 10 及以下由非全屏窗口和 adjustResize 处理。新系统按实际遮挡布局，
    // 包括 Android 15 强制的 edge-to-edge，避免键盘和状态栏重复扣高。
    @Suppress("DEPRECATION")
    private fun configureSystemBars() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        window.setDecorFitsSystemWindows(false)
        window.insetsController?.apply {
            show(WindowInsets.Type.statusBars())
            val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            setSystemBarsAppearance(light, light)
        }
        rootLayout.setOnApplyWindowInsetsListener { view, insets ->
            val safe = insets.getInsets(WindowInsets.Type.systemBars() or
                WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
            view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
            insets
        }
        rootLayout.requestApplyInsets()
    }

    // ------------------------------------------------------------ 隐藏输入框

    private fun buildHiddenInput(): EditText {
        return object : EditText(this) {
            override fun onSelectionChanged(start: Int, end: Int) {
                super.onSelectionChanged(start, end)
                if (!syncing && hasFocus() && start == end && start >= 0) {
                    val value = text?.toString() ?: return
                    NovelinkNative.nativeTextChanged(value, value.codePointCount(0, start.coerceAtMost(value.length)))
                }
            }
        }.apply {
            // 1x1dp、几乎没有视觉痕迹：用户看不见，但它是真正的可聚焦 Editor。
            //
            // 注意：不能用 alpha = 0 —— 系统会认为控件不可见（View.isShown() 为 false），
            // IME 就只给一个 BaseInputConnection 兜底（dumpsys 里 mServedView=null），
            // 文本根本进不来。同理不能设 GONE/INVISIBLE。
            layoutParams = FrameLayout.LayoutParams(dpToPx(1), dpToPx(1), Gravity.TOP or Gravity.START)
            alpha = 0.01f
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
            setTextColor(android.graphics.Color.TRANSPARENT)
            // 光标也隐藏，避免那个 1x1 角落里闪一个光标。
            isCursorVisible = false
            isSaveEnabled = false
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            setPadding(0, 0, 0, 0)
            isSingleLine = true
            inputType = InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_FULLSCREEN
            isFocusable = true
            isFocusableInTouchMode = true
            //  growth: 不能是可滚动的多行；单行已经设过，这里保证不会把整个窗口顶上去。
            setHorizontallyScrolling(true)
            // 不把内容暴露给无障碍服务（无谓的朗读）。API 26+ 才有这个属性。
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                imeOptions = imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
            }
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                override fun afterTextChanged(s: Editable?) {
                    // Rust 自己写进来的文本不要再打回 Rust，否则会把 IME 组合串掐断。
                    if (syncing) return
                    val text = s?.toString() ?: return
                    val cursor = text.codePointCount(0, selectionStart.coerceIn(0, text.length))
                    NovelinkNative.nativeTextChanged(text, cursor)
                }
            })

            setOnEditorActionListener { _, actionId, event ->
                val isEnter = actionId == EditorInfo.IME_ACTION_DONE ||
                    actionId == EditorInfo.IME_ACTION_GO ||
                    actionId == EditorInfo.IME_ACTION_SEND ||
                    actionId == EditorInfo.IME_ACTION_NEXT ||
                    actionId == EditorInfo.IME_ACTION_SEARCH ||
                    actionId == EditorInfo.IME_NULL ||
                    (event != null && event.keyCode == KeyEvent.KEYCODE_ENTER)
                if (isEnter) {
                    if (event == null || event.action == KeyEvent.ACTION_DOWN) NovelinkNative.nativeEditorKey("enter")
                    true
                } else {
                    false
                }
            }

            // 删除和方向键由 EditText 原生处理，保留选区及中文组合串。
        }
    }

    // ------------------------------------------------------------ IME 高度

    /**
     * 用 `getWindowVisibleDisplayFrame` 的差值测 IME 高度（不用 WindowInsets，API 24 也能用），
     * 变化时回调 `nativeImeVisible(visible, heightPx)`。
     */
    private fun installImeWatcher() {
        val listener = ViewTreeObserver.OnGlobalLayoutListener {
            val visibleFrame = android.graphics.Rect()
            rootLayout.getWindowVisibleDisplayFrame(visibleFrame)
            val rootHeight = rootLayout.rootView.height
            if (rootHeight <= 0) return@OnGlobalLayoutListener

            val obscured = rootHeight - visibleFrame.bottom
            val imeHeight = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                rootLayout.rootWindowInsets?.getInsets(WindowInsets.Type.ime())?.bottom ?: 0
            } else if (obscured > rootHeight * IME_THRESHOLD) obscured else 0
            val visible = imeHeight > 0

            NovelinkBridge.setKeyboardVisible(visible)

            if (visible != lastImeVisible || imeHeight != lastImeHeight) {
                lastImeVisible = visible
                lastImeHeight = imeHeight
                NovelinkNative.nativeImeVisible(visible, imeHeight)
            }
        }
        layoutListener = listener
        rootLayout.viewTreeObserver.addOnGlobalLayoutListener(listener)
    }

    private fun removeImeWatcher() {
        layoutListener?.let { listener ->
            val observer = rootLayout.viewTreeObserver
            if (observer.isAlive) observer.removeOnGlobalLayoutListener(listener)
        }
        layoutListener = null
    }

    // ------------------------------------------------------------ 键盘控制（由 Bridge 调）

    internal fun showKeyboardFromNative(show: Boolean, text: String, selection: Int, sensitive: Boolean) {
        runOnUiThread {
            if (NovelinkBridge.activity !== this) return@runOnUiThread
            try {
                if (show) {
                    // 先把 Rust 侧的当前文本/cursor 同步进去，避免用户看到旧内容。
                    syncing = true
                    try {
                        val flags = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                        val type = if (sensitive) flags or InputType.TYPE_TEXT_VARIATION_PASSWORD else flags
                        if (imeInput.inputType != type) imeInput.inputType = type
                        imeInput.setText(text)
                        val cursor = text.offsetByCodePoints(0, selection.coerceIn(0, text.codePointCount(0, text.length)))
                        imeInput.setSelection(cursor)
                    } finally {
                        syncing = false
                    }
                    imeInput.requestFocus()
                    if (!imeInput.isShown) imeInput.visibility = View.VISIBLE
                    val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                    // 焦点必须先生效再弹 IME：否则 IME 会挂到"当时有焦点"的 View 上，
                    // 那个 View 没有 InputConnection，只能拿到 BaseInputConnection 兜底，
                    // 文本根本进不来（dumpsys 里 mServedView=null）。
                    imeInput.post {
                        if (!imeInput.hasFocus() || NovelinkBridge.activity !== this) return@post
                        imm.showSoftInput(imeInput, 0)
                    }
                } else {
                    val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                    imm.hideSoftInputFromWindow(imeInput.windowToken, 0)
                    imeInput.clearFocus()
                    syncing = true
                    try { imeInput.text.clear() } finally { syncing = false }
                    surfaceView.requestFocus()
                }
            } catch (t: Throwable) {
                Log.w(TAG, "showKeyboard 失败", t)
            }
        }
    }

    // ------------------------------------------------------------ nativeInit 幂等

    private fun initOnce(width: Int, height: Int): Boolean {
        // 进程级只真正 init 一次：Activity 重建（旋转/分屏）时 Rust 侧已经初始化过了。
        // 加锁避免两个 Activity 实例并发进来。
        synchronized(InitLock) {
            if (initialized) return true

            val dpi = resources.displayMetrics.densityDpi
            val sdk = Build.VERSION.SDK_INT
            val filesDirPath = filesDir.absolutePath
            val cacheDirPath = cacheDir.absolutePath

            val ok = try {
                NovelinkNative.nativeInit(filesDirPath, cacheDirPath, width, height, dpi, sdk)
            } catch (t: Throwable) {
                // .so 不存在或 nativeInit 崩溃 —— 别让外壳直接挂掉。
                Log.e(TAG, "nativeInit 抛异常（原生库是否已打包？）", t)
                false
            }

            if (!ok) {
                Log.w(TAG, "nativeInit 返回 false")
                return false
            }
            initialized = true
            return true
        }
    }

    // ------------------------------------------------------------ 生命周期

    override fun onResume() {
        super.onResume()
        NovelinkBridge.activity = this
        NovelinkBridge.view = surfaceView
        runCatching { NovelinkNative.nativeResume() }
    }

    override fun onPause() {
        runCatching { NovelinkNative.nativePause() }
        super.onPause()
    }

    override fun onDestroy() {
        removeImeWatcher()
        if (isFinishing) {
            // 真正退出时才停主循环；单纯重建（旋转）不该停。
            runCatching { NovelinkNative.nativeStop() }
            // 同一进程里可能再次冷启动（例如 finish 后又从启动器点开），
            // 把进程级标记复位，让下一次 onCreate 重新 init + start。
            synchronized(InitLock) {
                started = false
                initialized = false
            }
        }
        if (NovelinkBridge.activity === this) {
            NovelinkBridge.activity = null
            NovelinkBridge.view = null
        }
        super.onDestroy()
    }

    /**
     * 兜底：万一 BACK 没被 View 消费（焦点不在画布上），转发给 Rust 而不是让系统直接 finish。
     * `onBackPressed` 在 API 33 起被标为 deprecated，但 minSdk 24 仍需要它。
     */
    @Suppress("DEPRECATION")
    @Deprecated("平台 API 33+ 用 OnBackInvokedCallback；此处保留以兼容 minSdk 24")
    override fun onBackPressed() {
        runCatching { NovelinkNative.nativeKey("back", true) }
        runCatching { NovelinkNative.nativeKey("back", false) }
    }

    // ------------------------------------------------------------ 工具

    private fun dpToPx(dp: Int): Int =
        (dp * resources.displayMetrics.density).toInt().coerceAtLeast(1)

    companion object {
        private const val TAG = "NovelinkActivity"

        /** 遮挡超过这个比例才判定为 IME 弹出（排除状态栏/导航栏的少量遮挡）。 */
        private const val IME_THRESHOLD = 0.15f

        /**
         * 进程内是否已经成功 `nativeInit`。Activity 重建时复用它，
         * 保证 nativeInit 只真正跑一次（Rust 侧虽然幂等，但这里省一次 JNI）。
         */
        @Volatile
        private var initialized: Boolean = false

        /** 主循环是否已经启动过（nativeStart 只能调一次）。 */
        @Volatile
        private var started: Boolean = false

        private val InitLock = Any()
    }
}
