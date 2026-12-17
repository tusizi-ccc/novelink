mod bibliography;
pub mod book;
pub mod bookmarks;
pub mod choice;
pub mod cloud;
pub mod comments;
pub mod detail;
pub mod filters;
pub mod formatted;
pub mod library;
pub mod login;
pub mod me;
pub mod tips;
pub mod ranks;
pub mod reader;
pub mod settings;
pub mod stats;
pub mod storage;
pub mod text;
pub mod update;
mod volumes;

use crate::Novelink;
use kn_platform::{GestureKind, InputEvent};
use kn_render::{Bitmap, Rect};
use kn_ui::{
    widgets::{self, ButtonStyle, Ink},
    Cx, HitId,
};

pub fn back_pressed(event: &InputEvent) -> bool {
    matches!(event, InputEvent::Key { code: kn_platform::KeyCode::Back, pressed: true })
}

pub fn hit(cx: &Cx<Novelink>, event: &InputEvent) -> Option<u32> {
    // 标准页面和选择框约定 1 为返回或取消，保持与触摸相同的校验。
    if back_pressed(event) { return Some(1); }
    if let InputEvent::Gesture(g) = event {
        if g.kind == GestureKind::Tap {
            return cx
                .hits
                .at(kn_render::Point {
                    x: g.start.0,
                    y: g.start.1,
                })
                .map(|id| id.0);
        }
    }
    None
}
pub fn header(cx: &mut Cx<Novelink>, frame: &mut Bitmap, title: &str, back: bool) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::header(
        &mut ink,
        frame,
        &cx.theme,
        &m,
        title,
        "",
        back,
        false,
    );
    if back {
        cx.hits
            .add(HitId(1), Rect::new(0, 0, m.header_h(), m.header_h()))
            .no_feedback();
    }
}
pub const TAB_BASE: u32 = 900_000;
pub fn draw_tabs(cx: &mut Cx<Novelink>, frame: &mut Bitmap, active: usize) {
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::tab_bar(
        &mut ink,
        frame,
        cx.hits,
        &cx.theme,
        &cx.app.metrics,
        &["书架", "历史", "发现", "我的"],
        active,
        TAB_BASE,
    );
}
pub fn tab_input(
    cx: &Cx<Novelink>,
    event: &InputEvent,
    active: usize,
) -> Option<kn_ui::Transition<Novelink>> {
    if back_pressed(event) {
        return Some(if active == 0 { kn_ui::Transition::Exit } else { kn_ui::Transition::Home });
    }
    let id = hit(cx, event)?;
    let i = id.checked_sub(TAB_BASE)? as usize;
    if i > 3 {
        return None;
    }
    Some(if i == active {
        kn_ui::Transition::None
    } else {
        kn_ui::Transition::Root(match i {
            0 => Box::new(library::LibraryPage::shelf()),
            1 => Box::new(cloud::CloudPage::root(cloud::Mode::History)),
            2 => Box::new(library::LibraryPage::discover()),
            _ => Box::new(me::MePage::default()),
        })
    })
}
pub fn search_header(cx: &mut Cx<Novelink>, frame: &mut Bitmap, title: &str, back: bool, id: u32) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::header_with_icon(
        &mut ink,
        frame,
        &cx.theme,
        &m,
        title,
        "",
        back,
        Some(widgets::HeaderIcon::Search),
    );
    cx.hits
        .add(
            HitId(id),
            Rect::new(
                (cx.width - m.header_h()) as i32,
                0,
                m.header_h(),
                m.header_h(),
            ),
        )
        .no_feedback();
    if back {
        cx.hits
            .add(HitId(1), Rect::new(0, 0, m.header_h(), m.header_h()))
            .no_feedback();
    }
}
/// Keep standalone and edge cells inside the same horizontal content margins.
fn control_rect(width: u32, margin: u32, rect: Rect) -> Rect {
    let side = margin as i32;
    let left = rect.x.max(side - 5);
    let right = rect.right().min(width as i32 - side + 5).max(left);
    Rect::new(left, rect.y, (right - left) as u32, rect.h).inflate(-5)
}

