//! 基础控件绘制 (立即模式): 文字、按钮、顶栏。只负责画, 命中区域由调用方登记到 `cx.hits`。
//!
//! 尺寸约定按 300 ppi 设计 (KPW5), 由 `Metrics` 按实际 dpi/分辨率缩放;
//! 触控目标不小于 ~9 mm (≈ 106 px @300ppi), 与 Python 0.8.0 widgets.py 的下限一致。

use kn_render::{Bitmap, FontId, FontStore, GlyphCache, Rect, TextStyle};

use crate::hits::{HitId, Hits};
use crate::theme::Theme;

/// 与屏幕相关的尺寸 (按 dpi 缩放后的像素)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub scale: f32,
    /// 正文 UI 字号
    pub body: f32,
    pub small: f32,
    pub tiny: f32,
    pub title: f32,
    pub hero: f32,
    /// 最小触控尺寸
    pub touch: u32,
    pub margin: u32,
    pub radius: u32,
}

impl Metrics {
    /// 以 KPW5 (1236x1648, 300 ppi) 为基准按宽高缩放, 上限 1.15 (Scribe 不再放大)。
    /// 下限 0.45: 600x800 (167 ppi, 入门款/KT) 要 0.485、758x1024 (PW1/PW2) 要 0.61 才放得下,
    /// 物理尺寸与 KPW5 接近 (宽度都是 ~3.6–4.1 英寸)。Python 版的 0.75 下限会让版面溢出屏幕。
    pub fn for_screen(width: u32, height: u32) -> Self {
        let scale = (width as f32 / 1236.0).min(height as f32 / 1648.0).clamp(0.45, 1.15);
        let px = |v: f32| (v * scale).round();
        Metrics {
            scale,
            body: px(40.0),
            small: px(33.0),
            tiny: px(27.0),
            title: px(50.0),
            hero: px(90.0),
            touch: px(106.0) as u32,
            margin: px(48.0) as u32,
            radius: px(12.0) as u32,
        }
    }
}

/// 绘制文字所需的资源 (从 Cx 借出)。
pub struct Ink<'a> {
    pub fonts: &'a FontStore,
    pub glyphs: &'a mut GlyphCache,
    pub chain: &'a [FontId],
}

impl<'a> Ink<'a> {
    pub fn style(&self, size: f32) -> TextStyle<'a> {
        TextStyle { fonts: self.chain, size_px: size }
    }

    pub fn width(&self, text: &str, size: f32) -> f32 {
        self.fonts.measure(text, &self.style(size))
    }

    /// 左对齐, 以 `top` 为文字行顶部。返回宽度。
    pub fn text(&mut self, frame: &mut Bitmap, x: i32, top: i32, text: &str, size: f32, color: u8) -> f32 {
        let style = self.style(size);
        let m = self.fonts.line_metrics(&style);
        self.glyphs.draw_text(self.fonts, frame, x as f32, top as f32 + m.ascent, text, &style, color)
    }

    // 字体的行框可能包含不对称留白，且中英文常来自不同字体。
    // 以实际字形上下边界为准，不改变正文排版的行高和基线。
    pub(crate) fn centered_baseline(&mut self, rect: Rect, text: &str, size: f32) -> f32 {
        let style = self.style(size);
        let (top, bottom) = self.glyphs.ink_y_bounds(self.fonts, &style, text).unwrap_or((0, 0));
        rect.y as f32 + ((rect.h as i32 - top - bottom) as f32 / 2.0).round()
    }

    pub(crate) fn at_baseline(&mut self, frame: &mut Bitmap, x: i32, baseline: f32, text: &str, size: f32, color: u8) -> f32 {
        let style = self.style(size);
        self.glyphs.draw_text(self.fonts, frame, x as f32, baseline, text, &style, color)
    }

    /// 左对齐，沿给定行的垂直中线绘制已裁好的单行文本。
    pub fn text_mid(&mut self, frame: &mut Bitmap, x: i32, row: Rect, text: &str, size: f32, color: u8) {
        let baseline = self.centered_baseline(row, text, size);
        self.at_baseline(frame, x, baseline, text, size, color);
    }

    /// 在矩形内水平垂直居中 (超宽时截断加省略号)。
    pub fn text_centered(&mut self, frame: &mut Bitmap, rect: Rect, text: &str, size: f32, color: u8) {
        let style = self.style(size);
        let (fitted, w) = self.fonts.fit_width(text, &style, rect.w as f32);
        let x = rect.x + ((rect.w as f32 - w) / 2.0).round() as i32;
        self.text_mid(frame, x, rect, &fitted, size, color);
    }

    /// 截断到 max_width 以内, 超出时末尾加 "…"。
    pub fn fit(&self, text: &str, size: f32, max_width: f32) -> String {
        self.fonts.fit(text, &self.style(size), max_width)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    /// 浅灰底 + 加粗实线框 + 深色字 (主要/选中操作; 避免大面积纯黑填充造成残影)
    Primary,
    /// 背景底 + 细灰框 + 深色字 (次要操作)
    Secondary,
    /// 不可用 (灰框灰字)
    Disabled,
}

pub fn button(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, label: &str, style: ButtonStyle) {
    let (fill, outline, lw, text) = match style {
        ButtonStyle::Primary => (theme.light, theme.foreground, (4.0 * m.scale).round().max(3.0) as u32, theme.foreground),
        ButtonStyle::Secondary => (theme.background, theme.muted, 2, theme.foreground),
        ButtonStyle::Disabled => (theme.background, theme.mid, 2, theme.muted),
    };
    frame.rounded_rect(rect, m.radius, Some(fill), Some(outline), lw);
    ink.text_centered(frame, rect.inflate(-8), label, m.small, text);
}

/// 顶栏右端的图标按钮 (命中区域 = 顶栏右端 h×h 的方块, 由调用方登记)。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderIcon {
    Home,
    Search,
}

