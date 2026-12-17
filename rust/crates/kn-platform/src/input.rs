//! 输入：事件类型、系统输入法请求、以及"原始触摸 → 手势"的识别器。
//! Android MotionEvent 的坐标直接对应 View 画布。

use crate::gesture::{Gesture, GestureConfig, GestureRecognizer, TouchSample};

/// 物理/系统按键。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    PageForward,
    PageBack,
    Home,
    Power,
    /// Android 返回键
    Back,
    /// Android 菜单键
    Menu,
}

/// `MotionEvent.getActionMasked()`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchAction {
    Down,
    Move,
    Up,
    Cancel,
}

impl TouchAction {
    pub fn from_raw(raw: i32) -> Option<TouchAction> {
        match raw {
            0 => Some(TouchAction::Down),
            1 => Some(TouchAction::Move),
            2 => Some(TouchAction::Up),
            3 => Some(TouchAction::Cancel),
            5 => Some(TouchAction::Down), // POINTER_DOWN: 只跟踪主触点
            6 => Some(TouchAction::Up),   // POINTER_UP
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// 带方向的触摸手势（由 [`InputReader`] 产生）
    Gesture(Gesture),
    /// 原始触摸（来自 Android，面板坐标 = 屏幕像素）
    Touch { action: TouchAction, x: f32, y: f32, time_ms: i64 },
    Key { code: KeyCode, pressed: bool },
    /// 系统输入法提交的完整文本与光标（替换语义）
    ImeHidden,
    Editor(EditorText),
    /// 系统输入法上的功能键
    EditorKey(EditorKey),
}

/// 系统输入法上的非文本动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Enter,
    Backspace,
    Left,
    Right,
    Done,
}

/// 系统输入法产生的编辑请求（替换语义：文本是完整内容，光标是字符下标）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorText {
    pub text: String,
    pub cursor: usize,
}

impl EditorText {
    pub fn new(text: impl Into<String>, cursor: usize) -> Self {
        EditorText { text: text.into(), cursor }
    }
}

/// 原始触摸 → 手势。纯逻辑，主机可测。
pub struct InputReader {
    recognizer: GestureRecognizer,
    /// 有手指按下（用于抑制空闲工作）
    active: bool,
    /// 下一次触摸的合成 tracking id（必须恒为正：
    /// `GestureRecognizer` 把 -1 当作"抬起"，把其它负数视为无效 id）。
    next_id: i32,
}

impl InputReader {
    pub fn new(config: GestureConfig) -> Self {
        InputReader {
            recognizer: GestureRecognizer::new(config),
            active: false,
            next_id: 1,
        }
    }

    /// 将 View 坐标的触摸事件转换为手势。
    pub fn feed(&mut self, action: TouchAction, x: f32, y: f32, time_ms: i64, out: &mut Vec<InputEvent>) {
        if action == TouchAction::Cancel {
            self.recognizer.reset();
            self.active = false;
            return;
        }
        if action == TouchAction::Down {
            self.active = true;
        }
        let mut gestures: Vec<Gesture> = Vec::new();
        let px = x.round() as i32;
        let py = y.round() as i32;
        let ts = time_ms.max(0) as u64;
        self.recognizer.feed(TouchSample::Sync(ts), &mut gestures);
        match action {
            TouchAction::Down => {
                self.recognizer.feed(TouchSample::Slot(0), &mut gestures);
                let id = self.next_id;
                self.next_id = if self.next_id >= i32::MAX - 1 { 1 } else { self.next_id + 1 };
                self.recognizer.feed(TouchSample::TrackingId(id), &mut gestures);
                self.recognizer.feed(TouchSample::X(px), &mut gestures);
                self.recognizer.feed(TouchSample::Y(py), &mut gestures);
                self.recognizer.feed(TouchSample::Report, &mut gestures);
            }
            TouchAction::Move => {
                self.recognizer.feed(TouchSample::Slot(0), &mut gestures);
                self.recognizer.feed(TouchSample::X(px), &mut gestures);
                self.recognizer.feed(TouchSample::Y(py), &mut gestures);
                self.recognizer.feed(TouchSample::Report, &mut gestures);
            }
            TouchAction::Up => {
                self.recognizer.feed(TouchSample::Slot(0), &mut gestures);
                self.recognizer.feed(TouchSample::X(px), &mut gestures);
                self.recognizer.feed(TouchSample::Y(py), &mut gestures);
                self.recognizer.feed(TouchSample::Report, &mut gestures);
                self.recognizer.feed(TouchSample::TrackingId(-1), &mut gestures);
                self.active = false;
            }
            TouchAction::Cancel => unreachable!("handled above"),
        }
        out.extend(gestures.into_iter().map(InputEvent::Gesture));
    }

    pub fn reset(&mut self) {
        self.recognizer.reset();
        self.active = false;
    }

    pub fn touch_active(&self) -> bool {
        self.active || self.recognizer.touch_active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::GestureKind;

    fn reader() -> InputReader {
        InputReader::new(GestureConfig::default())
    }

    fn run(events: &[(TouchAction, f32, f32, i64)]) -> Vec<InputEvent> {
        let mut r = reader();
        let mut out = Vec::new();
        for &(action, x, y, t) in events {
            r.feed(action, x, y, t, &mut out);
        }
        out
    }

    #[test]
    fn tap_and_long_press() {
        let out = run(&[(TouchAction::Down, 100.0, 200.0, 0), (TouchAction::Up, 102.0, 201.0, 80)]);
        assert!(out.iter().any(|e| matches!(e, InputEvent::Gesture(g) if g.kind == GestureKind::Tap)), "{out:?}");
        let out = run(&[(TouchAction::Down, 50.0, 50.0, 0), (TouchAction::Up, 50.0, 50.0, 900)]);
        assert!(out.iter().any(|e| matches!(e, InputEvent::Gesture(g) if g.kind == GestureKind::Long)));
    }

    #[test]
    fn swipe_direction_follows_the_panel() {
        let out = run(&[
            (TouchAction::Down, 400.0, 300.0, 0),
            (TouchAction::Move, 300.0, 300.0, 60),
            (TouchAction::Up, 200.0, 300.0, 120),
        ]);
        assert!(out.iter().any(|e| matches!(e, InputEvent::Gesture(g) if g.kind == GestureKind::SwipeLeft)), "{out:?}");
    }

    #[test]
    fn cancel_drops_the_touch_and_clears_active() {
        let mut r = reader();
        let mut out = Vec::new();
        r.feed(TouchAction::Down, 10.0, 10.0, 0, &mut out);
        assert!(r.touch_active());
        r.feed(TouchAction::Cancel, 10.0, 10.0, 10, &mut out);
        assert!(!r.touch_active());
        r.feed(TouchAction::Up, 10.0, 10.0, 20, &mut out);
        assert!(out.iter().all(|e| !matches!(e, InputEvent::Gesture(g) if g.kind == GestureKind::Tap)), "{out:?}");
    }

    #[test]
    fn resize_resets_in_flight_touch() {
        let mut r = reader();
        let mut out = Vec::new();
        r.feed(TouchAction::Down, 10.0, 10.0, 0, &mut out);
        r.reset();
        assert!(!r.touch_active());
    }
}
