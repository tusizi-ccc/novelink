//! 沿用 KinNovel 设置页：顶部分段、紧凑行、左右步进、右侧开关，即时保存。
use super::*;
use crate::{store::Config, Novelink};
use kn_platform::InputEvent;
use kn_render::{Bitmap, Point, Rect};
use kn_ui::{
    keyboard::{EditorEvent, TextEditor},
    Cx, Page, PageId, Transition,
};

#[derive(Clone, Copy, PartialEq)]
enum Field {
    FontSize,
    FontWeight,
    Line,
    Paragraph,
    Margin,
    Indent,
    Night,
    Translation,
    Original,
    Translated,
    Font,
    Scan,
    Api,
    Auth,
    Forum,
    Offline,
    Gateway,
    GatewayUrl,
    GatewayKey,
    Prefetch,
    OriginalSize,
    OriginalGray,
    Tips,
    IgnoreJapanese,
    IgnoreAi,
    CacheLimit,
    History,
    UpdateAuto,
}
const GROUPS: [&str; 4] = ["阅读", "显示", "内容", "网络"];

fn fields(group: usize) -> &'static [(Field, &'static str)] {
    use Field::*;
    match group {
        0 => &[
            (FontSize, "正文字号"),
            (FontWeight, "字体粗细"),
            (Line, "行高"),
            (Paragraph, "段间距"),
            (Margin, "页边距"),
            (Indent, "首行缩进"),
            (Font, "阅读字体"),
            (Scan, "扫描字体目录"),
            (Prefetch, "章节预加载"),
        ],
        1 => &[(Night, "夜间模式"), (Tips, "操作提示")],
        2 => &[
            (Translation, "翻译偏好"),
            (Translated, "显示译文"),
            (Original, "显示原文"),
            (OriginalSize, "日语字号（%）"),
            (OriginalGray, "日语灰度"),
            (IgnoreJapanese, "隐藏未翻译Web"),
            (IgnoreAi, "隐藏纯 AI 译文"),
            (CacheLimit, "网络缓存上限（MB）"),
            (History, "云端阅读历史"),
            (UpdateAuto, "自动检查更新"),
        ],
        _ => &[
            (Gateway, "反代开关"),
            (GatewayUrl, "反代地址"),
            (GatewayKey, "反代密钥"),
            (Api, "API 地址"),
            (Auth, "登录服务"),
            (Forum, "书籍评论服务"),
            (Offline, "离线模式"),
        ],
    }
}
pub struct SettingsPage {
    draft: Config,
    group: usize,
    page: usize,
    last_pages: usize,
    editor: TextEditor,
    editing: Option<Field>,
    notice: String,
    fonts: Vec<String>,
    picker: Option<(Field, choice::Choice)>,
}
impl SettingsPage {
    pub fn new(app: &Novelink) -> Self {
        let mut editor = TextEditor::new(1000, "");
        editor.set_chinese(false);
        editor.set_max_chars(512);
        Self {
            draft: app.config.clone(),
            group: 0,
            page: 0,
            last_pages: 1,
            editor,
            editing: None,
            notice: String::new(),
            fonts: crate::fonts::list(&app.repo.store.root),
            picker: None,
        }
    }
    fn value(&self, field: Field) -> String {
        use Field::*;
        match field {
            FontSize => self.draft.font_size.to_string(),
            FontWeight => match self.draft.font_weight {
                0 => "0 (默认)".into(),
                w if w > 0 => format!("+{w}"),
                w => w.to_string(),
            },
            Line => format!("{:.2}", self.draft.line_spacing),
            Paragraph => format!("{:.2}", self.draft.paragraph_spacing),
            Margin => self.draft.margin.to_string(),
            Indent => on(self.draft.first_line_indent),
            Night => on(self.draft.night),
            Original => on(self.draft.show_original),
            Translated => on(self.draft.show_translation),
            Offline => on(self.draft.offline),
            Gateway => on(self.draft.gateway_enabled),
            GatewayUrl if self.draft.gateway_url.is_empty() => "未配置".into(),
            GatewayKey => if self.draft.gateway_key.is_empty() {
                "未设置"
            } else {
                "已设置"
            }
            .into(),
            Prefetch => on(self.draft.prefetch_chapters),
            OriginalSize => self.draft.original_size.to_string(),
            OriginalGray => self.draft.original_gray.to_string(),
            Translation => match self.draft.translation.as_str() {
                "auto" => "自动优选",
                "youdao" => "有道",
                "gpt" => "GPT",
                "sakura" => "Sakura",
                _ => "百度",
            }
            .into(),
            Font => {
                if self.draft.reader_font.is_empty() {
                    "系统字体".into()
                } else {
                    self.draft.reader_font.clone()
                }
            }
            Scan => format!("{} 款", self.fonts.len()),
            Tips => on(self.draft.operation_tips),
            IgnoreJapanese => on(self.draft.ignore_japanese),
            IgnoreAi => on(self.draft.ignore_ai),
            CacheLimit => self.draft.cache_limit_mb.to_string(),
            History => "管理".into(),
            UpdateAuto => on(self.draft.update_auto),
            _ => "编辑".into(),
        }
    }
    fn step(&self, f: Field) -> Option<(f64, f64, f64, f64)> {
        use Field::*;
        Some(match f {
            CacheLimit => (self.draft.cache_limit_mb as f64, 64., 1024., 64.),
            FontSize => (self.draft.font_size as f64, 24., 96., 2.),
            FontWeight => (self.draft.font_weight as f64, -4., 4., 1.),
            Line => (self.draft.line_spacing, 1.0, 2.0, 0.05),
            Paragraph => (self.draft.paragraph_spacing, 0., 2.0, 0.05),
            Margin => (self.draft.margin as f64, 16., 96., 8.),
            OriginalSize => (self.draft.original_size as f64, 60., 120., 5.),
            OriginalGray => (self.draft.original_gray as f64, 0., 200., 10.),
            _ => return None,
        })
    }
    fn save(&mut self, cx: &mut Cx<Novelink>) -> bool {
        if !self.draft.show_original && !self.draft.show_translation {
            self.notice = "至少保留原文或译文之一".into();
            self.draft = cx.app.config.clone();
            return false;
        }
        match cx.app.apply_config(self.draft.clone()) {
            Ok(()) => {
                self.notice.clear();
                cx.toast("设置已保存");
                true
            }
            Err(e) => {
                self.notice = e;
                self.draft = cx.app.config.clone();
                false
            }
        }
    }

