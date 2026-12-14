//! KN-style asynchronous cache accounting; user settings and progress are never cleared.
use super::*;
use kn_platform::InputEvent;
use kn_render::{Bitmap, Rect};
use kn_ui::{Cx, Page, PageId, Transition};
use std::{
    any::Any,
    path::{Path, PathBuf},
};
const WEB: &[&str] = &[
    "chapters",
    "novels",
    "lists",
    "cloud",
    "images",
    "book-meta",
];
const WENKU: &[&str] = &["epubs", "epub-index"];
struct ResultMessage(Result<[u64; 2], String>);
#[derive(Default)]
pub struct StoragePage {
    sizes: Option<[u64; 2]>,
    busy: bool,
    notice: String,
    confirm: Option<(Option<usize>, choice::Choice)>,
}
fn dirs(root: &Path, kind: usize) -> Vec<PathBuf> {
    let mut result = vec![];
    for ns in std::fs::read_dir(root.join("cache"))
        .into_iter()
        .flatten()
        .flatten()
    {
        if !ns.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for name in if kind == 0 { WEB } else { WENKU } {
            result.push(ns.path().join(name));
        }
    }
    result
}
fn size(path: &Path) -> u64 {
    let mut stack = vec![path.to_owned()];
    let mut total = 0;
    while let Some(p) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(p) {
            for e in entries.flatten() {
                if let Ok(t) = e.file_type() {
                    if t.is_dir() {
                        stack.push(e.path());
                    } else if t.is_file() {
                        total += e.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
            }
        }
    }
    total
}
fn measure(root: &Path) -> [u64; 2] {
    [0, 1].map(|i| dirs(root, i).iter().map(|p| size(p)).sum())
}
fn human(n: u64) -> String {
    format!("{:.1} MB", n as f64 / 1024. / 1024.)
}
impl StoragePage {
    fn update(&mut self, cx: &mut Cx<Novelink>, clear: Option<Option<usize>>) {
        self.busy = true;
        let root = cx.app.repo.store.root.clone();
        cx.spawn_local(move || {
            ResultMessage((|| {
                if let Some(which) = clear {
                    // Preserve origins of existing downloads for later re-downloads, outside cache/.
                    for ns in std::fs::read_dir(root.join("cache"))
                        .into_iter()
                        .flatten()
                        .flatten()
                    {
                        for e in std::fs::read_dir(ns.path().join("epub-source"))
                            .into_iter()
                            .flatten()
                            .flatten()
                        {
                            if e.file_type().is_ok_and(|t| t.is_file()) {
                                let destination = root.join("data").join(ns.file_name()).join(
                                    format!("epub-source-{}", e.file_name().to_string_lossy()),
                                );
                                crate::store::atomic_write(
                                    &destination,
                                    &std::fs::read(e.path()).map_err(|e| e.to_string())?,
                                    true,
                                )
                                .map_err(|e| e.to_string())?;
                            }
                        }
                    }
                    for k in 0..2 {
                        if which.is_none() || which == Some(k) {
                            for path in dirs(&root, k) {
                                if path.exists() {
                                    std::fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
                                }
                            }
                        }
                    }
                }
                Ok(measure(&root))
            })())
        });
    }
}
impl Page<Novelink> for StoragePage {
    fn id(&self) -> PageId {
        PageId(53)
    }
    fn enter(&mut self, cx: &mut Cx<Novelink>, _: bool) {
        self.update(cx, None);
    }
    fn wants_backdrop(&self) -> kn_ui::Backdrop {
        self.confirm.as_ref().map(|(_,p)| p).map(|p| p.wants_backdrop()).unwrap_or(kn_ui::Backdrop::None)
    }
    fn set_backdrop(&mut self, bg: Option<Bitmap>) {
        if let Some(p) = self.confirm.as_mut().map(|(_,p)| p) { p.set_backdrop(bg); }
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, f: &mut Bitmap) {
        if let Some((_, c)) = &mut self.confirm {
            c.render(cx, f);
            return;
        }
        header(cx, f, "存储空间", true);
        let m = cx.app.metrics;
        let w = cx.width;
        let side = m.margin as i32;
        let total = self.sizes.map(|s| human(s[0] + s[1]));
        let card_h = (m.touch as f32 * 1.35).round() as u32;
        let card = Rect::new(side, (m.header_h() + m.section_gap()) as i32, w - 2 * m.margin, card_h);
        widgets::card(f, &cx.theme, &m, card);
        {
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            let pad = (m.margin as i32 * 2 / 3).max(16);
            let inner_w = (card.w as i32 - 2 * pad).max(1) as f32;
            let headline = format!(
                "缓存共 {}",
                total.unwrap_or_else(|| "统计中…".into())
            );
            let subline = ink.fit(
                &format!(
                    "自动清理上限 {} MB · 保留本地书籍与阅读进度",
                    cx.app.config.cache_limit_mb
                ),
                m.small,
                inner_w,
            );
            let text_total = (m.title * 1.25 + m.small * 1.3) as i32;
            let ty = card.y + (card.h as i32 - text_total) / 2;
            ink.text(f, card.x + pad, ty, &headline, m.title, cx.theme.foreground);
            ink.text(
                f,
                card.x + pad,
                ty + (m.title * 1.35) as i32,
                &subline,
                m.small,
                cx.theme.muted,
            );
        }

        let start = card.bottom() as u32 + m.section_gap();
        f.fill_rect(
            Rect::new(side, start as i32, w - 2 * m.margin, 2),
            cx.theme.mid,
        );
        let row_top = start + m.margin / 3;
        let row_h = (m.row_h() as f32 * 1.08).round() as u32;
        let btn_w = (m.touch as f32 * 1.35).round() as u32;
        let btn_h = (m.touch * 3 / 4).max(m.small as u32 * 2);
        for (i, title) in ["Web小说及公共缓存", "文库小说下载"].iter().enumerate() {
            let y = (row_top + i as u32 * row_h) as i32;
            let btn_r = Rect::new(
                w as i32 - side - btn_w as i32,
                y + (row_h as i32 - btn_h as i32) / 2,
                btn_w,
                btn_h,
            );
            let size_text = self
                .sizes
                .map(|s| human(s[i]))
                .unwrap_or_else(|| "统计中…".into());
            let sub = if i == 0 {
                format!("章节、列表、封面与插图 · {size_text}")
            } else {
                format!("已下载 EPUB 和本地索引 · {size_text}")
            };
            {
                let mut ink = Ink {
                    fonts: cx.fonts,
                    glyphs: cx.glyphs,
                    chain: &cx.app.ui_fonts,
                };
                let max_w = (btn_r.x - side - m.margin as i32 / 2).max(1) as f32;
                let t = ink.fit(title, m.body, max_w);
                let s = ink.fit(&sub, m.small, max_w);
                let text_total = (m.body * 1.25 + m.small * 1.3) as i32;
                let ty = y + (row_h as i32 - text_total) / 2;
                ink.text(f, side, ty, &t, m.body, cx.theme.foreground);
                ink.text(
                    f,
                    side,
                    ty + (m.body * 1.35) as i32,
                    &s,
                    m.small,
                    cx.theme.muted,
                );
            }
            button(cx, f, btn_r, "清理", 10 + i as u32, !self.busy);
            f.fill_rect(
                Rect::new(side, y + row_h as i32 - 1, w - 2 * m.margin, 1),
                cx.theme.mid,
            );
        }

        let btn_y = row_top + 2 * row_h + m.section_gap();
        let all_rect = Rect::new(side, btn_y as i32, w - 2 * m.margin, m.touch);
        {
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::button(
                &mut ink,
                f,
                &cx.theme,
                &m,
                all_rect,
                "全部清理",
                if self.busy {
                    ButtonStyle::Disabled
                } else {
                    ButtonStyle::Primary
                },
            );
            cx.hits.add(HitId(12), all_rect).rounded(m.radius).enabled(!self.busy);
        }
        label(
            cx,
            f,
            Rect::new(0, (btn_y + m.touch + m.margin / 3) as i32, w, m.touch),
            if self.notice.is_empty() {
                "保留配置、账号、字体、书架和阅读进度"
            } else {
                &self.notice
            },
            true,
        );
    }
    fn on_input(&mut self, cx: &mut Cx<Novelink>, e: &InputEvent) -> Transition<Novelink> {
        // 按下反馈由运行时负责；等完整手势再修改页面，避免按下/抬起各整页刷新一次。
        if matches!(e, InputEvent::Gesture(g) if g.kind == kn_platform::GestureKind::Down) {
            return Transition::None;
        }
        if let Some((which, c)) = &mut self.confirm {
            match c.input(cx, e) {
                choice::Event::Selected(1) => {
                    let which = *which;
                    self.confirm = None;
                    self.update(cx, Some(which));
                }
                choice::Event::Selected(_) | choice::Event::Cancel => self.confirm = None,
                _ => {}
            }
            cx.request_redraw();
            return Transition::None;
        }
        match hit(cx, e) {
            Some(1) => return Transition::Back,
            Some(id @ 10..=12) if !self.busy => {
                self.confirm = Some((
                    if id == 12 {
                        None
                    } else {
                        Some((id - 10) as usize)
                    },
                    choice::Choice::new(
                        "清理后离线无法读取，确认清除？",
                        ["取消", "确认清除"],
                        Some(0),
                    ),
                ))
            }
            _ => {}
        }
        cx.request_redraw();
        Transition::None
    }
    fn on_message(&mut self, cx: &mut Cx<Novelink>, msg: Box<dyn Any + Send>) {
        if let Ok(r) = msg.downcast::<ResultMessage>() {
            self.busy = false;
            match r.0 {
                Ok(s) => {
                    self.sizes = Some(s);
                    self.notice.clear();
                }
                Err(e) => self.notice = e,
            }
            cx.request_redraw();
        }
    }
}
