//! 「关于 → 检查更新」：向 Novelink 的 GitHub Releases 查询新版本。
//!
//! 只读展示，不自动下载、不自动安装。有更新时给出发布页地址，由用户自己复制或
//! 交给系统浏览器（Android 上不额外申请权限，也没有静默安装的入口）。
//!
//! 入口：我的 → 关于 → 「检查更新」，或启动时的自动检查（`config.update_auto`）。

use super::*;
use crate::update::{self, Release};
use crate::Novelink;
use kn_platform::InputEvent;
use kn_render::{Bitmap, Rect};
use kn_ui::{Cx, Page, PageId, Transition};

/// 后台任务结果：检查成功则带回 Release，失败带回错误文本。
struct CheckResult(Result<Release, String>);

const HIT_BACK: u32 = 1;
const HIT_RECHECK: u32 = 2;

/// 检查阶段。
enum Phase {
    /// 正在查询
    Checking,
    /// 已是最新
    Current,
    /// 有新版本
    Available(Box<Release>),
    /// 出错
    Failed(String),
}

pub struct UpdatePage {
    phase: Phase,
    /// 本地版本（`CARGO_PKG_VERSION`）。
    local: String,
}

impl UpdatePage {
    pub fn new() -> Self {
        Self {
            phase: Phase::Checking,
            local: update::APP_VERSION.to_string(),
        }
    }

    /// 启动时被自动检查命中时用：直接打开「有更新」状态，不再查一次。
    pub fn with_release(release: Release) -> Self {
        Self {
            phase: Phase::Available(Box::new(release)),
            local: update::APP_VERSION.to_string(),
        }
    }

    fn start_check(&mut self, cx: &mut Cx<Novelink>) {
        self.phase = Phase::Checking;
        let timeout = std::time::Duration::from_secs(
            cx.app.config.timeout_secs.clamp(5, 30),
        );
        cx.spawn(move || CheckResult(update::check(timeout)));
        cx.request_redraw();
    }
}

impl Page<Novelink> for UpdatePage {
    fn id(&self) -> PageId {
        PageId(137)
    }

    fn enter(&mut self, cx: &mut Cx<Novelink>, returning: bool) {
        // 每次进入都重新查询（包括从别的页面返回），版本信息永远是最新的。
        let _ = returning;
        self.start_check(cx);
    }

