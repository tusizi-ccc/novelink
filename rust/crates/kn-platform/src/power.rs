/// 生命周期事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleEvent {
    /// 进入后台（`Activity.onPause`）
    Background,
    /// 回到前台（`Activity.onResume`）
    Foreground,
    /// 窗口像素尺寸变化（旋转、分屏、折叠）
    Resize { width: u32, height: u32 },
}