/// 顶栏: 返回箭头 (可选)、标题、可选附注、主页图标 (可选)。返回顶栏矩形。
pub fn header(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, title: &str, status: &str, back: bool, home: bool) -> Rect {
    header_with_icon(ink, frame, theme, m, title, status, back, home.then_some(HeaderIcon::Home))
}

/// [`header`] 的一般形式: 右端可以是主页或搜索图标。
#[allow(clippy::too_many_arguments)]
pub fn header_with_icon(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, title: &str, status: &str, back: bool, icon_kind: Option<HeaderIcon>) -> Rect {
    let h = (m.touch as f32 * 1.1) as u32;
    let bar = Rect::new(0, 0, frame.width(), h);
    frame.fill_rect(bar, theme.light);
    let cy = h as f32 / 2.0;
    let icon = (h as f32 * 0.22).max(14.0);
    let line = (4.0 * m.scale).max(3.0);
    if back {
        let cx = h as f32 / 2.0;
        frame.line(cx + icon, cy, cx - icon, cy, line, theme.foreground);
        frame.line(cx - icon, cy, cx, cy - icon, line, theme.foreground);
        frame.line(cx - icon, cy, cx, cy + icon, line, theme.foreground);
    }
    let mut right = frame.width() as f32;
    if icon_kind == Some(HeaderIcon::Search) {
        // 放大镜: 圆 + 右下手柄
        let cx = frame.width() as f32 - h as f32 / 2.0 - icon * 0.25;
        let cy = cy - icon * 0.25;
        let r = icon * 0.72;
        let steps = 28;
        for i in 0..steps {
            let a0 = i as f32 / steps as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / steps as f32 * std::f32::consts::TAU;
            frame.line(cx + r * a0.cos(), cy + r * a0.sin(), cx + r * a1.cos(), cy + r * a1.sin(), line, theme.foreground);
        }
        let d = r * std::f32::consts::FRAC_1_SQRT_2;
        frame.line(cx + d, cy + d, cx + d + icon * 0.6, cy + d + icon * 0.6, line * 1.4, theme.foreground);
        right -= h as f32;
    }
    if icon_kind == Some(HeaderIcon::Home) {
        let cx = frame.width() as f32 - h as f32 / 2.0;
        let s = icon * 0.9;
        frame.line(cx - s, cy, cx, cy - s, line, theme.foreground);
        frame.line(cx, cy - s, cx + s, cy, line, theme.foreground);
        frame.line(cx - s + 3.0, cy, cx - s + 3.0, cy + s, line, theme.foreground);
        frame.line(cx + s - 3.0, cy, cx + s - 3.0, cy + s, line, theme.foreground);
        frame.line(cx - s + 3.0, cy + s, cx + s - 3.0, cy + s, line, theme.foreground);
        right -= h as f32;
    }
    if !status.is_empty() {
        let w = ink.width(status, m.tiny);
        right -= w + m.margin as f32 / 2.0;
        ink.text_mid(frame, right as i32, bar, status, m.tiny, theme.foreground);
    }
    let side = h as i32 + m.margin as i32;
    let inset = side.max(frame.width() as i32 - right as i32);
    let title_rect = Rect::new(inset, 0, (frame.width() as i32 - 2 * inset).max(0) as u32, h);
    ink.text_centered(frame, title_rect, title, m.title, theme.foreground);
    frame.fill_rect(Rect::new(0, bar.bottom() - 1, frame.width(), 1), theme.mid);
    bar
}

// ---------------------------------------------------------------------------
// 1.0 组件 (规范见 rust/UI-DESIGN.md)。都只负责画和登记命中区域, 不保存状态。
// ---------------------------------------------------------------------------

impl Metrics {
    /// 发现页的分类与搜索两行等高，翻页前后使用相同的预留高度。
    pub fn discover_controls_h(&self) -> u32 {
        let gap = self.section_gap();
        gap + self.touch * 2 + gap / 2 + gap
    }

    /// 列表行高 (无封面)
    pub fn row_h(&self) -> u32 {
        (self.touch as f32 * 1.35) as u32
    }

    /// 带封面的列表行高
    pub fn row_h_cover(&self) -> u32 {
        (self.touch as f32 * 1.9) as u32
    }

    pub fn header_h(&self) -> u32 {
        (self.touch as f32 * 1.1) as u32
    }

    pub fn tab_bar_h(&self) -> u32 {
        (self.touch as f32 * 1.15) as u32
    }

    pub fn pager_h(&self) -> u32 {
        self.touch
    }

    pub fn option_h(&self) -> u32 {
        (self.touch as f32 * 1.48).round() as u32
    }

    pub fn section_gap(&self) -> u32 {
        (self.margin / 3).max(8)
    }
}

/// 底部标签栏。标签的命中 id 为 first_id + 序号。返回标签栏矩形。
#[allow(clippy::too_many_arguments)]
pub fn tab_bar(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, tabs: &[&str], active: usize, first_id: u32) -> Rect {
    let h = m.tab_bar_h();
    let bar = Rect::new(0, frame.height() as i32 - h as i32, frame.width(), h);
    frame.fill_rect(bar, theme.background);
    frame.fill_rect(Rect::new(0, bar.y, bar.w, 2), theme.mid);
    let n = tabs.len().max(1) as i32;
    let pad = (m.margin / 4) as i32;
    let cell_w = bar.w as i32 / n;
    let ind_h = (8.0 * m.scale).round().max(5.0) as u32;
    for (i, label) in tabs.iter().enumerate() {
        let cell = Rect::new(i as i32 * cell_w, bar.y + 2, cell_w as u32, h - 2);
        let ind = Rect::new(cell.x + pad, bar.y + 2, (cell_w - 2 * pad).max(1) as u32, ind_h);
        if i == active {
            frame.rounded_rect(ind, ind_h / 2, Some(theme.foreground), None, 0);
            ink.text_centered(frame, cell, label, m.body, theme.foreground);
        } else {
            ink.text_centered(frame, cell, label, m.body, theme.muted);
        }
        // 整格可点, 按下只反相顶部指示条 (极小纯黑白块, 不留残影)
        hits.add(HitId(first_id + i as u32), cell).feedback_shape(ind, ind_h / 2);
    }
    bar
}