pub fn selected_button(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    text: &str,
    id: u32,
    selected: bool,
) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::button(
        &mut ink,
        frame,
        &cx.theme,
        &m,
        control_rect(cx.width, m.margin, rect),
        text,
        if selected {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Secondary
        },
    );
    cx.hits
        .add(HitId(id), control_rect(cx.width, m.margin, rect))
        .rounded(m.radius);
}
pub fn label(cx: &mut Cx<Novelink>, frame: &mut Bitmap, rect: Rect, text: &str, muted: bool) {
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    ink.text_centered(
        frame,
        rect,
        text,
        cx.app.metrics.small,
        if muted {
            cx.theme.muted
        } else {
            cx.theme.foreground
        },
    );
}
pub fn option_button(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    title: &str,
    value: &str,
    id: u32,
) {
    let m = cx.app.metrics;
    let r = control_rect(cx.width, m.margin, rect);
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::option_button(
        &mut ink,
        frame,
        cx.hits,
        &cx.theme,
        &m,
        r,
        title,
        value,
        HitId(id),
    );
}
pub fn button(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    text: &str,
    id: u32,
    enabled: bool,
) {
    let r = control_rect(cx.width, cx.app.metrics.margin, rect);
    button_in_rect(cx, frame, r, text, id, enabled);
}

// 发现页工具栏已在布局时留好间距，绘制与点击都使用完整矩形。
fn button_in_rect(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    text: &str,
    id: u32,
    enabled: bool,
) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::button(
        &mut ink,
        frame,
        &cx.theme,
        &m,
        rect,
        text,
        if enabled {
            ButtonStyle::Secondary
        } else {
            ButtonStyle::Disabled
        },
    );
    cx.hits
        .add(HitId(id), rect)
        .enabled(enabled)
        .rounded(m.radius);
}
pub fn row(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    title: &str,
    subtitle: &str,
    meta: &str,
    id: Option<u32>,
) {
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    let show_chevron = meta == ">";
    widgets::list_row(
        &mut ink,
        frame,
        &cx.theme,
        &cx.app.metrics,
        rect,
        title,
        subtitle,
        if show_chevron { "" } else { meta },
    );
    if show_chevron {
        let m = cx.app.metrics;
        let ch = (m.small * 1.1).round().max(16.0) as u32;
        let chevron_rect = Rect::new(
            rect.right() - m.margin as i32 - ch as i32 / 2,
            rect.y + (rect.h as i32 - ch as i32) / 2,
            ch,
            ch,
        );
        widgets::chevron_right(frame, chevron_rect, m.scale, cx.theme.muted);
    }
    if let Some(id) = id {
        cx.hits.add(HitId(id), rect);
    }
}
pub fn select_button(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    r: Rect,
    label: &str,
    id: u32,
    enabled: bool,
) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::select_button(&mut ink, frame, &cx.theme, &m, r, label, enabled);
    cx.hits.add(HitId(id), r).rounded(m.radius).enabled(enabled);
}

/// 两个操作按钮分配同一个整数宽度，余数留给搜索栏。
fn discover_rects(width: u32, m: &widgets::Metrics, y: u32) -> [Rect; 3] {
    let inner = width.saturating_sub(2 * m.margin);
    let gap = m.margin / 3;
    let button = (inner + 2) / 5;
    let search = inner.saturating_sub(2 * (gap + button));
    let left = m.margin;
    let x = left + search + gap;
    [
        Rect::new(left as i32, y as i32, search, m.touch),
        Rect::new(x as i32, y as i32, button, m.touch),
        Rect::new((x + gap + button) as i32, y as i32, button, m.touch),
    ]
}

fn discover_toolbar(
    cx: &mut Cx<Novelink>, frame: &mut Bitmap, y: u32, query: &str,
    wenku: bool, loading: bool,
) {
    let [search, first, second] = discover_rects(cx.width, &cx.app.metrics, y);
    let (placeholder, search_id, a, b) = if wenku {
        ("搜索文库小说…", 10, ("分类", 11), ("视图", 13))
    } else {
        ("搜索 Web 小说…", 20, ("排序", 22), ("筛选", 21))
    };
    search_bar(cx, frame, search, query, placeholder, search_id, 29);
    button_in_rect(cx, frame, first, a.0, a.1, !loading);
    button_in_rect(cx, frame, second, b.0, b.1, !loading);
}

