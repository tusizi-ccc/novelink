//! kn-ui: UI 运行时（Android 原生）。
//!
//! 模型（保留原版的立即模式渲染，去掉所有墨水屏/硬件专属机制）：
//!
//! - **立即模式渲染**：页面每次 `render` 把整帧画进后备缓冲，同时登记命中区域（`Hits`）。
//! - **差分重画**：只向 Android Bitmap 提交变化的像素。
//! - **按下反馈**：手指按下（`GestureKind::Down`）落在带 `feedback` 的命中区域时，立刻画出按下态并只重画那一块，
//!   抬起后执行动作并正常重绘。
//! - **单线程状态**：所有页面状态只在 UI 线程修改，且就放在页面结构体里。耗时工作交给 `Tasks` 线程池，
//!   结果按页面实例路由回 `Page::on_message`（页面已关闭则丢弃）。线程池分网络/本地/图片/后台四条队列（`Lane`），
//!   只拿来显示的任务可用 `spawn_droppable`：开工前页面已出栈就跳过。
//! - **主循环**：在平台事件总线上等待（Android：触摸 / Activity 生命周期 / 系统输入法共用一个条件变量），
//!   超时 = min(页面定时器, 提示条, 有空闲任务时 0)。
//!   没有事件时调用当前页面的 `on_idle`（如预渲染下一页），有手指按着时不调用。

mod app;
mod hits;
pub mod keyboard;
mod frame_cache;
mod tasks;
mod theme;
pub mod widgets;

pub use app::{
    clear_stop, render_once, request_stop, run, stop_requested, App, Backdrop, Cx, Delivery,
    Headless, Page, PageId, PagePoster, Spawner, Transition,
};
pub use hits::{HitId, Hits};
pub use tasks::{Lane, Poster, Submitter, Tasks, Waker};
pub use theme::Theme;
