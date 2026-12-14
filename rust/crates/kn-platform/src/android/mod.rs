//! Android 平台层：全部走 Android 系统原生接口。
pub mod bridge;
pub mod display;
pub mod logcat;
pub mod power;
pub mod runtime;

pub use bridge::{
    finish_app, hide_keyboard, is_keyboard_visible, request_render, show_keyboard, utc_offset_seconds,
};
pub use display::present;
pub use power::{push_background, push_foreground, push_resize};
