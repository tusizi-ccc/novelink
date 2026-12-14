//! 非 Android 平台上的空壳：`kn-android` 只是一个 cdylib，主机上编译成空库，
//! 这样 `cargo check --workspace` 在开发机上也能通过。

/// 系统输入法是否可见（主机上恒 false）。
pub fn ime_visible() -> bool {
    false
}

/// 系统输入法占用高度（主机上恒 0）。
pub fn ime_height() -> u32 {
    0
}