/// 列表行: 标题 (body, 单行) / 副标题 (small, muted) / 右侧 meta (small, muted), 底部内缩分隔线。
/// 命中区域由调用方登记 (整行)。
#[allow(clippy::too_many_arguments)]
pub fn list_row(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, title: &str, subtitle: &str, meta: &str) {
    let side = m.margin as i32;
    let mut right = rect.right() - side;
    if !meta.is_empty() {
        let w = ink.width(meta, m.small).ceil() as i32;
        right -= w + side / 2;
    }
    let width = (right - rect.x - side).max(0) as f32;
    let title_h = (m.body * 1.25) as i32;
    let sub_h = (m.small * 1.25) as i32;
    let block = if subtitle.is_empty() { title_h } else { title_h + sub_h + (m.small * 0.3) as i32 };
    let top = rect.y + (rect.h as i32 - block) / 2;
    let title = ink.fit(title, m.body, width);
    let row = Rect::new(rect.x, top, rect.w, title_h as u32);
    ink.text_mid(frame, rect.x + side, row, &title, m.body, theme.foreground);
    if !meta.is_empty() {
        ink.text_mid(frame, right + side / 2, row, meta, m.small, theme.muted);
    }
    if !subtitle.is_empty() {
        let subtitle = ink.fit(subtitle, m.small, (rect.right() - side - rect.x - side) as f32);
        ink.text_mid(frame, rect.x + side, Rect::new(rect.x, top + block - sub_h, rect.w, sub_h as u32), &subtitle, m.small, theme.muted);
    }
    frame.fill_rect(Rect::new(rect.x + side, rect.bottom() - 1, (rect.w as i32 - 2 * side).max(0) as u32, 1), theme.mid);
}

/// 带封面的列表行里封面占的矩形 (纵横比 ~0.72, 贴左对齐, 上下留 margin/2 的边)。
/// 调用方用它的宽高向封面缓存要图, 再把结果传给 [`list_row_cover`]。
pub fn cover_slot(m: &Metrics, rect: Rect) -> Rect {
    let side = m.margin as i32;
    let pad = side / 2;
    let cover_h = (rect.h as i32 - 2 * pad).max(1);
    let cover_w = ((cover_h as f32) * 0.72) as i32;
    Rect::new(rect.x + side, rect.y + pad, cover_w.max(1) as u32, cover_h as u32)
}

/// 列表行 (带封面): 封面居左 (见 [`cover_slot`]), 标题 (body) / 副标题 (small muted) /
/// meta (small muted) 居右, 底部内缩分隔线。用 `Metrics::row_h_cover`。
/// `cover` 为 `None` 时画一个细描边圆角占位框 (不画内容, 与 UI-DESIGN 的约定一致)。
#[allow(clippy::too_many_arguments)]
pub fn list_row_cover(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, cover: Option<&Bitmap>, title: &str, subtitle: &str, meta: &str) {
    list_row_cover_badged(ink, frame, theme, m, rect, cover, "", title, subtitle, meta);
}

/// 同 [`list_row_cover`], 书名前面多一个灰底圆角小框写 `badge` (书目的分类 / 等级, 对应网页 BookCard
/// 封面上的角标; 放在书名前不挡封面)。`badge` 为空时不画。
#[allow(clippy::too_many_arguments)]
pub fn list_row_cover_badged(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, cover: Option<&Bitmap>, badge: &str, title: &str, subtitle: &str, meta: &str) {
    let side = m.margin as i32;
    let pad = side / 2;
    let cover_rect = cover_slot(m, rect);
    match cover {
        Some(img) => {
            let dx = cover_rect.x + (cover_rect.w as i32 - img.width() as i32) / 2;
            let dy = cover_rect.y + (cover_rect.h as i32 - img.height() as i32) / 2;
            frame.blit(img, img.bounds(), dx, dy);
        }
        None => frame.rounded_rect(cover_rect, (m.radius / 2).max(4), None, Some(theme.mid), 2),
    }
    let text_x = cover_rect.right() + pad;
    let text_w = (rect.right() - side - text_x).max(0) as f32;
    let title_h = (m.body * 1.25) as i32;
    let sub_h = (m.small * 1.25) as i32;
    let mut y = rect.y + pad;
    let mut title_x = text_x;
    if !badge.is_empty() {
        let size = m.tiny;
        let bh = (size * 1.4).round() as i32;
        let inner = (size * 0.4).round() as i32;
        let bw = (ink.width(badge, size).ceil() as i32 + 2 * inner).min((text_w as i32 / 2).max(0));
        // 与书名同一行竖直居中
        let by = y + (title_h - bh) / 2;
        let r = Rect::new(text_x, by, bw.max(0) as u32, bh as u32);
        frame.rounded_rect(r, (m.radius / 2).max(4), Some(theme.light), None, 0);
        ink.text_centered(frame, r, badge, size, theme.foreground);
        title_x += bw + inner;
    }
    let fitted_title = ink.fit(title, m.body, (text_x as f32 + text_w - title_x as f32).max(0.0));
    let title_row = Rect::new(text_x, y, text_w as u32, title_h as u32);
    ink.text_mid(frame, title_x, title_row, &fitted_title, m.body, theme.foreground);
    y += title_h + (m.small * 0.3) as i32;
    if !subtitle.is_empty() {
        let fitted = ink.fit(subtitle, m.small, text_w);
        ink.text_mid(frame, text_x, Rect::new(text_x, y, text_w as u32, sub_h as u32), &fitted, m.small, theme.muted);
        y += sub_h + (m.small * 0.2) as i32;
    }
    if !meta.is_empty() {
        let fitted = ink.fit(meta, m.small, text_w);
        ink.text_mid(frame, text_x, Rect::new(text_x, y, text_w as u32, sub_h as u32), &fitted, m.small, theme.muted);
    }
    frame.fill_rect(Rect::new(rect.x + side, rect.bottom() - 1, (rect.w as i32 - 2 * side).max(0) as u32, 1), theme.mid);
}

