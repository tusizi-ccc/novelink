use crate::LifecycleEvent;

/// Activity 进入后台。
pub fn push_background() {
    crate::android::runtime::push_lifecycle(LifecycleEvent::Background);
}

/// Activity 回到前台。
pub fn push_foreground() {
    crate::android::runtime::push_lifecycle(LifecycleEvent::Foreground);
}

/// 窗口像素尺寸变化。
pub fn push_resize(width: u32, height: u32) {
    crate::android::runtime::push_lifecycle(LifecycleEvent::Resize { width, height });
}