pub fn search_bar(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    r: Rect,
    query: &str,
    placeholder: &str,
    bar_id: u32,
    clear_id: u32,
) {
    let m = cx.app.metrics;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::search_bar(
        &mut ink,
        frame,
        cx.hits,
        &cx.theme,
        &m,
        r,
        query,
        placeholder,
        HitId(bar_id),
        HitId(clear_id),
    );
}
pub fn draw_search_history(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    area: Rect,
    history: &[String],
    item_base: u32,
    clear_id: u32,
) {
    if history.is_empty() || area.h < cx.app.metrics.touch {
        return;
    }
    let m = cx.app.metrics;
    let side = m.margin as i32;
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    let head_h = (m.small * 1.6).round() as i32;
    ink.text(frame, side, area.y, "最近搜索", m.small, cx.theme.muted);
    let clear_w = (ink.width("清空", m.small).ceil() as i32 + side).max(m.touch as i32);
    let clear_r = Rect::new(
        area.right() - side - clear_w,
        area.y - 4,
        clear_w as u32,
        head_h as u32 + 8,
    );
    ink.text_centered(frame, clear_r, "清空", m.small, cx.theme.muted);
    cx.hits.add(HitId(clear_id), clear_r).rounded(m.radius);

    let chip_h = (m.touch as f32 * 0.78).round() as i32;
    let gap = (m.margin / 3).max(8) as i32;
    let pad = (m.margin / 2).max(14) as i32;
    let mut x = side;
    let mut y = area.y + head_h + gap / 2;
    let max_x = area.right() - side;
    for (i, term) in history.iter().take(8).enumerate() {
        let label = ink.fit(term, m.small, (max_x - side - pad * 2).max(40) as f32);
        let cw = (ink.width(&label, m.small).ceil() as i32 + pad * 2).min(max_x - side);
        if x + cw > max_x && x > side {
            x = side;
            y += chip_h + gap;
        }
        if y + chip_h > area.bottom() {
            break;
        }
        let chip = Rect::new(x, y, cw.max(m.touch as i32 / 2) as u32, chip_h as u32);
        frame.rounded_rect(chip, chip_h as u32 / 2, Some(cx.theme.light), None, 0);
        ink.text_centered(frame, chip, &label, m.small, cx.theme.foreground);
        cx.hits.add(HitId(item_base + i as u32), chip).rounded(chip_h as u32 / 2);
        x += chip.w as i32 + gap;
    }
}
pub fn pager(cx: &mut Cx<Novelink>, frame: &mut Bitmap, page: usize, pages: usize, bottom: u32) {
    if pages <= 1 {
        return;
    }
    let m = cx.app.metrics;
    let rect = Rect::new(
        0,
        cx.height.saturating_sub(bottom + m.pager_h()) as i32,
        cx.width,
        m.pager_h(),
    );
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::pager(
        &mut ink,
        frame,
        cx.hits,
        &cx.theme,
        &m,
        rect,
        page,
        pages.max(1),
        HitId(2),
        HitId(3),
    );
}


/// Start-coordinate taps and list swipes share the same guarded page actions.
pub fn page_hit(cx: &Cx<Novelink>, event: &InputEvent) -> Option<u32> {
    match event {
        InputEvent::Key { code: kn_platform::KeyCode::PageBack, pressed: true } => Some(2),
        InputEvent::Key { code: kn_platform::KeyCode::PageForward, pressed: true } => Some(3),
        InputEvent::Gesture(g) => match g.kind {
            GestureKind::SwipeLeft | GestureKind::SwipeUp => Some(3),
            GestureKind::SwipeRight | GestureKind::SwipeDown => Some(2),
            _ => hit(cx, event),
        },
        _ => hit(cx, event),
    }
}
pub fn is_root_page(id: kn_ui::PageId) -> bool {
    matches!(id.0, 10 | 11 | 12 | 13 | 14 | 15 | 130)
}

pub fn state_message(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    area: Rect,
    text: &str,
    action: Option<(&str, u32)>,
) {
    let mut ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    widgets::state_message(
        &mut ink,
        frame,
        cx.hits,
        &cx.theme,
        &cx.app.metrics,
        area,
        text,
        action.map(|(s, n)| (s, HitId(n))),
    );
}

pub fn folder_row(
    cx: &mut Cx<Novelink>,
    frame: &mut Bitmap,
    rect: Rect,
    title: &str,
    subtitle: &str,
    id: u32,
) {
    let m = cx.app.metrics;
    let w = m.touch / 2;
    let h = w * 3 / 4;
    let x = m.margin as i32;
    let y = rect.y + (rect.h - h) as i32 / 2;
    frame.rounded_rect(
        Rect::new(x, y, w, h),
        m.radius / 3,
        None,
        Some(cx.theme.foreground),
        2,
    );
    frame.fill_rect(Rect::new(x + 3, y - 4, w / 2, 5), cx.theme.foreground);
    row(
        cx,
        frame,
        Rect::new(
            (w + m.margin) as i32,
            rect.y,
            rect.w.saturating_sub(w + m.margin),
            rect.h,
        ),
        title,
        subtitle,
        "",
        None,
    );
    cx.hits.add(HitId(id), rect).long_press();
}