/// 分页条: 上一页 · n / m · 下一页。到头的按钮置灰且不可点。
#[allow(clippy::too_many_arguments)]
pub fn pager(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, page: usize, pages: usize, prev_id: HitId, next_id: HitId) {
    let pages = pages.max(1);
    pager_with_label(ink, frame, hits, theme, m, rect, &format!("{} / {}", page + 1, pages), page > 0, page + 1 < pages, prev_id, next_id);
}

/// 同一组翻页按钮, 允许页面显示批次/本地屏数等自己的页码。
#[allow(clippy::too_many_arguments)]
pub fn pager_with_label(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, label: &str, has_prev: bool, has_next: bool, prev_id: HitId, next_id: HitId) {
    let side = m.margin as i32;
    let bw = ((rect.w as i32 - 2 * side) / 3).max(0) as u32;
    let prev = Rect::new(rect.x + side, rect.y, bw, rect.h);
    let next = Rect::new(rect.right() - side - bw as i32, rect.y, bw, rect.h);
    ink.text_centered(frame, prev, "上一页", m.small, if has_prev { theme.foreground } else { theme.mid });
    ink.text_centered(frame, next, "下一页", m.small, if has_next { theme.foreground } else { theme.mid });
    ink.text_centered(frame, Rect::new(prev.right(), rect.y, (next.x - prev.right()).max(0) as u32, rect.h), label, m.small, theme.muted);
    hits.add(prev_id, prev).enabled(has_prev).no_feedback();
    hits.add(next_id, next).enabled(has_next).no_feedback();
}

/// 分段选择: 等宽按钮, 当前项为 Primary。命中 id 为 first_id + 序号。
#[allow(clippy::too_many_arguments)]
pub fn segmented(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, options: &[&str], active: usize, first_id: u32) {
    let n = options.len().max(1) as i32;
    let gap = (m.margin / 3) as i32;
    let w = ((rect.w as i32 - gap * (n - 1)) / n).max(0) as u32;
    for (i, label) in options.iter().enumerate() {
        let r = Rect::new(rect.x + i as i32 * (w as i32 + gap), rect.y, w, rect.h);
        let style = if i == active { ButtonStyle::Primary } else { ButtonStyle::Secondary };
        button(ink, frame, theme, m, r, label, style);
        hits.add(HitId(first_id + i as u32), r).rounded(m.radius);
    }
}

/// 卡片底框 (圆角 + 2 px 描边)。
pub fn card(frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect) {
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(theme.foreground), 2);
}

/// 模态对话框: 居中卡片 (80% 宽), 标题 + 若干行文字 + 底部按钮行 (超过 3 个时每行 2 个折行)。
/// 先登记一个覆盖全屏、无反馈的命中区域 (id = u32::MAX) 吞掉框外点击, 再登记按钮。返回对话框矩形。
#[allow(clippy::too_many_arguments)]
pub fn dialog(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, title: &str, lines: &[&str], buttons: &[(&str, HitId, ButtonStyle)]) -> Rect {
    let (fw, fh) = (frame.width(), frame.height());
    let w = (fw as f32 * 0.8) as u32;
    let pad = m.margin as i32;
    let inner = w as i32 - 2 * pad;
    let line_h = (m.body * 1.5) as i32;
    let title_h = if title.is_empty() { 0 } else { (m.title * 1.5) as i32 };
    let btn_h = m.touch as i32;
    let gap = pad / 2;
    let cols = if buttons.len() <= 3 { buttons.len().max(1) } else { 2 };
    let rows = buttons.len().max(1).div_ceil(cols) as i32;
    let btns_h = rows * btn_h + (rows - 1) * gap;
    let h = pad + title_h + line_h * lines.len() as i32 + gap + btns_h + pad;
    let rect = Rect::new((fw - w) as i32 / 2, (fh as i32 - h) / 2, w, h as u32);
    hits.add(HitId(u32::MAX), frame.bounds()).no_feedback();
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(theme.foreground), 3);
    let mut y = rect.y + pad;
    if !title.is_empty() {
        let t = ink.fit(title, m.title, inner as f32);
        ink.text_centered(frame, Rect::new(rect.x + pad, y, inner as u32, title_h as u32), &t, m.title, theme.foreground);
        y += title_h;
    }
    for line in lines {
        let t = ink.fit(line, m.body, inner as f32);
        ink.text_centered(frame, Rect::new(rect.x + pad, y, inner as u32, line_h as u32), &t, m.body, theme.foreground);
        y += line_h;
    }
    y += gap;
    for chunk in buttons.chunks(cols) {
        let n = chunk.len() as i32;
        let bw = ((inner - gap * (n - 1)) / n).max(0) as u32;
        for (i, (label, id, style)) in chunk.iter().enumerate() {
            let r = Rect::new(rect.x + pad + i as i32 * (bw as i32 + gap), y, bw, btn_h as u32);
            button(ink, frame, theme, m, r, label, *style);
            hits.add(*id, r).rounded(m.radius);
        }
        y += btn_h + gap;
    }
    rect
}

