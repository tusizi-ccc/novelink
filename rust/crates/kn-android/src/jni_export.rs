//! JNI 导出：Kotlin `NovelinkNative` 的 12 个方法 → Rust 运行时。
//!
//! 所有入口都包在 `catch_unwind` 里：`profile.release` 是 `panic = "abort"`，
//! panic 越过 FFI 边界会直接杀掉进程且没有 Java 堆栈，必须在这里兜住并记日志。

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use jni::objects::{JClass, JObject, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use kn_platform::{
    EditorKey, EditorText, GestureConfig, InputEvent, KeyCode, TouchAction,
};

/// 一份全局运行时状态（Activity 重建时复用）。
struct State {
    root: PathBuf,
    panel: (u32, u32),
    dpi: u32,
}

static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();
/// UI 线程是否已启动（防止 Activity 重建时跑两个主循环）
static STARTED: AtomicBool = AtomicBool::new(false);
/// 面板尺寸（触摸/旋转换算用，主线程与 UI 线程都会读）

fn state() -> &'static Mutex<Option<State>> {
    STATE.get_or_init(|| Mutex::new(None))
}

fn guard<R>(what: &str, default: R, f: impl FnOnce() -> R) -> R {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => {
            log::error!("[jni] {what} panicked");
            default
        }
    }
}

fn to_key(code: &str) -> Option<KeyCode> {
    match code {
        "back" => Some(KeyCode::Back),
        "menu" => Some(KeyCode::Menu),
        "page_forward" => Some(KeyCode::PageForward),
        "page_back" => Some(KeyCode::PageBack),
        "home" => Some(KeyCode::Home),
        _ => None,
    }
}

fn to_editor_key(cmd: &str) -> Option<EditorKey> {
    match cmd {
        "enter" => Some(EditorKey::Enter),
        "backspace" => Some(EditorKey::Backspace),
        "left" => Some(EditorKey::Left),
        "right" => Some(EditorKey::Right),
        "done" => Some(EditorKey::Done),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 生命周期
// ---------------------------------------------------------------------------

/// `nativeInit(filesDir, cacheDir, w, h, dpi, sdk): Boolean`
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    files_dir: JString,
    cache_dir: JString,
    width: jint,
    height: jint,
    dpi: jint,
    sdk: jint,
) -> jboolean {
    guard("nativeInit", JNI_FALSE, move || {
        let files: String = match env.get_string(&files_dir) {
            Ok(s) => s.into(),
            Err(e) => {
                log::error!("[jni] nativeInit filesDir: {e}");
                return JNI_FALSE;
            }
        };
        let cache: String = env.get_string(&cache_dir).map(Into::into).unwrap_or_default();

        // JVM：后续所有回调（重绘/输入法）都要用它 attach。
        if kn_platform::android::bridge::vm().is_none() {
            match env.get_java_vm() {
                Ok(vm) => kn_platform::android::bridge::set_vm(vm),
                Err(e) => {
                    log::error!("[jni] get_java_vm: {e}");
                    return JNI_FALSE;
                }
            }
        }
        // 必须在真正的 Java 线程上缓存 NovelinkBridge 的 class/method ID：
        // 原生线程里 FindClass 只会用系统类加载器，找不到应用类。
        if !kn_platform::android::bridge::init_bridge(&mut env) {
            log::error!("[jni] NovelinkBridge 未找到，Rust 无法回调 Kotlin");
            return JNI_FALSE;
        }

        let root = PathBuf::from(&files);
        // 日志与崩溃恢复：Novelink 的 store 用 NOVELINK_HOME 定位数据目录。
        std::env::set_var("NOVELINK_HOME", &root);
        // 缓存目录交给应用自己用（下载/封面缓存都在 root/cache 下）
        std::env::set_var("NOVELINK_CACHE", &cache);
        // Android 上进程 stderr 被丢弃，改走 logcat。
        kn_platform::android::logcat::install();
        novelink_app::crash::install(&root);

        let panel = (width.max(1) as u32, height.max(1) as u32);

        if let Err(e) = novelink_app::store::Config::load(&root) {
            log::error!("[init] config: {e}");
            return JNI_FALSE;
        }

        let mut slot = state().lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(State { root: root.clone(), panel, dpi: dpi.max(72) as u32 });
        log::info!(
            "[init] Novelink {} root={} panel={:?} dpi={} sdk={}",
            env!("CARGO_PKG_VERSION"),
            root.display(),
            panel,
            dpi,
            sdk
        );
        JNI_TRUE
    })
}

/// `nativeSetBitmap(bitmap)` —— 目标位图（ARGB_8888）。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeSetBitmap(
    mut env: JNIEnv,
    _class: JClass,
    bitmap: JObject,
) {
    guard("nativeSetBitmap", (), || {
        let obj = if bitmap.is_null() { None } else { Some(&bitmap) };
        kn_platform::android::bridge::set_target_bitmap(&mut env, obj);
    })
}

