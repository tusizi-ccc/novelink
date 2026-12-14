//! Android 视图、输入和生命周期事件。

pub mod gesture;
pub mod input;
pub mod power;

#[cfg(target_os = "android")]
pub mod android;

#[cfg(target_os = "android")]
pub use android::present;
#[cfg(not(target_os = "android"))]
pub fn present(_: &kn_render::Bitmap, _: &[kn_render::Rect]) -> bool { true }
pub use gesture::{Gesture, GestureConfig, GestureKind, GestureRecognizer, TouchSample};
pub use input::{EditorKey, EditorText, InputEvent, InputReader, KeyCode, TouchAction};
pub use power::LifecycleEvent;

/// 等待平台事件。返回 `true` 表示有新事件（触摸/生命周期/输入法）。
///
/// - Android：在事件总线的条件变量上阻塞，超时即返回 `false`。
/// - 主机：简单睡眠，总是返回 `true`（让主循环继续轮询后台任务）。
pub fn wait_for_events(timeout: std::time::Duration) -> bool {
    #[cfg(target_os = "android")]
    {
        android::runtime::wait(timeout)
    }
    #[cfg(not(target_os = "android"))]
    {
        std::thread::sleep(timeout.min(std::time::Duration::from_millis(20)));
        true
    }
}

/// 取出排队的输入事件（触摸、按键）。
pub fn drain_input(out: &mut Vec<InputEvent>) {
    #[cfg(target_os = "android")]
    android::runtime::take_input(out);
    #[cfg(not(target_os = "android"))]
    let _ = out;
}

/// 取出排队的生命周期事件。
pub fn drain_lifecycle(out: &mut Vec<LifecycleEvent>) {
    #[cfg(target_os = "android")]
    android::runtime::take_lifecycle(out);
    #[cfg(not(target_os = "android"))]
    let _ = out;
}

/// 打断主循环的等待（后台任务完成、需要重绘时调用）。
pub fn wake() {
    #[cfg(target_os = "android")]
    android::runtime::wake();
}

/// 请求屏幕重绘（`View.invalidate()`）。
pub fn request_render() {
    #[cfg(target_os = "android")]
    android::bridge::request_render();
}

/// 弹出/收起系统输入法，并同步当前文本与光标。
pub fn show_keyboard(show: bool, text: &str, cursor: usize, sensitive: bool) {
    #[cfg(target_os = "android")]
    android::bridge::show_keyboard(show, text, cursor, sensitive);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (show, text, cursor, sensitive);
    }
}

/// 请求退出应用（Android 结束 Activity）。
pub fn exit_app() {
    #[cfg(target_os = "android")]
    android::bridge::finish_app();
}

/// 本地时区相对 UTC 的秒数（含夏令时）。`None` = 平台拿不到。
pub fn utc_offset_seconds() -> Option<i64> {
    #[cfg(target_os = "android")]
    {
        Some(android::bridge::utc_offset_seconds())
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}
