//! 事件总线: Kotlin 侧（任意线程）推事件, Rust UI 线程等待。
//!
//! 只有一个队列 + 一个 Condvar；UI 线程用 `wait(timeout)` 阻塞，触摸/生命周期/输入法
//! 事件共用同一次唤醒。这样主循环不需要 poll 多个 fd（Android 上也没有 fd 可 poll）。

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use crate::input::{EditorKey, EditorText, InputEvent};
use crate::power::LifecycleEvent;

#[derive(Default)]
struct Queue {
    input: VecDeque<InputEvent>,
    lifecycle: VecDeque<LifecycleEvent>,
    closed: bool,
    wake_pending: bool,
}

impl Queue {
    fn any(&self) -> bool {
        !self.input.is_empty() || !self.lifecycle.is_empty() || self.closed || self.wake_pending
    }
}

struct Bus {
    queue: Mutex<Queue>,
    signal: Condvar,
}

fn bus() -> &'static Bus {
    static BUS: OnceLock<Bus> = OnceLock::new();
    BUS.get_or_init(|| Bus { queue: Mutex::new(Queue::default()), signal: Condvar::new() })
}

fn lock() -> MutexGuard<'static, Queue> {
    bus().queue.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn push_input(event: InputEvent) {
    lock().input.push_back(event);
    bus().signal.notify_all();
}

pub fn push_lifecycle(event: LifecycleEvent) {
    lock().lifecycle.push_back(event);
    bus().signal.notify_all();
}

pub fn push_text(text: EditorText) {
    lock().input.push_back(InputEvent::Editor(text));
    bus().signal.notify_all();
}

pub fn push_key(key: EditorKey) {
    lock().input.push_back(InputEvent::EditorKey(key));
    bus().signal.notify_all();
}

/// 后台线程（任务池）要求重绘/处理结果时打断等待。
pub fn wake() {
    // 结果可能在 drain 后、wait 前抵达。保留唤醒，避免一直等到下次触摸。
    lock().wake_pending = true;
    bus().signal.notify_all();
}

/// 等到有事件或超时。返回是否有任何事件。
pub fn wait(timeout: Duration) -> bool {
    let (mut guard, _) = bus().signal.wait_timeout_while(lock(), timeout, |q| !q.any())
        .unwrap_or_else(|e| e.into_inner());
    let ready = guard.any();
    guard.wake_pending = false;
    ready
}

pub fn reopen() {
    let mut guard = lock();
    if guard.closed { *guard = Queue::default(); }
}

/// 关停：让等待立即返回（`nativeStop`）。
pub fn close() {
    lock().closed = true;
    bus().signal.notify_all();
}

pub fn is_closed() -> bool {
    lock().closed
}

pub fn take_input(out: &mut Vec<InputEvent>) {
    let mut guard = lock();
    out.extend(guard.input.drain(..));
}

pub fn take_lifecycle(out: &mut Vec<LifecycleEvent>) {
    let mut guard = lock();
    out.extend(guard.lifecycle.drain(..));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_before_wait_is_consumed_once_and_restart_clears_close() {
        wake();
        assert!(wait(Duration::ZERO));
        assert!(!wait(Duration::ZERO));
        close();
        assert!(wait(Duration::ZERO));
        reopen();
        assert!(!wait(Duration::ZERO));
    }
}