/// `nativeStart()` —— 在独立线程上跑 UI 主循环，立即返回。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeStart(env: JNIEnv, _class: JClass) {
    guard("nativeStart", (), || {
        if STARTED.swap(true, Ordering::SeqCst) {
            log::info!("[start] UI thread already running");
            return;
        }
        if kn_platform::android::bridge::vm().is_none() {
            if let Ok(vm) = env.get_java_vm() {
                kn_platform::android::bridge::set_vm(vm);
            }
        }
        let Some((root, panel, dpi)) = state().lock().ok().and_then(|s| {
            s.as_ref().map(|st| (st.root.clone(), st.panel, st.dpi))
        }) else {
            log::error!("[start] nativeInit has not run");
            STARTED.store(false, Ordering::SeqCst);
            return;
        };
        kn_platform::android::runtime::reopen();
        let spawned = std::thread::Builder::new()
            .name("novelink-ui".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                log::info!("[start] UI thread running");
                if let Err(e) = run_ui(root, panel, dpi) {
                    log::error!("[ui] {e}");
                }
                log::info!("[ui] main loop returned");
                STARTED.store(false, Ordering::SeqCst);
                kn_platform::android::bridge::finish_app();
            });
        if let Err(e) = spawned {
            log::error!("[start] spawn: {e}");
            STARTED.store(false, Ordering::SeqCst);
        }
    })
}

/// `nativeStop()` —— 请求主循环退出（不等待）。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeStop(_env: JNIEnv, _class: JClass) {
    guard("nativeStop", (), || {
        kn_ui::request_stop();
        kn_platform::android::runtime::close();
        kn_platform::wake();
    })
}

/// `nativePause()`
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativePause(_env: JNIEnv, _class: JClass) {
    guard("nativePause", (), || {
        kn_platform::android::power::push_background();
        kn_platform::wake();
    })
}

/// `nativeResume()`
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeResume(_env: JNIEnv, _class: JClass) {
    guard("nativeResume", (), || {
        kn_platform::android::power::push_foreground();
        kn_platform::wake();
    })
}

/// `nativeSize(width, height)` —— 窗口像素尺寸（首帧前必须调一次）。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeSize(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    guard("nativeSize", (), || {
        let panel = (width.max(1) as u32, height.max(1) as u32);
        if let Some(st) = state().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            st.panel = panel;
        }
        kn_platform::android::power::push_resize(panel.0, panel.1);
        kn_platform::wake();
    })
}

// ---------------------------------------------------------------------------
// 输入
// ---------------------------------------------------------------------------

/// `nativeTouch(action, x, y, timeMs)`
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeTouch(
    _env: JNIEnv,
    _class: JClass,
    action: jint,
    x: jfloat,
    y: jfloat,
    time_ms: jlong,
) {
    guard("nativeTouch", (), || {
        let Some(action) = TouchAction::from_raw(action) else {
            return;
        };
        kn_platform::android::runtime::push_input(InputEvent::Touch { action, x, y, time_ms });
    })
}

/// `nativeKey(code, pressed)`
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeKey(
    mut env: JNIEnv,
    _class: JClass,
    code: JString,
    pressed: jboolean,
) {
    guard("nativeKey", (), || {
        let Ok(code) = env.get_string(&code) else { return };
        let code: String = code.into();
        let Some(code) = to_key(&code) else { return };
        kn_platform::android::runtime::push_input(InputEvent::Key { code, pressed: pressed != JNI_FALSE });
    })
}

/// `nativeTextChanged(text, cursor)` —— 系统输入法的完整文本与光标。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeTextChanged(
    mut env: JNIEnv,
    _class: JClass,
    text: JString,
    cursor: jint,
) {
    guard("nativeTextChanged", (), || {
        let Ok(text) = env.get_string(&text) else { return };
        let text: String = text.into();
        kn_platform::android::runtime::push_text(EditorText::new(text, cursor.max(0) as usize));
    })
}