    /// 提交一个文本字段（地址校验 + 落盘）。系统输入法的回车与输入框的完成键共用。
    fn submit_field(&mut self, cx: &mut Cx<Novelink>, field: Field, keep_ime: bool) -> Transition<Novelink> {
        let text = self.editor.text();
        let validated = if matches!(field, Field::GatewayKey) {
            Ok(text)
        } else if matches!(field, Field::GatewayUrl) {
            crate::gateway::Gateway::new(&text, "preview-key-123456")
                .map(|_| text.trim().trim_end_matches('/').to_owned())
        } else {
            crate::api::normalize_base(&text)
        };
        match validated {
            Ok(v) => {
                let changed = matches!(field, Field::Api) && v != self.draft.api_base_url;
                match field {
                    Field::Api => self.draft.api_base_url = v,
                    Field::Auth => self.draft.auth_base_url = v,
                    Field::GatewayUrl => self.draft.gateway_url = v,
                    Field::GatewayKey => self.draft.gateway_key = v,
                    _ => self.draft.forum_base_url = v,
                };
                if self.save(cx) {
                    self.editing = None;
                    if !keep_ime || changed { self.editor.finish(); }
                    if changed {
                        return Transition::Home;
                    }
                    cx.request_redraw();
                }
            }
            Err(e) => {
                self.notice = e;
                cx.request_redraw();
            }
        }
        Transition::None
    }
}
fn on(v: bool) -> String {
    if v { "开" } else { "关" }.into()
}
impl Page<Novelink> for SettingsPage {
    fn id(&self) -> PageId {
        PageId(40)
    }
    fn enter(&mut self, cx: &mut Cx<Novelink>, _: bool) {
        self.fonts = crate::fonts::list(&cx.app.repo.store.root);
        self.draft = cx.app.config.clone();
    }
    fn wants_backdrop(&self) -> kn_ui::Backdrop {
        self.picker
            .as_ref()
            .map(|(_, p)| p)
            .map(|p| p.wants_backdrop())
            .unwrap_or(kn_ui::Backdrop::None)
    }
    fn set_backdrop(&mut self, bg: Option<Bitmap>) {
        if let Some(p) = self.picker.as_mut().map(|(_, p)| p) {
            p.set_backdrop(bg);
        }
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        if let Some((_, picker)) = &mut self.picker {
            picker.render(cx, frame);
            return;
        }
        header(cx, frame, "设置", true);
        let m = cx.app.metrics;
        let theme = cx.theme;
        let side = m.margin as i32;
        let chain = cx.app.ui_fonts.clone();
        let mut ink = Ink {
            fonts: cx.fonts,
            glyphs: cx.glyphs,
            chain: &chain,
        };
        let seg = Rect::new(
            side,
            (m.header_h() + m.section_gap()) as i32,
            cx.width - 2 * m.margin,
            m.touch,
        );
        widgets::segmented(
            &mut ink,
            frame,
            cx.hits,
            &theme,
            &m,
            seg,
            &GROUPS,
            self.group,
            10,
        );
        let mut y = seg.bottom() + m.section_gap() as i32;
        let row_h = (m.touch as f32 * 1.12) as i32;
        let btn = m.touch as i32;
        let items = fields(self.group);
        let editor_reserve = if self.editing.is_some() {
            TextEditor::height(&m)
        } else {
            0
        };
        let note_reserve = (m.small * 3.4) as u32;
        let usable_no_pager = cx
            .height
            .saturating_sub(y as u32 + note_reserve + editor_reserve);
        let rows_no_pager = (usable_no_pager / row_h as u32).max(1) as usize;
        let (rows, pages) = if items.len() > rows_no_pager && self.editing.is_none() {
            let usable = cx
                .height
                .saturating_sub(y as u32 + m.pager_h() + note_reserve / 2);
            let rows = (usable / row_h as u32).max(1) as usize;
            (rows, items.len().div_ceil(rows).max(1))
        } else {
            (rows_no_pager.max(items.len()), 1)
        };
        self.page = self.page.min(pages - 1);
        self.last_pages = pages;

        // When IME resizes the window, draw only complete rows above the input.
        let (start, rows) = if let Some(active) = self.editing {
            let visible = (cx.height.saturating_sub(y as u32 + editor_reserve) / row_h as u32) as usize;
            let i = items.iter().position(|(f,_)| *f == active).unwrap_or(0);
            ((i + 1).saturating_sub(visible), visible)
        } else { (self.page * rows, rows) };
        for (i, (field, title)) in items
            .iter()
            .enumerate()
            .skip(start)
            .take(rows)
        {
            let r = Rect::new(0, y, cx.width, row_h as u32);
            ink.text_mid(
                frame,
                side, r,
                title,
                m.body,
                theme.foreground,
            );
            let id = |k| HitId(100 + i as u32 * 4 + k);
            if let Some((v, min, max, _)) = self.step(*field) {
                let step_w = (btn * 3 / 4).max((m.small * 2.0) as i32);
                let step_h = (btn * 2 / 3).max((m.small * 1.75) as i32);
                let btn_y = y + (row_h - step_h) / 2;
                let plus = Rect::new(
                    cx.width as i32 - side - step_w,
                    btn_y,
                    step_w as u32,
                    step_h as u32,
                );
                let value_w = (m.body * 4.2).round() as i32;
                let value_r = Rect::new(plus.x - value_w, y, value_w as u32, row_h as u32);
                let minus = Rect::new(value_r.x - step_w, btn_y, step_w as u32, step_h as u32);
                let pad_x = (btn - step_w).max(0) / 2;
                for (rect, hit_rect, is_plus, enabled, k) in [
                    (
                        minus,
                        Rect::new(minus.x - pad_x, y, btn as u32, row_h as u32),
                        false,
                        v > min + 0.0001,
                        0,
                    ),
                    (
                        plus,
                        Rect::new(plus.x - pad_x, y, (btn + side / 2) as u32, row_h as u32),
                        true,
                        v < max - 0.0001,
                        1,
                    ),
                ] {
                    widgets::sign_button(frame, &theme, &m, rect, is_plus, enabled);
                    cx.hits
                        .add(id(k), hit_rect)
                        .feedback_shape(rect, m.radius)
                        .enabled(enabled);
                }
                let val_txt = self.value(*field);
                let fitted_val = ink.fit(
                    &val_txt,
                    m.body,
                    (value_w - (m.margin as i32 / 2).max(16)).max(1) as f32,
                );
                ink.text_centered(frame, value_r, &fitted_val, m.body, theme.foreground);
            } else {
                use Field::*;
                let value = self.value(*field);
                let is_toggle = matches!(
                    field,
                    Indent
                        | Prefetch
                        | Night
                        | Tips
                        | IgnoreJapanese
                        | IgnoreAi
                        | Original
                        | Translated
                        | Offline
                        | Gateway
                        | UpdateAuto
                );
                let is_picker = matches!(
                    field,
                    Font | Translation | History
                );
                if is_toggle {
                    let pill_h = (btn * 3 / 5).max((m.small * 1.5) as i32);
                    let pill_w = (pill_h * 2).max(btn * 3 / 2);
                    let pill = Rect::new(
                        cx.width as i32 - side - pill_w,
                        y + (row_h - pill_h) / 2,
                        pill_w as u32,
                        pill_h as u32,
                    );
                    widgets::switch_pill(&mut ink, frame, &theme, &m, pill, value == "开");
                } else if is_picker {
                    let bw = ((btn * 3) as u32).min(cx.width / 3);
                    let bh = (btn * 3 / 4).max((m.small * 2.0) as i32);
                    let sw = Rect::new(
                        cx.width as i32 - side - bw as i32,
                        y + (row_h - bh) / 2,
                        bw,
                        bh as u32,
                    );
                    widgets::select_button(&mut ink, frame, &theme, &m, sw, &value, true);
                } else {
                    let bw = ((btn * 2) as u32).max(m.small as u32 * 5);
                    let bh = (btn * 3 / 4).max((m.small * 2.0) as i32);
                    let sw = Rect::new(
                        cx.width as i32 - side - bw as i32,
                        y + (row_h - bh) / 2,
                        bw,
                        bh as u32,
                    );
                    let btn_label = match field {
                        Api | Auth | Forum | GatewayUrl => {
                            if value == "未配置" {
                                "设置 ›".to_string()
                            } else {
                                "已配置 ›".to_string()
                            }
                        }
                        GatewayKey => format!("{value} ›"),
                        Scan => format!("扫描 ({value})"),
                        _ => value,
                    };
                    let fitted = ink.fit(&btn_label, m.small, (sw.w - m.margin / 2) as f32);
                    widgets::button(
                        &mut ink,
                        frame,
                        &theme,
                        &m,
                        sw,
                        &fitted,
                        ButtonStyle::Secondary,
                    );
                }
                cx.hits.add(id(2), r);
            }
            frame.fill_rect(
                Rect::new(side, r.bottom() - 1, cx.width - 2 * m.margin, 1),
                theme.mid,
            );
            y += row_h;
        }
        let note = if !self.notice.is_empty() {
            self.notice.clone()
        } else {
            match self.group {
                0 => format!(
                    "修改即时保存 · 当前字体：{}\n字体目录：{}",
                    self.value(Field::Font),
                    cx.app.repo.store.root.join("fonts").display()
                ),
                1 => "夜间模式仅改变应用内的配色".into(),
                2 => "日语字号相对正文字号；灰度 0 最深\n参考原文独立设置，不影响译文".into(),
                _ => format!(
                    "反代：{}\n先设置地址与密钥，再打开反代开关",
                    self.draft.gateway_url
                ),
            }
        };
        let note_limit = if self.editing.is_some() {
            cx.height.saturating_sub(editor_reserve) as i32
        } else if pages > 1 {
            cx.height.saturating_sub(m.pager_h()) as i32
        } else {
            cx.height as i32
        };
        for line in note.lines() {
            if y + (m.small * 1.5) as i32 > note_limit {
                break;
            }
            let text = ink.fit(line, m.small, (cx.width - 2 * m.margin) as f32);
            ink.text(frame, side, y + side / 3, &text, m.small, theme.muted);
            y += (m.small * 1.5) as i32;
        }
        if self.editing.is_some() {
            let h = TextEditor::height(&m);
            self.editor.render(
                &mut ink,
                frame,
                cx.hits,
                &theme,
                &m,
                Rect::new(0, cx.height.saturating_sub(h) as i32, cx.width, h),
                if self.editing == Some(Field::GatewayKey) { "请输入反代密钥" } else { "https://…" },
                "确定",
            );
        }
        if pages > 1 {
            pager(cx, frame, self.page, pages, 0);
        }
    }
    fn leave(&mut self, _: &mut Cx<Novelink>) {
        self.editor.finish();
    }