/// 提示条: 白底粗边框圆角条, 水平居中, 底边在 bottom (避免实心黑块退场残影)。
pub fn toast(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, text: &str, bottom: i32) -> Rect {
    let max_w = frame.width() - 2 * m.margin;
    let text = ink.fit(text, m.small, (max_w - 2 * m.margin) as f32);
    let w = (ink.width(&text, m.small).ceil() as u32 + 2 * m.margin).min(max_w);
    let h = (m.small * 2.2) as u32;
    let rect = Rect::new((frame.width() - w) as i32 / 2, bottom - h as i32, w, h);
    let lw = (3.0 * m.scale).round().max(2.0) as u32;
    frame.rounded_rect(rect, h / 2, Some(theme.background), Some(theme.foreground), lw);
    ink.text_centered(frame, rect, &text, m.small, theme.foreground);
    rect
}

/// 居中的状态文字 (加载中 / 空 / 出错), 可带一个主按钮。
#[allow(clippy::too_many_arguments)]
pub fn state_message(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, area: Rect, text: &str, action: Option<(&str, HitId)>) {
    let line_h = (m.body * 1.6) as i32;
    let lines: Vec<&str> = text.lines().collect();
    let btn_h = if action.is_some() { m.touch as i32 + m.margin as i32 } else { 0 };
    let total = line_h * lines.len() as i32 + btn_h;
    let mut y = area.y + (area.h as i32 - total) / 2;
    for line in lines {
        let t = ink.fit(line, m.body, (area.w - 2 * m.margin) as f32);
        ink.text_centered(frame, Rect::new(area.x, y, area.w, line_h as u32), &t, m.body, theme.muted);
        y += line_h;
    }
    if let Some((label, id)) = action {
        let w = (area.w as f32 * 0.45) as u32;
        let r = Rect::new(area.x + (area.w - w) as i32 / 2, y + m.margin as i32 / 2, w, m.touch);
        button(ink, frame, theme, m, r, label, ButtonStyle::Primary);
        hits.add(id, r).rounded(m.radius);
    }
}

/// 按字符宽折行, 保留显式换行并避免常见标点出现在行首。
pub fn wrap(ink: &Ink, text: &str, size: f32, max_width: f32) -> Vec<String> {
    const NO_LINE_START: &str = "，。、；：！？）」』】》〉”’…—,.;:!?)";
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    for segment in text.split('\n') {
        let mut current = String::new();
        for ch in segment.chars() {
            let mut candidate = current.clone();
            candidate.push(ch);
            if ink.width(&candidate, size) > max_width && !current.is_empty() && !NO_LINE_START.contains(ch) {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
        lines.push(current);
    }
    lines
}

/// 选项胶囊按钮: 内边距居中两行 (顶部 muted 标签 + 底部 foreground 值), 不与圆角边框碰撞。
#[allow(clippy::too_many_arguments)]
pub fn option_button(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, name: &str, value: &str, id: HitId) {
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(theme.muted), 2);
    let pad = (m.margin / 5).max(8) as i32;
    let inner = rect.inflate(-pad);
    let name_h = (m.tiny * 1.15).round() as i32;
    let val_h = (m.small * 1.15).round() as i32;
    let gap = (m.tiny * 0.25).round().max(2.0) as i32;
    let total = name_h + gap + val_h;
    let top = inner.y + ((inner.h as i32 - total) / 2).max(0);
    let fitted_name = ink.fit(name, m.tiny, inner.w.max(1) as f32);
    let fitted_val = ink.fit(value, m.small, inner.w.max(1) as f32);
    ink.text_centered(frame, Rect::new(inner.x, top, inner.w, name_h.max(1) as u32), &fitted_name, m.tiny, theme.muted);
    ink.text_centered(frame, Rect::new(inner.x, top + name_h + gap, inner.w, val_h.max(1) as u32), &fitted_val, m.small, theme.foreground);
    hits.add(id, rect).rounded(m.radius);
}

/// 矢量右箭头 `›`，避免不同字体对符号的字形宽度与高度差异。
pub fn chevron_right(frame: &mut Bitmap, rect: Rect, scale: f32, color: u8) {
    let cx = rect.x as f32 + rect.w as f32 / 2.0;
    let cy = rect.y as f32 + rect.h as f32 / 2.0;
    let half = (rect.w.min(rect.h) as f32 * 0.24).max(5.0);
    let thick = (3.2 * scale).max(2.0);
    frame.line(cx - half * 0.45, cy - half, cx + half * 0.45, cy, thick, color);
    frame.line(cx + half * 0.45, cy, cx - half * 0.45, cy + half, thick, color);
}

/// 墨水屏低残影胶囊开关：开启浅灰底加粗框 + 右深色钮 + 左「开」；关闭白底细灰框 + 左灰钮 + 右「关」。
pub fn switch_pill(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, on: bool) {
    let r = (rect.h / 2).max(m.radius);
    let knob = (rect.h as i32 - (12.0 * m.scale).round().max(8.0) as i32).max(12) as u32;
    let inset = ((rect.h - knob) / 2) as i32;
    if on {
        let lw = (3.0 * m.scale).round().max(2.0) as u32;
        frame.rounded_rect(rect, r, Some(theme.light), Some(theme.foreground), lw);
        let kr = Rect::new(rect.right() - inset - knob as i32, rect.y + inset, knob, knob);
        frame.rounded_rect(kr, knob / 2, Some(theme.foreground), None, 0);
        let label_r = Rect::new(rect.x + inset, rect.y, (kr.x - rect.x - inset).max(1) as u32, rect.h);
        ink.text_centered(frame, label_r, "开", m.small, theme.foreground);
    } else {
        frame.rounded_rect(rect, r, Some(theme.background), Some(theme.muted), 2);
        let kr = Rect::new(rect.x + inset, rect.y + inset, knob, knob);
        frame.rounded_rect(kr, knob / 2, Some(theme.muted), None, 0);
        let label_r = Rect::new(kr.right(), rect.y, (rect.right() - inset - kr.right()).max(1) as u32, rect.h);
        ink.text_centered(frame, label_r, "关", m.small, theme.muted);
    }
}

/// 带右侧下拉小三角 `▾` 的次要圆角选择按钮。
pub fn select_button(ink: &mut Ink, frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, label: &str, enabled: bool) {
    let fg = if enabled { theme.foreground } else { theme.muted };
    let border = if enabled { theme.muted } else { theme.mid };
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(border), 2);
    let pad = (m.margin / 4).max(8) as i32;
    let tri = (m.small * 0.42).round().max(8.0) as i32;
    let tri_space = tri + pad * 2;
    let text_rect = Rect::new(
        rect.x + pad,
        rect.y,
        (rect.w as i32 - pad - tri_space).max(1) as u32,
        rect.h,
    );
    let fitted = ink.fit(label, m.small, text_rect.w as f32);
    ink.text_centered(frame, text_rect, &fitted, m.small, fg);
    let cx = rect.right() - pad - tri / 2;
    let cy = rect.y + rect.h as i32 / 2;
    let thick = (2.8 * m.scale).max(2.0);
    let half_w = tri as f32 * 0.55;
    let half_h = tri as f32 * 0.35;
    frame.line(cx as f32 - half_w, cy as f32 - half_h, cx as f32, cy as f32 + half_h, thick, fg);
    frame.line(cx as f32, cy as f32 + half_h, cx as f32 + half_w, cy as f32 - half_h, thick, fg);
}