/// `nativeEditorKey(cmd)` —— enter / backspace / left / right / done
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeEditorKey(
    mut env: JNIEnv,
    _class: JClass,
    cmd: JString,
) {
    guard("nativeEditorKey", (), || {
        let Ok(cmd) = env.get_string(&cmd) else { return };
        let cmd: String = cmd.into();
        let Some(key) = to_editor_key(&cmd) else { return };
        kn_platform::android::runtime::push_key(key);
    })
}

/// `nativeImeVisible(visible, heightPx)`
///
/// 只记录键盘状态。实际视口由 View 尺寸决定，不能伪造前台事件。
#[no_mangle]
pub extern "system" fn Java_cc_novelia_novelink_NovelinkNative_nativeImeVisible(
    _env: JNIEnv,
    _class: JClass,
    visible: jboolean,
    height_px: jint,
) {
    guard("nativeImeVisible", (), || {
        let visible = visible != JNI_FALSE;
        if IME_VISIBLE.swap(visible, Ordering::SeqCst) && !visible {
            kn_platform::android::runtime::push_input(InputEvent::ImeHidden);
        }
        IME_HEIGHT.store(height_px.max(0) as u32, Ordering::SeqCst);
        kn_platform::wake();
    })
}

static IME_VISIBLE: AtomicBool = AtomicBool::new(false);
static IME_HEIGHT: AtomicU32 = AtomicU32::new(0);

/// 系统输入法当前是否可见（供 `App` 查询）。
pub fn ime_visible() -> bool {
    IME_VISIBLE.load(Ordering::SeqCst)
}

/// 系统输入法占用高度（像素，0 = 不可见）。
pub fn ime_height() -> u32 {
    IME_HEIGHT.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------------------
// UI 主循环
// ---------------------------------------------------------------------------

fn run_ui(root: PathBuf, panel: (u32, u32), dpi: u32) -> Result<(), String> {
    use novelink_app::{
        store::Config,
        Novelink,
    };
    use kn_render::FontStore;

    let config = Config::load(&root)?;
    let mut fonts = FontStore::new();
    let chain = load_fonts(&mut fonts, &config, &root)?;
    let crash_notice = novelink_app::crash::take_notice(&root);

    // 目标位图由 Kotlin 的 `NovelinkView` 在布局后设置；如果本线程先跑起来，
    // 首帧会被丢弃。这里等一会儿位图就绪，避免开机白屏。
    for _ in 0..300 {
        if kn_platform::android::bridge::has_target_bitmap() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut app = Novelink::new(
        root,
        config,
        chain,
        panel.0,
        panel.1,
        dpi,
    )?;
    app.startup_notice = crash_notice;

    kn_ui::run(
        app,
        panel,
        fonts,
        kn_platform::InputReader::new(GestureConfig::default()),
    )
    .map_err(|e| e.to_string())
}

fn load_fonts(
    fonts: &mut kn_render::FontStore,
    config: &novelink_app::store::Config,
    root: &std::path::Path,
) -> Result<Vec<kn_render::FontId>, String> {
    use std::path::Path;
    let started = std::time::Instant::now();
    let mut paths: Vec<PathBuf> = config
        .font_paths
        .iter()
        .map(|p| {
            let p = Path::new(p);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                root.join(p)
            }
        })
        .collect();
    paths.extend(
        [
            "/system/fonts/NotoSansCJK-Regular.ttc",
            "/system/fonts/NotoSansSC-Regular.otf",
            "/system/fonts/NotoSansHans-Regular.otf",
            "/system/fonts/DroidSansFallback.ttf",
            "/system/fonts/SourceHanSans-Regular.ttc",
        ]
        .iter()
        .map(PathBuf::from),
    );
    let mut chain = vec![];
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !path.exists() || !seen.insert(path.clone()) {
            continue;
        }
        match fonts.load_file(&path) {
            Ok(font) => chain.push(font),
            Err(e) => log::warn!("[font] {}: {e}", path.display()),
        }
    }
    let primary = !chain.is_empty();
    for bytes in [
        include_bytes!("../../kn-app/data/KinNovelSymbols.ttf").as_slice(),
        include_bytes!("../../kn-app/data/NotoEmoji-subset.ttf").as_slice(),
    ] {
        chain.push(fonts.load_static(bytes).map_err(|e| format!("内置字体加载失败: {e}"))?);
    }
    if !primary {
        return Err("找不到系统 CJK 字体，请在 config.toml 的 font_paths 中配置".into());
    }
    log::info!(
        "[font] loaded={} elapsed_ms={:.1}",
        chain.len(),
        started.elapsed().as_secs_f64() * 1e3
    );
    Ok(chain)
}
