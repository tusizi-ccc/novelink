//! JNI 桥：Kotlin ↔ Rust。
//!
//! 关键点（曾经的崩溃根源）：
//! - Rust 的 UI 线程是**原生线程**（由 `nativeStart` 起）。`AttachCurrentThread` 之后
//!   `FindClass` 用的是系统类加载器，找不到应用自己的类（`ClassNotFoundException`），
//!   而且那次失败会留下 pending exception，下一次 JNI 调用（如 `AndroidBitmap_getInfo`）
//!   会被 ART 直接 abort。
//! - 正确做法：在 `nativeInit`（跑在真正的 Java 线程上）里把 `NovelinkBridge` 的 class
//!   global ref 与各方法的 `jmethodID` 缓存下来，之后所有回调都用缓存的 ID，
//!   不再调用 `FindClass`。
//! - 底层用 `JNINativeInterface_` 的 `CallStatic*MethodA` 直接调用：既避免了 jni-rs
//!   包装层对 `Desc` 的要求，也保证参数可以动态拼装。
//! - 每次调用后检查并清掉 pending exception，避免污染后续调用。

use std::ffi::CString;
use std::sync::OnceLock;

use jni::objects::{GlobalRef, JObject};
use jni::sys::{jclass, jint, jmethodID, jvalue, JNINativeInterface_};
use jni::{JNIEnv, JavaVM};

/// `NovelinkBridge` 的全限定类名（JNI 用斜杠分隔）。
const BRIDGE: &str = "cc/novelia/novelink/NovelinkBridge";

#[derive(Clone, Copy)]
struct Bridge {
    class: jclass,
    request_render: jmethodID,
    show_keyboard: jmethodID,
    is_keyboard_visible: jmethodID,
    utc_offset_seconds: jmethodID,
    open_releases: jmethodID,
    finish_app: jmethodID,
}

// SAFETY: 这些只是 JNI 的不透明句柄（整数/指针），在 JVM 存活期间有效；
// 全局引用不会被 GC 回收。
unsafe impl Send for Bridge {}
unsafe impl Sync for Bridge {}

static VM: OnceLock<JavaVM> = OnceLock::new();
static BRIDGE_IDS: OnceLock<Bridge> = OnceLock::new();
static TARGET: std::sync::Mutex<Option<GlobalRef>> = std::sync::Mutex::new(None);
/// 保住 class 的全局引用（`Bridge.class` 是裸指针，靠它保命）。
static BRIDGE_CLASS: std::sync::Mutex<Option<GlobalRef>> = std::sync::Mutex::new(None);

pub fn set_vm(vm: JavaVM) {
    let _ = VM.set(vm);
}

pub fn vm() -> Option<&'static JavaVM> {
    VM.get()
}

/// JNI 函数表。
fn table(env: *mut jni::sys::JNIEnv) -> &'static JNINativeInterface_ {
    // SAFETY: `JNIEnv` 是 `*const JNINativeInterface_`，`get_raw()` 给的是它的地址；
    // 函数表由 JVM 保证在进程期内有效。
    unsafe { &**env }
}

fn cstring(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| CString::new("").unwrap())
}

/// 清掉 pending exception（否则下一次 JNI 调用会被 ART abort）。
fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// 在 `nativeInit`（Java 线程）里调用：缓存 `NovelinkBridge` 与全部方法 ID。
pub fn init_bridge(env: &mut JNIEnv) -> bool {
    if BRIDGE_IDS.get().is_some() {
        return true;
    }
    clear_exception(env);
    let Ok(class) = env.find_class(BRIDGE) else {
        log::error!("[jni] FindClass({BRIDGE}) failed");
        clear_exception(env);
        return false;
    };
    let Ok(class_ref) = env.new_global_ref(&class) else {
        log::error!("[jni] NewGlobalRef(NovelinkBridge) failed");
        clear_exception(env);
        return false;
    };
    drop(class);
    let raw = class_ref.as_obj().as_raw() as jclass;
    *BRIDGE_CLASS.lock().unwrap_or_else(|e| e.into_inner()) = Some(class_ref);

    let fns = table(env.get_raw());
    let get_id = |name: &str, sig: &str| -> jmethodID {
        let (n, s) = (cstring(name), cstring(sig));
        match fns.GetStaticMethodID {
            // SAFETY: 全部参数由我们构造，class 是刚创建的全局引用。
            Some(f) => unsafe { f(env.get_raw(), raw, n.as_ptr(), s.as_ptr()) },
            None => std::ptr::null_mut(),
        }
    };
    let ids = Bridge {
        class: raw,
        request_render: get_id("requestRender", "()V"),
        show_keyboard: get_id("showKeyboard", "(ZLjava/lang/String;IZ)V"),
        is_keyboard_visible: get_id("isKeyboardVisible", "()Z"),
        utc_offset_seconds: get_id("utcOffsetSeconds", "()I"),
        open_releases: get_id("openReleases", "()V"),
        finish_app: get_id("finishApp", "()V"),
    };
    clear_exception(env);
    if [
        ids.request_render,
        ids.show_keyboard,
        ids.is_keyboard_visible,
        ids.utc_offset_seconds,
        ids.open_releases,
        ids.finish_app,
    ]
    .iter()
    .any(|id| id.is_null())
    {
        log::error!("[jni] NovelinkBridge 方法 ID 不完整（检查 docs/ANDROID-ABI.md 的签名）");
        return false;
    }
    let _ = BRIDGE_IDS.set(ids);
    log::info!("[jni] NovelinkBridge cached");
    true
}