/// 带圆形拇指滑块的轨道绘制（供滑条行与阅读器章内进度条共用）。
pub fn slider_track(frame: &mut Bitmap, theme: &Theme, m: &Metrics, area: Rect, ratio: f32) {
    let knob = (area.h as f32 * 0.42).max(20.0 * m.scale).round() as i32;
    let track_h = (10.0 * m.scale).max(8.0) as i32;
    let track = track_rect(area, knob);
    let ty = area.y + (area.h as i32 - track_h) / 2;
    let clamped = ratio.clamp(0.0, 1.0);
    progress_bar(frame, theme, Rect::new(track.x, ty, track.w, track_h as u32), clamped);
    let fx = track.x + (track.w as f32 * clamped).round() as i32;
    let k = Rect::new(fx - knob / 2, area.y + (area.h as i32 - knob) / 2, knob as u32, knob as u32);
    frame.rounded_rect(k, knob as u32 / 2, Some(theme.background), Some(theme.foreground), 3);
}

/// 持久搜索栏：左侧矢量放大镜 + 关键词/占位符 + 非空时右侧独立可点清空 `×`。
#[allow(clippy::too_many_arguments)]
pub fn search_bar(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, query: &str, placeholder: &str, bar_id: HitId, clear_id: HitId) {
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(theme.muted), 2);
    let h = rect.h as f32;
    let line = (3.2 * m.scale).max(2.2);
    let icon_r = (h * 0.16).max(8.0);
    let cx = rect.x as f32 + h * 0.46 - icon_r * 0.2;
    let cy = rect.y as f32 + h * 0.48 - icon_r * 0.2;
    let steps = 20;
    for i in 0..steps {
        let a0 = i as f32 / steps as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / steps as f32 * std::f32::consts::TAU;
        frame.line(
            cx + icon_r * a0.cos(),
            cy + icon_r * a0.sin(),
            cx + icon_r * a1.cos(),
            cy + icon_r * a1.sin(),
            line,
            theme.muted,
        );
    }
    let d = icon_r * std::f32::consts::FRAC_1_SQRT_2;
    frame.line(cx + d, cy + d, cx + d + icon_r * 0.65, cy + d + icon_r * 0.65, line * 1.2, theme.muted);

    let text_x = rect.x + (h * 0.82).round() as i32;
    let has_query = !query.trim().is_empty();
    let clear_w = if has_query { rect.h as i32 } else { (m.margin / 3).max(8) as i32 };
    let text_w = (rect.right() - clear_w - text_x).max(1) as f32;
    let (shown, color) = if has_query {
        (ink.fit(query, m.small, text_w), theme.foreground)
    } else {
        (ink.fit(placeholder, m.small, text_w), theme.muted)
    };
    ink.text_mid(frame, text_x, rect, &shown, m.small, color);
    if has_query {
        let clear_rect = Rect::new(rect.right() - rect.h as i32, rect.y, rect.h, rect.h);
        let x_half = (h * 0.14).max(7.0);
        let x_cx = clear_rect.x as f32 + clear_rect.w as f32 / 2.0;
        let x_cy = clear_rect.y as f32 + clear_rect.h as f32 / 2.0;
        frame.line(x_cx - x_half, x_cy - x_half, x_cx + x_half, x_cy + x_half, line, theme.muted);
        frame.line(x_cx + x_half, x_cy - x_half, x_cx - x_half, x_cy + x_half, line, theme.muted);
        let main_rect = Rect::new(rect.x, rect.y, (clear_rect.x - rect.x).max(1) as u32, rect.h);
        hits.add(bar_id, main_rect).rounded(m.radius);
        hits.add(clear_id, clear_rect).rounded(m.radius);
    } else {
        hits.add(bar_id, rect).rounded(m.radius);
    }
}

/// 胶囊进度条 (ratio 夹在 0.0..=1.0)。
pub fn progress_bar(frame: &mut Bitmap, theme: &Theme, rect: Rect, ratio: f32) {
    let radius = (rect.h / 2).max(2);
    if rect.h >= 8 {
        frame.rounded_rect(rect, radius, Some(theme.background), Some(theme.mid), 2);
    } else {
        frame.rounded_rect(rect, radius, Some(theme.mid), None, 0);
    }
    let clamped = ratio.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let fill_w = ((rect.w as f32 * clamped).round() as u32).max(rect.h).min(rect.w);
        if fill_w > 0 {
            frame.rounded_rect(Rect::new(rect.x, rect.y, fill_w, rect.h), radius, Some(theme.foreground), None, 0);
        }
    }
}

