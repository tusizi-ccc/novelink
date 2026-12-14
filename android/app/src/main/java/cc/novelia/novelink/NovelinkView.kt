package cc.novelia.novelink

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.util.AttributeSet
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View

/**
 * 整块屏幕的像素画布。
 *
 * 像素通路（契约 §3）：
 *  1. 这里创建 `Bitmap.createBitmap(w, h, ARGB_8888)`；
 *  2. 交给 `NovelinkNative.nativeSetBitmap`，Rust 侧用 `AndroidBitmap_lockPixels` 直接写；
 *  3. Rust 写完调 `NovelinkBridge.requestRender()` → `requestRender()` → 重绘。
 *
 * 尺寸一律用**像素**（View 是 match_parent 且没有缩放，所以 View 坐标 == 屏幕像素）。
 */
class NovelinkView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
) : View(context, attrs, defStyleAttr) {

    /** 交给 Rust 的那块 ARGB_8888 像素缓冲。 */
    @Volatile
    private var bitmap: Bitmap? = null

    private val bitmapPaint = Paint().apply {
        isFilterBitmap = false
        isAntiAlias = false
        isDither = false
    }

    private val whitePaint = Paint().apply {
        color = Color.WHITE
        style = Paint.Style.FILL
    }

    /** 目标矩形，按需复用，避免 onDraw 里分配。 */
    private val dstRect = Rect()

    /** 上一次通知 Rust 的像素尺寸，避免重复调 `nativeSize`。 */
    private var lastNotifiedWidth = -1
    private var lastNotifiedHeight = -1

    init {
        // 自绘：不接受系统焦点高亮，自己处理按键。
        isFocusable = true
        isFocusableInTouchMode = true
        setWillNotDraw(false)
    }

    // ------------------------------------------------------------ 尺寸/位图

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        resizeSurface(w, h)
    }

    /**
     * View 可能在 `onSizeChanged` 之外被重新布局（例如窗口 insets 变化），
     * 所以 onLayout 里再兜一次底；两者都走同一套幂等判断。
     */
    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        resizeSurface(right - left, bottom - top)
    }

    /**
     * 尺寸变化时重建 Bitmap 并通知 Rust。**幂等**：同尺寸重复调用什么都不做，
     * 这样 Activity 重建（旋转）时不会把 Rust 侧的像素缓冲反复换掉。
     */
    private fun resizeSurface(w: Int, h: Int) {
        if (w <= 0 || h <= 0) return
        if (w == lastNotifiedWidth && h == lastNotifiedHeight && bitmap != null) return

        val old = bitmap
        bitmap = null
        if (old != null && !old.isRecycled) {
            // Rust 侧下一次 lockPixels 会拿到新对象；旧的不再被引用，交给 GC。
            // 这里不主动 recycle：Rust 可能仍在上一帧的临界区里持有它。
        }

        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        bmp.eraseColor(Color.WHITE)
        bitmap = bmp
        lastNotifiedWidth = w
        lastNotifiedHeight = h

        // 顺序要紧：先给 bitmap，再给尺寸，最后才让 Rust 开始画。
        NovelinkNative.nativeSetBitmap(bmp)
        NovelinkNative.nativeSize(w, h)
        invalidate()
    }

    /** 供 MainActivity 在 Activity 重建后重新绑定（如果 Rust 侧还没拿到 bitmap）。 */
    fun ensureSurfaceBound() {
        val w = width
        val h = height
        if (w > 0 && h > 0 && (bitmap == null || lastNotifiedWidth != w || lastNotifiedHeight != h)) {
            resizeSurface(w, h)
        }
    }

    fun currentBitmap(): Bitmap? = bitmap

    // ------------------------------------------------------------ 绘制

    override fun onDraw(canvas: Canvas) {
        val bmp = bitmap
        if (bmp == null || bmp.isRecycled) {
            // 还没拿到像素缓冲（Rust 未初始化完成）—— 画白底，别闪黑。
            canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), whitePaint)
            return
        }
        dstRect.set(0, 0, width, height)
        canvas.drawBitmap(bmp, null, dstRect, bitmapPaint)
    }

    /** Rust 侧请求重绘。可以从任意线程调用。 */
    fun requestRender() {
        if (isAttachedToWindow) {
            postInvalidateOnAnimation()
        } else {
            postInvalidate()
        }
    }

    // ------------------------------------------------------------ 触摸

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val action = when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> 0
            MotionEvent.ACTION_MOVE -> 1
            MotionEvent.ACTION_UP -> 2
            MotionEvent.ACTION_CANCEL -> 3
            else -> return true // 多指等其它事件由 ACTION_POINTER 触发，不单独映射
        }

        if (action == 0) {
            // DOWN：抢住父容器的滚动/手势，保证 MOVE 全归我们。
            parent?.requestDisallowInterceptTouchEvent(true)
        }

        // View 坐标即屏幕像素（本 View 铺满且无 transform）。
        NovelinkNative.nativeTouch(action, event.x, event.y, event.eventTime)

        if (action == 2 || action == 3) {
            parent?.requestDisallowInterceptTouchEvent(false)
        }
        return true
    }

    // ------------------------------------------------------------ 按键

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK && event.repeatCount > 0) return true
        // 重复按键也照样转发（Rust 侧按 pressed=true 处理连发）。
        if (handleKey(keyCode, pressed = true)) return true
        return super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (handleKey(keyCode, pressed = false)) return true
        return super.onKeyUp(keyCode, event)
    }

    /**
     * 只映射契约里列出的四个 code。BACK 必须**消费**掉（返回 true），否则系统会 finish；
     * 音量键有意不拦截，交给系统保持默认行为。
     */
    private fun handleKey(keyCode: Int, pressed: Boolean): Boolean {
        val code = when (keyCode) {
            KeyEvent.KEYCODE_BACK -> "back"
            KeyEvent.KEYCODE_MENU -> "menu"
            KeyEvent.KEYCODE_PAGE_DOWN -> "page_forward"
            KeyEvent.KEYCODE_PAGE_UP -> "page_back"
            else -> return false
        }
        NovelinkNative.nativeKey(code, pressed)
        return true
    }
}
