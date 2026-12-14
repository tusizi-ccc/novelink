//! 把 Rust 的 `log` 输出送到 logcat。
//!
//! Android 上进程的 stderr 默认被丢弃（早期版本读 `/dev/stderr` 会拿到 `/dev/null`），
//! 所以 `env_logger` 式输出在设备上看不到。这里实现一个最小的 `log::Log`，
//! 通过 `liblog` 的 `__android_log_write` 写到 logcat（tag = `Novelink`）。

use std::ffi::CString;

use log::{Level, LevelFilter, Metadata, Record};

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: i32, tag: *const std::os::raw::c_char, text: *const std::os::raw::c_char) -> i32;
}

const ANDROID_LOG_ERROR: i32 = 6;
const ANDROID_LOG_WARN: i32 = 5;
const ANDROID_LOG_INFO: i32 = 4;
const ANDROID_LOG_DEBUG: i32 = 3;

const TAG: &str = "Novelink";

struct Logcat;

fn priority(level: Level) -> i32 {
    match level {
        Level::Error => ANDROID_LOG_ERROR,
        Level::Warn => ANDROID_LOG_WARN,
        Level::Info => ANDROID_LOG_INFO,
        Level::Debug | Level::Trace => ANDROID_LOG_DEBUG,
    }
}

fn sanitize(text: &str) -> CString {
    // logcat 按行分割；内嵌 NUL 会被 CString 拒绝，直接替换掉。
    let text = text.replace('\0', "");
    CString::new(text).unwrap_or_else(|_| CString::new("?").unwrap())
}

impl log::Log for Logcat {
    fn enabled(&self, _meta: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("[{}] {}", record.target(), record.args());
        let (tag, text) = (CString::new(TAG).unwrap(), sanitize(&line));
        // SAFETY: 两个 CString 在调用期间存活，liblog 只读取。
        unsafe {
            __android_log_write(priority(record.level()), tag.as_ptr(), text.as_ptr());
        }
    }

    fn flush(&self) {}
}

static LOGCAT: Logcat = Logcat;

/// 安装 logcat 日志（幂等）。遵循 `KN_LOG` 环境变量（Android 上一般用默认 info）。
pub fn install() {
    let level = match std::env::var("KN_LOG").ok().as_deref().map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("error") => LevelFilter::Error,
        Some("warn") | Some("warning") => LevelFilter::Warn,
        Some("debug") | Some("trace") => LevelFilter::Debug,
        Some("off") => LevelFilter::Off,
        _ => LevelFilter::Info,
    };
    let _ = log::set_logger(&LOGCAT);
    log::set_max_level(level);
}