/// −/＋ 按钮: 符号用矩形画 (系统字体里的全角 −/＋ 太小, 半角又太细)。
pub fn sign_button(frame: &mut Bitmap, theme: &Theme, m: &Metrics, rect: Rect, plus: bool, enabled: bool) {
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(if enabled { theme.muted } else { theme.mid }), 2);
    let color = if enabled { theme.foreground } else { theme.muted };
    let len = (rect.w.min(rect.h) as f32 * 0.36) as i32;
    let thick = (4.0 * m.scale).max(3.0) as i32;
    let (cx, cy) = (rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2);
    frame.fill_rect(Rect::new(cx - len / 2, cy - thick / 2, len as u32, thick as u32), color);
    if plus {
        frame.fill_rect(Rect::new(cx - thick / 2, cy - len / 2, thick as u32, len as u32), color);
    }
}

/// 滑条有效轨道矩形 (两端各留半个滑块直径, 端点也能点中)。
pub fn track_rect(area: Rect, knob: i32) -> Rect {
    Rect::new(area.x + knob / 2, area.y, (area.w as i32 - knob).max(1) as u32, area.h)
}

/// 滑条调节行: 名称 + 数值 | − | 进度滑条 | ＋。
#[allow(clippy::too_many_arguments)]
pub fn slider_row(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, area: Rect, label: &str, value_text: &str, label_w: i32, value: i32, max: i32, down_id: HitId, slider_id: HitId, up_id: HitId) {
    let btn = area.h as i32;
    let gap = (m.margin as f32 * 0.5) as i32;
    if label_w > 0 {
        ink.text_mid(frame, area.x, area, label, m.small, theme.foreground);
        let vw = ink.width(value_text, m.small).ceil() as i32;
        ink.text_mid(frame, area.x + label_w - gap - vw, area, value_text, m.small, theme.muted);
    }
    let minus = Rect::new(area.x + label_w, area.y, btn as u32, btn as u32);
    let plus = Rect::new(area.right() - btn, area.y, btn as u32, btn as u32);
    sign_button(frame, theme, m, minus, false, value > 0);
    hits.add(down_id, minus).rounded(m.radius).enabled(value > 0);
    sign_button(frame, theme, m, plus, true, value < max);
    hits.add(up_id, plus).rounded(m.radius).enabled(value < max);

    let slider_area = Rect::new(minus.right() + gap, area.y, (plus.x - gap - minus.right() - gap).max(1) as u32, btn as u32);
    let ratio = if max > 0 { value as f32 / max as f32 } else { 0.0 };
    slider_track(frame, theme, m, slider_area, ratio);
    hits.add(slider_id, slider_area).no_feedback();
}

/// 分页选择框每页可显示行数。
pub fn menu_dialog_rows(height: u32, m: &Metrics) -> usize {
    (height.saturating_sub(6 * m.margin + 3 * m.touch) / m.touch).max(1) as usize
}

/// 居中分页选择对话框 (两项 ["取消", X] 自动走横向双按钮确认框)。
#[allow(clippy::too_many_arguments)]
pub fn menu_dialog(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, title: &str, options: &[String], selected: Option<usize>, page: usize, cancel_id: HitId, prev_id: HitId, next_id: HitId, option_base: u32) -> Rect {
    let (fw, fh) = (frame.width(), frame.height());
    hits.add(cancel_id, frame.bounds()).no_feedback();
    if options.len() == 2 && options.first().is_some_and(|s| s == "取消") {
        return dialog(
            ink,
            frame,
            hits,
            theme,
            m,
            title,
            &[],
            &[(&options[0], HitId(option_base), ButtonStyle::Secondary), (&options[1], HitId(option_base + 1), ButtonStyle::Primary)],
        );
    }
    let rows = menu_dialog_rows(fh, m);
    let pages = options.len().div_ceil(rows).max(1);
    let page = page.min(pages - 1);
    let visible = options.len().saturating_sub(page * rows).min(rows);
    let has_cancel = options.iter().skip(page * rows).take(rows).any(|text| text == "取消");
    let w = fw * 4 / 5;
    let h = 2 * m.margin + m.touch * (visible as u32 + 1 + u32::from(!has_cancel) + u32::from(pages > 1));
    let r = Rect::new(((fw - w) / 2) as i32, ((fh - h) / 2) as i32, w, h);
    frame.rounded_rect(r, m.radius, Some(theme.background), Some(theme.foreground), 3);
    hits.add(HitId(u32::MAX), r).no_feedback();
    let pad = m.margin as i32;
    let inner_w = w - 2 * m.margin;
    let x = r.x + pad;
    let mut y = r.y + pad;
    ink.text_centered(frame, Rect::new(x, y, inner_w, m.touch), title, m.small, theme.foreground);
    y += m.touch as i32;
    for (i, text) in options.iter().enumerate().skip(page * rows).take(rows) {
        let br = Rect::new(x, y, inner_w, m.touch).inflate(-5);
        let style = if selected == Some(i) { ButtonStyle::Primary } else { ButtonStyle::Secondary };
        button(ink, frame, theme, m, br, text, style);
        hits.add(HitId(option_base + i as u32), br).rounded(m.radius);
        y += m.touch as i32;
    }
    if pages > 1 {
        pager(ink, frame, hits, theme, m, Rect::new(r.x, y, w, m.touch), page, pages, prev_id, next_id);
        y += m.touch as i32;
    }
    if !has_cancel {
        let br = Rect::new(x, y, inner_w, m.touch).inflate(-5);
        button(ink, frame, theme, m, br, "取消", ButtonStyle::Secondary);
        hits.add(cancel_id, br).rounded(m.radius);
    }
    r
}