    fn on_input(&mut self, cx: &mut Cx<Novelink>, event: &InputEvent) -> Transition<Novelink> {
        // 按下反馈由运行时负责；等完整手势再修改页面，避免按下/抬起各整页刷新一次。
        if matches!(event, InputEvent::Gesture(g) if g.kind == kn_platform::GestureKind::Down) {
            return Transition::None;
        }
        if let Some((field, picker)) = &mut self.picker {
            match picker.input(cx, event) {
                choice::Event::Selected(n) => {
                    match *field {
                        Field::Font => {
                            self.draft.reader_font = if n == 0 {
                                String::new()
                            } else {
                                self.fonts.get(n - 1).cloned().unwrap_or_default()
                            }
                        }
                        Field::Translation => {
                            self.draft.translation =
                                ["auto", "youdao", "gpt", "sakura", "baidu"][n].into()
                        }
                        Field::History => {
                            self.picker = None;
                            crate::history::manage(cx, n);
                            cx.request_redraw();
                            return Transition::None;
                        }
                        _ => {}
                    }
                    self.picker = None;
                    self.save(cx);
                    cx.request_redraw();
                }
                choice::Event::Cancel => {
                    self.picker = None;
                    cx.request_redraw();
                }
                _ => {}
            }
            return Transition::None;
        }
        if let Some(field) = self.editing {
            if hit(cx, event) == Some(1) {
                self.editing = None;
                self.editor.finish();
                cx.request_redraw();
                return Transition::None;
            }
            // 系统输入法事件：文本/光标整体替换，或回车/退格等功能键
            if let Some(ev) = kn_ui::keyboard::editor_input(&mut self.editor, event) {
                if ev == EditorEvent::Submit {
                    return self.submit_field(cx, field, false);
                }
                if ev == EditorEvent::Edited {
                    cx.request_redraw();
                }
                return Transition::None;
            }
            if let InputEvent::Gesture(g) = event {
                if let Some(id) = cx
                    .hits
                    .at(Point {
                        x: g.end.0,
                        y: g.end.1,
                    })
                    .filter(|id| self.editor.owns(*id))
                {
                    if self.editor.on_gesture(id, g.kind) == EditorEvent::Submit {
                        return self.submit_field(cx, field, false);
                    }
                    cx.request_redraw();
                    return Transition::None;
                }
            }
            // Finish the previous field but let this tap reach its intended control.
            let hidden = matches!(event, InputEvent::ImeHidden);
            if !hidden && !matches!(event, InputEvent::Gesture(g) if g.kind == GestureKind::Tap) {
                return Transition::None;
            }
            // Keep the same Android input connection when moving between rows.
            // A hide/show pair would deliver the old field's hide to the new one.
            let switching = hit(cx,event).and_then(|id|id.checked_sub(100))
                .and_then(|id|fields(self.group).get((id/4) as usize))
                .is_some_and(|(f,_)|matches!(f,Field::GatewayUrl | Field::GatewayKey |
                    Field::Api | Field::Auth | Field::Forum));
            let old = match field {
                Field::Api => &self.draft.api_base_url,
                Field::Auth => &self.draft.auth_base_url,
                Field::Forum => &self.draft.forum_base_url,
                Field::GatewayUrl => &self.draft.gateway_url,
                _ => &self.draft.gateway_key,
            };
            if self.editor.text() != *old {
                let result = self.submit_field(cx, field, switching);
                if !matches!(result, Transition::None) { return result; }
            }
            if self.editing.take().is_some() && !switching { self.editor.finish(); }
            cx.request_redraw();
            if hidden { return Transition::None; }
        }
        if let InputEvent::Gesture(g) = event {
            if self.editing.is_none() && self.picker.is_none() {
                match g.kind {
                    kn_platform::GestureKind::SwipeLeft => {
                        if self.page + 1 < self.last_pages {
                            self.page += 1;
                            cx.request_redraw();
                        } else if self.group + 1 < GROUPS.len() {
                            self.group += 1;
                            self.page = 0;
                            self.notice.clear();
                            cx.request_redraw();
                        }
                        return Transition::None;
                    }
                    kn_platform::GestureKind::SwipeRight => {
                        if self.page > 0 {
                            self.page -= 1;
                            cx.request_redraw();
                        } else if self.group > 0 {
                            self.group -= 1;
                            self.page = 0;
                            self.notice.clear();
                            cx.request_redraw();
                        }
                        return Transition::None;
                    }
                    _ => {}
                }
            }
        }
        match hit(cx, event) {
            Some(1) => return Transition::Back,
            Some(2) => self.page = self.page.saturating_sub(1),
            Some(3) => self.page += 1,
            Some(id) if (10..10 + GROUPS.len() as u32).contains(&id) => {
                self.group = (id - 10) as usize;
                self.page = 0;
                self.notice.clear();
                cx.request_redraw();
                return Transition::None;
            }
            Some(id) if id >= 100 => {
                if let Some((field, _)) = fields(self.group).get(((id - 100) / 4) as usize) {
                    use Field::*;
                    let field = *field;
                    if let Some((v, min, max, step)) = self.step(field) {
                        let value =
                            (v + if (id - 100) % 4 == 0 { -step } else { step }).clamp(min, max);
                        match field {
                            FontSize => self.draft.font_size = value.round() as u32,
                            FontWeight => {
                                self.draft.font_weight = value.round().clamp(-4.0, 4.0) as i8
                            }
                            Line => self.draft.line_spacing = (value * 100.0).round() / 100.0,
                            Paragraph => {
                                self.draft.paragraph_spacing = (value * 100.0).round() / 100.0
                            }
                            Margin => self.draft.margin = value.round() as u32,
                            OriginalSize => self.draft.original_size = value.round() as u16,
                            OriginalGray => self.draft.original_gray = value.round() as u8,
                            CacheLimit => self.draft.cache_limit_mb = value.round() as u32,
                            _ => {}
                        }
                    } else {
                        match field {
                            Indent => self.draft.first_line_indent = !self.draft.first_line_indent,
                            Prefetch => {
                                self.draft.prefetch_chapters = !self.draft.prefetch_chapters
                            }
                            Night => self.draft.night = !self.draft.night,
                            History => {
                                self.picker = Some((
                                    field,
                                    choice::Choice::new(
                                        "云端阅读历史（仅Web小说）",
                                        ["立即同步", "恢复云端记录", "暂停云端记录"],
                                        None,
                                    ),
                                ))
                            }
                            Tips => {
                                self.draft.operation_tips = !self.draft.operation_tips;
                                if self.draft.operation_tips {
                                    self.draft.tips_seen.clear();
                                    cx.app.tips_later.clear();
                                }
                            }
                            IgnoreJapanese => {
                                self.draft.ignore_japanese = !self.draft.ignore_japanese
                            }
                            IgnoreAi => self.draft.ignore_ai = !self.draft.ignore_ai,
                            Original => self.draft.show_original = !self.draft.show_original,
                            Translated => {
                                self.draft.show_translation = !self.draft.show_translation
                            }
                            Offline => self.draft.offline = !self.draft.offline,
                            Gateway => self.draft.gateway_enabled = !self.draft.gateway_enabled,
                            UpdateAuto => self.draft.update_auto = !self.draft.update_auto,
                            Translation => {
                                self.picker = Some((
                                    field,
                                    choice::Choice::new(
                                        "翻译偏好",
                                        ["自动优选", "有道", "GPT", "Sakura", "百度"],
                                        Some(
                                            ["auto", "youdao", "gpt", "sakura", "baidu"]
                                                .iter()
                                                .position(|s| *s == self.draft.translation)
                                                .unwrap_or(0),
                                        ),
                                    ),
                                ))
                            }
                            Font => {
                                let mut options = vec!["系统字体".to_string()];
                                options.extend(self.fonts.clone());
                                let selected = self
                                    .fonts
                                    .iter()
                                    .position(|s| *s == self.draft.reader_font)
                                    .map_or(0, |i| i + 1);
                                self.picker = Some((
                                    field,
                                    choice::Choice::new("阅读字体", options, Some(selected)),
                                ));
                            }
                            Scan => {
                                self.fonts = crate::fonts::list(&cx.app.repo.store.root);
                            }
                            Api | Auth | Forum | GatewayUrl | GatewayKey => {
                                self.editor.set_masked(matches!(field, GatewayKey));
                                self.editor.set_sensitive(matches!(field, GatewayKey));
                                self.editor.set_text(match field {
                                    Api => &self.draft.api_base_url,
                                    Auth => &self.draft.auth_base_url,
                                    GatewayUrl => &self.draft.gateway_url,
                                    GatewayKey => &self.draft.gateway_key,
                                    _ => &self.draft.forum_base_url,
                                });
                                self.editing = Some(field);
                                // 立刻弹出系统输入法并同步当前值
                                self.editor.begin_edit();
                            }
                            _ => {}
                        }
                    }
                    if self.editing.is_none() && self.picker.is_none() {
                        self.save(cx);
                    }
                }
            }
            _ => {}
        }
        cx.request_redraw();
        Transition::None
    }
}
