//! 统计日期和本地时间使用 Android 系统提供的时区偏移。
pub fn local_utc_offset_secs(_utc_now: i64) -> i64 {
    kn_platform::utc_offset_seconds().unwrap_or(0)
}