/// 操作提示模态卡片: 居中卡片、自动折行条目、「感觉会忘记 / 我知道了」双按钮。
#[allow(clippy::too_many_arguments)]
pub fn tip_dialog(ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, title: &str, lines: &[&str], later_id: HitId, ok_id: HitId) -> Rect {
    let (fw, fh) = (frame.width(), frame.height());
    let w = ((fw as f32 * 0.88) as u32).min(fw.saturating_sub(m.margin));
    let pad = m.margin as i32;
    let inner = (w as i32 - 2 * pad).max(1);
    let bullet = "·  ";
    let bullet_w = ink.width(bullet, m.body).ceil() as i32;
    let line_h = (m.body * 1.45) as i32;
    let para_gap = (m.body * 0.45) as i32;
    let wrapped: Vec<Vec<String>> = lines.iter().map(|l| wrap(ink, l, m.body, (inner - bullet_w).max(1) as f32)).collect();
    let text_h: i32 = wrapped.iter().map(|p| p.len() as i32 * line_h + para_gap).sum();
    let title_h = (m.title * 1.6) as i32;
    let btn_h = m.touch as i32;
    let h = pad + title_h + pad / 3 + text_h + pad / 2 + btn_h + pad;
    let rect = Rect::new((fw - w) as i32 / 2, ((fh as i32 - h) / 2).max(0), w, h as u32);
    hits.add(HitId(u32::MAX), frame.bounds()).no_feedback();
    frame.rounded_rect(rect, m.radius, Some(theme.background), Some(theme.foreground), 3);
    let mut y = rect.y + pad;
    ink.text_centered(frame, Rect::new(rect.x + pad, y, inner as u32, title_h as u32), &format!("操作提示 · {title}"), m.title, theme.foreground);
    y += title_h + pad / 3;
    for para in &wrapped {
        for (i, line) in para.iter().enumerate() {
            if i == 0 {
                ink.text(frame, rect.x + pad, y, bullet, m.body, theme.foreground);
            }
            ink.text(frame, rect.x + pad + bullet_w, y, line, m.body, theme.foreground);
            y += line_h;
        }
        y += para_gap;
    }
    y += pad / 2;
    let gap = pad / 2;
    let bw = ((inner - gap) / 2).max(0) as u32;
    let buttons = [(later_id, "感觉会忘记", ButtonStyle::Secondary), (ok_id, "我知道了", ButtonStyle::Primary)];
    for (i, (id, label, style)) in buttons.into_iter().enumerate() {
        let r = Rect::new(rect.x + pad + i as i32 * (bw as i32 + gap), y, bw, btn_h as u32);
        button(ink, frame, theme, m, r, label, style);
        hits.add(id, r).rounded(m.radius);
    }
    rect
}

#[cfg(all(test, target_os = "android"))]
mod alignment_tests {
    use super::*;

    // 用实际栅格像素独立检查中心线，避免仅验证排版本身的计算公式。
    fn center_twice(frame: &Bitmap, area: Rect, max_gray: u8) -> i32 {
        let mut rows = (area.y..area.bottom()).filter(|&y| {
            (area.x..area.right()).any(|x| frame.get(x as u32, y as u32) <= max_gray)
        });
        let first = rows.next().expect("missing text");
        first + rows.last().unwrap_or(first) + 1
    }

    #[test]
    fn android_control_and_book_text_alignment() {
        let mut fonts = FontStore::new();
        let chain = [fonts.load_file(std::path::Path::new("/system/fonts/NotoSansCJK-Regular.ttc")).unwrap()];
        let mut glyphs = GlyphCache::new(2 * 1024 * 1024);
        let mut ink = Ink { fonts: &fonts, glyphs: &mut glyphs, chain: &chain };
        let theme = Theme::new(false);
        for (w, h) in [(600, 800), (1072, 1364), (1220, 2520)] {
            let m = Metrics::for_screen(w, h);
            let mut frame = Bitmap::new(w, m.row_h_cover(), theme.background);
            let r = Rect::new(0, 0, w, m.touch);
            for label in ["筛选", "Web小说", "登录", "R18", "上一页"] {
                button(&mut ink, &mut frame, &theme, &m, r, label, ButtonStyle::Primary);
                let mid = center_twice(&frame, r.inflate(-10), 150);
                assert!((mid - r.h as i32).abs() <= 3, "{label} {w}: {mid}");
            }
            for query in ["", "中文测试", "Test123"] {
                search_bar(&mut ink, &mut frame, &mut Hits::default(), &theme, &m, r, query, "搜索 Web 小说…", HitId(1), HitId(2));
                let area = Rect::new((r.h * 3 / 4) as i32, 5, w - 2 * r.h, r.h - 10);
                let mid = center_twice(&frame, area, 180);
                assert!((mid - r.h as i32).abs() <= 3, "{query} {w}: {mid}");
            }
            let row = frame.bounds();
            for badge in ["连载中", "已完结", "R18", "R18G"] {
                frame.fill_rect(row, 255);
                list_row_cover_badged(&mut ink, &mut frame, &theme, &m, row, None, badge, "中文标题", "", "");
                let x = cover_slot(&m, row).right() + m.margin as i32 / 2;
                let width = ink.width(badge, m.tiny).ceil() as u32 + 2 * (m.tiny * 0.4).round() as u32;
                let area = Rect::new(x, 0, width, m.touch);
                let gray = center_twice(&frame, area, 230);
                let label = center_twice(&frame, area, 150);
                let title = center_twice(&frame, Rect::new(area.right(), 0, w - area.right() as u32, m.touch), 150);
                assert!((gray - label).abs() <= 3 && (label - title).abs() <= 4,
                    "{badge} {w}: gray={gray} label={label} title={title}");
            }
        }
    }
}