    fn render(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        let m = cx.app.metrics;
        let theme = cx.theme;
        let chain = cx.app.ui_fonts.clone();
        let mut ink = Ink {
            fonts: &*cx.fonts,
            glyphs: &mut *cx.glyphs,
            chain: &chain,
        };
        let bar = widgets::header(&mut ink, frame, &theme, &m, "检查更新", "", true, false);
        cx.hits.add(HitId(HIT_BACK), Rect::new(0, 0, bar.h, bar.h));

        let side = m.margin as i32;
        let inner = (cx.width as i32 - 2 * side).max(1);
        let mut y = bar.bottom() as i32 + side;

        // 本地版本卡片
        let card_h = (m.body * 1.5 + m.small * 1.6 * 2.0) as i32 + side;
        let card = Rect::new(side, y, inner as u32, card_h as u32);
        widgets::card(frame, &theme, &m, card);
        let mut ty = card.y + side / 2;
        ink.text(frame, card.x + side / 2, ty, "当前版本", m.small, theme.muted);
        ty += (m.small * 1.6) as i32;
        ink.text(
            frame,
            card.x + side / 2,
            ty,
            &self.local,
            m.body,
            theme.foreground,
        );
        ty += (m.body * 1.5) as i32;
        ink.text(
            frame,
            card.x + side / 2,
            ty,
            &format!("来源 {}", update::PROJECT_URL),
            m.tiny,
            theme.muted,
        );
        y = card.bottom() as i32 + side / 2;

        // 状态区
        match &self.phase {
            Phase::Checking => {
                // 借出蒸汽交给 label（它自己取一次 Ink），所以先释放本地的 ink。
                drop(ink);
                label(
                    cx,
                    frame,
                    Rect::new(side, y, inner as u32, (m.body * 2.0) as u32),
                    "正在检查…",
                    true,
                );
                return;
            }
            Phase::Current => {
                ink.text(
                    frame,
                    side,
                    y,
                    "已是最新版本",
                    m.body,
                    theme.foreground,
                );
            }
            Phase::Failed(error) => {
                ink.text(frame, side, y, "检查失败", m.body, theme.foreground);
                y += (m.body * 1.6) as i32;
                let text = ink.fit(error, m.small, (inner - side) as f32);
                ink.text(frame, side, y, &text, m.small, theme.muted);
                y += (m.small * 1.6) as i32;
                let text2 = ink.fit(
                    &format!("可以稍后重试，或直接访问 {}", update::PROJECT_URL),
                    m.tiny,
                    (inner - side) as f32,
                );
                ink.text(frame, side, y, &text2, m.tiny, theme.muted);
            }
            Phase::Available(release) => {
                let tag = release.display_version().to_string();
                ink.text(
                    frame,
                    side,
                    y,
                    &format!("发现新版本 {tag}"),
                    m.body,
                    theme.foreground,
                );
                y += (m.body * 1.6) as i32;
                if !release.title.is_empty() {
                    let t = ink.fit(&release.title, m.small, (inner - side) as f32);
                    ink.text(frame, side, y, &t, m.small, theme.foreground);
                    y += (m.small * 1.5) as i32;
                }
                if release.prerelease {
                    ink.text(frame, side, y, "预发布版本", m.tiny, theme.muted);
                    y += (m.tiny * 1.8) as i32;
                }
                // 说明正文：按剩余高度截断，避免溢出屏幕。
                if !release.notes.is_empty() {
                    let line_h = (m.small * 1.35) as i32;
                    let bottom = cx.height as i32 - m.touch as i32 * 2 - side;
                    for line in release.notes.lines() {
                        if y + line_h > bottom {
                            ink.text(frame, side, y, "…", m.small, theme.muted);
                            break;
                        }
                        let fitted = ink.fit(line, m.small, inner as f32);
                        ink.text(frame, side, y, &fitted, m.small, theme.muted);
                        y += line_h;
                    }
                    y += side / 2;
                }
                // 下载地址（纯文本，方便长按复制或手抄）
                let url = ink.fit(
                    &format!("{}", release.page_url),
                    m.tiny,
                    inner as f32,
                );
                ink.text(frame, side, y, &url, m.tiny, theme.foreground);
            }
        }

        // 底部按钮：重新检查
        let btn = Rect::new(
            m.margin as i32,
            cx.height as i32 - m.touch as i32 - m.margin as i32,
            (cx.width - 2 * m.margin) as u32,
            m.touch,
        );
        let enabled = !matches!(self.phase, Phase::Checking);
        super::button(
            cx,
            frame,
            btn,
            if matches!(self.phase, Phase::Checking) {
                "检查中…"
            } else {
                "重新检查"
            },
            HIT_RECHECK,
            enabled,
        );
    }

    fn on_input(&mut self, cx: &mut Cx<Novelink>, event: &InputEvent) -> Transition<Novelink> {
        if super::back_pressed(event) {
            return Transition::Back;
        }
        match super::hit(cx, event) {
            Some(HIT_BACK) => Transition::Back,
            Some(HIT_RECHECK) if !matches!(self.phase, Phase::Checking) => {
                self.start_check(cx);
                Transition::None
            }
            _ => Transition::None,
        }
    }

    fn on_message(&mut self, cx: &mut Cx<Novelink>, msg: Box<dyn std::any::Any + Send>) {
        let Some(result) = msg.downcast::<CheckResult>().ok() else {
            return;
        };
        self.phase = match result.0 {
            Ok(release) => {
                if update::is_newer(release.display_version(), &self.local) {
                    Phase::Available(Box::new(release))
                } else {
                    Phase::Current
                }
            }
            Err(error) => Phase::Failed(error),
        };
        cx.request_redraw();
    }
}
