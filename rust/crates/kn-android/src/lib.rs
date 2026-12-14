//! Novelink Android 原生入口（JNI）。
//!
//! Kotlin 的 `MainActivity` / `NovelinkView` 通过 [`jni_export`] 里的函数驱动 Rust：
//! 初始化、位图、触摸、按键、系统输入法、Activity 生命周期。
//!
//! 线程模型（见 `docs/ANDROID-ABI.md`）：
//! - `nativeInit` 在调用线程（主线程）上保存 `JavaVM`；
//! - `nativeStart` 立刻返回，UI 主循环跑在 Rust 自己起的线程上（`kn_ui::run`）；
//! - 触摸/按键/输入法事件从任意线程调用，进入 `kn-platform` 的事件总线，
//!   由 UI 线程在 `kn_platform::wait_for_events` 里取走；
//! - `nativeStop` 只置位并唤醒，不阻塞等待 UI 线程退出。

#![allow(clippy::not_unsafe_ptr_arg_deref)]

#[cfg(target_os = "android")]
mod jni_export;

#[cfg(target_os = "android")]
pub use jni_export::{ime_height, ime_visible};

#[cfg(not(target_os = "android"))]
mod host_stub;