fn bridge() -> Option<Bridge> {
    BRIDGE_IDS.get().copied()
}

/// 在当前线程拿到 `JNIEnv`（需要时自动 attach）。
pub fn with_env<R>(f: impl FnOnce(&mut JNIEnv) -> R) -> Option<R> {
    let vm = vm()?;
    let mut env = match vm.attach_current_thread_permanently() {
        Ok(env) => env,
        Err(e) => {
            log::warn!("[jni] attach failed: {e}");
            return None;
        }
    };
    Some(f(&mut env))
}

/// 调用一个无参静态方法。`kind`: Void / Int / Boolean。
enum Ret {
    Void,
    Int,
    Boolean,
}

fn call_static(name: &str, args: &[jvalue], ret: Ret, pick: impl FnOnce(&Bridge) -> jmethodID) -> Option<i64> {
    let b = bridge()?;
    let id = pick(&b);
    if id.is_null() {
        log::warn!("[jni] {name}: method id missing");
        return None;
    }
    with_env(|env| {
        let raw = env.get_raw();
        let fns = table(raw);
        let out = match ret {
            Ret::Void => {
                if let Some(f) = fns.CallStaticVoidMethodA {
                    // SAFETY: class/id 来自缓存的全局引用；args 生命周期覆盖调用。
                    unsafe { f(raw, b.class, id, args.as_ptr()) };
                }
                Some(0)
            }
            Ret::Int => {
                let f = fns.CallStaticIntMethodA?;
                // SAFETY: 同上。
                Some(unsafe { f(raw, b.class, id, args.as_ptr()) } as i64)
            }
            Ret::Boolean => {
                let f = fns.CallStaticBooleanMethodA?;
                // SAFETY: 同上。
                Some(unsafe { f(raw, b.class, id, args.as_ptr()) } as i64)
            }
        };
        clear_exception(env);
        out
    })
    .flatten()
}

fn jbool(v: bool) -> jvalue {
    jvalue { z: u8::from(v) as jni::sys::jboolean }
}

fn jint_value(v: i32) -> jvalue {
    jvalue { i: v as jint }
}

fn jobject_value(v: jni::sys::jobject) -> jvalue {
    jvalue { l: v }
}

/// `View.invalidate()`
pub fn request_render() {
    call_static("requestRender", &[], Ret::Void, |b| b.request_render);
}

/// 弹出/收起系统输入法，并同步当前文本与光标。
pub fn show_keyboard(show: bool, text: &str, cursor: usize, sensitive: bool) {
    let Some(b) = bridge() else {
        log::warn!("[jni] showKeyboard: bridge not cached");
        return;
    };
    with_env(|env| {
        let raw = env.get_raw();
        let fns = table(raw);
        let Ok(jtext) = env.new_string(text) else {
            clear_exception(env);
            return;
        };
        let args = [
            jbool(show),
            jobject_value(jtext.as_raw()),
            jint_value(cursor as i32),
            jbool(sensitive),
        ];
        if let Some(f) = fns.CallStaticVoidMethodA {
            // SAFETY: class/id 有效；`jtext` 在调用期间存活。
            unsafe { f(raw, b.class, b.show_keyboard, args.as_ptr()) };
        }
        clear_exception(env);
        let _ = env.delete_local_ref(jtext);
    });
}

pub fn hide_keyboard() {
    show_keyboard(false, "", 0, false);
}

/// 系统输入法当前是否可见。
pub fn is_keyboard_visible() -> bool {
    call_static("isKeyboardVisible", &[], Ret::Boolean, |b| b.is_keyboard_visible)
        .is_some_and(|v| v != 0)
}

/// 本地时区相对 UTC 的秒数。
pub fn utc_offset_seconds() -> i64 {
    call_static("utcOffsetSeconds", &[], Ret::Int, |b| b.utc_offset_seconds).unwrap_or(0)
}

pub fn open_releases() {
    call_static("openReleases", &[], Ret::Void, |b| b.open_releases);
}

/// 结束 Activity。
pub fn finish_app() {
    call_static("finishApp", &[], Ret::Void, |b| b.finish_app);
}

// ---------------------------------------------------------------------------
// 目标 Bitmap
// ---------------------------------------------------------------------------

/// 记录 Kotlin 侧要画的位图（`nativeSetBitmap`）。传 `null` 表示清除。
pub fn set_target_bitmap(env: &mut JNIEnv, bitmap: Option<&JObject>) {
    let mut slot = TARGET.lock().unwrap_or_else(|e| e.into_inner());
    *slot = match bitmap {
        Some(obj) if !obj.is_null() => match env.new_global_ref(obj) {
            Ok(r) => Some(r),
            Err(e) => {
                log::error!("[jni] new_global_ref(bitmap) failed: {e}");
                clear_exception(env);
                None
            }
        },
        _ => None,
    };
    drop(slot);
    crate::android::runtime::wake();
}

/// 丢弃目标位图。
pub fn set_target_bitmap_cleared() {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn has_target_bitmap() -> bool {
    TARGET.lock().map(|s| s.is_some()).unwrap_or(false)
}

/// 在位图内存上执行 `f`（灰度 → ARGB 写入）。返回 `None` 表示还没有位图。
pub fn with_target_pixels<R>(f: impl FnOnce(&mut [u8], u32, u32) -> R) -> Option<R> {
    let vm = vm()?;
    let target = {
        let slot = TARGET.lock().unwrap_or_else(|e| e.into_inner());
        slot.clone()?
    };
    let mut env = vm.attach_current_thread_permanently().ok()?;
    clear_exception(&mut env);
    let mut info = BitmapInfo::default();
    let obj = target.as_obj().as_raw();
    // SAFETY: `target` 是有效全局引用；结构体布局与 NDK `AndroidBitmapInfo` 一致。
    let rc = unsafe { AndroidBitmap_getInfo(env.get_raw(), obj, &mut info) };
    if rc != 0 || info.format != ANDROID_BITMAP_FORMAT_RGBA_8888 || info.width == 0 || info.height == 0 {
        let _ = env.exception_describe();
        clear_exception(&mut env);
        log::warn!("[jni] AndroidBitmap_getInfo rc={rc} format={}", info.format);
        return None;
    }
    let mut pixels: *mut std::os::raw::c_void = std::ptr::null_mut();
    // SAFETY: 同上。
    let rc = unsafe { AndroidBitmap_lockPixels(env.get_raw(), obj, &mut pixels) };
    if rc != 0 || pixels.is_null() {
        clear_exception(&mut env);
        return None;
    }
    let len = info.stride as usize * info.height as usize;
    // SAFETY: 由系统保证这一段内存在 unlock 之前可读写。
    let out = {
        let buf = unsafe { std::slice::from_raw_parts_mut(pixels as *mut u8, len) };
        f(buf, info.width, info.height)
    };
    // SAFETY: 与上面的 lock 配对。
    let _ = unsafe { AndroidBitmap_unlockPixels(env.get_raw(), obj) };
    clear_exception(&mut env);
    Some(out)
}

#[repr(C)]
#[derive(Default)]
struct BitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

const ANDROID_BITMAP_FORMAT_RGBA_8888: i32 = 1;

#[link(name = "jnigraphics")]
extern "C" {
    fn AndroidBitmap_getInfo(
        env: *mut jni::sys::JNIEnv,
        bitmap: jni::sys::jobject,
        info: *mut BitmapInfo,
    ) -> std::os::raw::c_int;
    fn AndroidBitmap_lockPixels(
        env: *mut jni::sys::JNIEnv,
        bitmap: jni::sys::jobject,
        pixels: *mut *mut std::os::raw::c_void,
    ) -> std::os::raw::c_int;
    fn AndroidBitmap_unlockPixels(
        env: *mut jni::sys::JNIEnv,
        bitmap: jni::sys::jobject,
    ) -> std::os::raw::c_int;
}
