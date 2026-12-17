//! 单行输入框：**使用系统输入法**（Android IME），不再自绘键盘。
//!
//! Kindle 版这里是一整套自绘的五排 QWERTY + 拼音候选 + `kn-ime` 词库（约 700 行）。
//! Android 上系统输入法本来就有中文/英文/符号/候选词，重复造一套没有任何意义，
//! 因此这里只剩：
//!
//! - 文本与光标的持有（页面只关心 `text()` / `set_text()` / 光标位置）；
//! - 输入框的绘制（边框、占位符、光标、清除按钮 ×）；
//! - 与系统输入法的双向同步：
//!   - 页面进入编辑态调用 [`TextEditor::render`] 后，这里调
//!     `kn_platform::show_keyboard(true, text, cursor, sensitive)` 弹出 IME；
//!   - IME 的文本/光标/回车由运行时转成 [`EditorEvent::Text`] / [`EditorEvent::Key`]
//!     交给 [`TextEditor::on_editor`]；
//!   - 页面退出编辑态调用 [`TextEditor::finish`] 收起 IME。
//!
//! 页面侧的调用形状保持不变：`owns(hit)` / `on_gesture(hit, kind)` / `render(...)` /
//! `height(m)`，所以各页面的排版代码无需重写。

use kn_platform::{EditorKey, EditorText, GestureKind};
use kn_render::{Bitmap, Rect};

use crate::hits::{HitId, Hits};
use crate::theme::Theme;
use crate::widgets::{Ink, Metrics};

/// 输入框最多多少个字（密码/长 URL 等由 `set_max_chars` 提高）
const MAX_CHARS: usize = 60;

const ID_FIELD: u32 = 100;
const ID_CLEAR: u32 = 101;
/// 命中 id 的占用范围（页面按 `base..base+SPAN` 判断归属）
const ID_SPAN: u32 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    None,
    /// 内容或状态变了, 需要重绘
    Edited,
    /// 按了输入法的完成/发送键
    Submit,
}

pub struct TextEditor {
    max_chars: usize,
    text: Vec<char>,
    cursor: usize,
    /// 密码框: 输入框里每个字画成圆点
    masked: bool,
    sensitive: bool,
    base: u32,
    /// IME 当前是否由我们打开（避免重复调用）
    opened: bool,
    /// 上次同步给 IME 的文本/光标，用于抑制回环
    synced: Option<(String, usize)>,
}

impl TextEditor {
    /// `base`: 命中 id 的起点, 占用 base..base+200。
    pub fn new(base: u32, text: &str) -> Self {
        let text: Vec<char> = text.chars().take(MAX_CHARS).collect();
        TextEditor {
            max_chars: MAX_CHARS,
            cursor: text.len(),
            text,
            masked: false,
            sensitive: false,
            base,
            opened: false,
            synced: None,
        }
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn set_text(&mut self, text: &str) {
        self.text = text.chars().take(self.max_chars).collect();
        self.cursor = self.text.len();
        self.sync_ime();
    }

    /// 保留输入框样式，允许评论/长 URL 等调用方显式提高输入上限。
    pub fn set_max_chars(&mut self, limit: usize) {
        self.max_chars = limit.clamp(1, 10_000);
    }

    /// 输入框里的字画成圆点 (密码)。
    pub fn set_masked(&mut self, masked: bool) {
        self.masked = masked;
    }

    /// 即使选择显示密码，也应始终使用系统密码输入框。
    pub fn set_sensitive(&mut self, sensitive: bool) {
        if self.sensitive != sensitive { self.synced = None; }
        self.sensitive = sensitive;
    }

    pub fn is_masked(&self) -> bool {
        self.masked
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// 语言模式。Android 上输入语言完全由系统输入法决定（其自身有中英/符号切换），
    /// 这里只为兼容旧页面调用而保留，不做任何事。
    pub fn set_chinese(&mut self, _chinese: bool) {}

    /// 兼容旧页面调用：系统输入法自带候选词与拼音，本地不再组合。
    pub fn is_composing(&self) -> bool {
        false
    }

    pub fn owns(&self, hit: HitId) -> bool {
        (self.base..self.base + ID_SPAN).contains(&hit.0)
    }

    /// 编辑态的高度：只有一行输入框（系统输入法自己占屏幕下半部）。
    pub fn height(m: &Metrics) -> u32 {
        Self::field_height(m) + m.margin
    }

    /// 兼容旧调用点：Android 上键盘由系统绘制，这里返回 0。
    pub fn keys_height(_m: &Metrics) -> u32 {
        0
    }

    /// 输入框自身的高度。
    pub fn field_height(m: &Metrics) -> u32 {
        m.touch
    }

    /// 在光标处插入文本（页面调用 `set_text` 之外的补充入口：例如"插入引用"）。
    pub fn insert(&mut self, s: &str) {
        for ch in s.chars() {
            if self.text.len() >= self.max_chars {
                break;
            }
            self.text.insert(self.cursor, ch);
            self.cursor += 1;
        }
        self.sync_ime();
    }

    /// 把当前文本/光标推给系统输入法（幂等：内容没变就不重复调用）。
    fn sync_ime(&mut self) {
        let current = (self.text(), self.cursor);
        if self.synced.as_ref() == Some(&current) {
            return;
        }
        self.synced = Some(current.clone());
        if self.opened {
            kn_platform::show_keyboard(true, &current.0, current.1, self.sensitive);
        }
    }

    /// 打开系统输入法（页面进入编辑态时由 `render` 自动调用）。
    pub fn begin_edit(&mut self) {
        if !self.opened {
            self.opened = true;
            self.synced = None;
            self.sync_ime();
        }
    }

    /// 收起系统输入法（页面离开编辑态时调用，等价于旧版的 `finish`）。
    pub fn finish(&mut self) {
        if self.opened {
            self.opened = false;
            self.synced = None;
            kn_platform::show_keyboard(false, "", 0, false);
        }
    }

    pub fn is_editing(&self) -> bool {
        self.opened
    }

    /// 处理系统输入法事件。返回值与旧版一致，页面逻辑无需改动。
    pub fn on_editor(&mut self, event: &EditorEventInput) -> EditorEvent {
        match event {
            EditorEventInput::Text(t) => {
                let text: Vec<char> = t.text.chars().take(self.max_chars).collect();
                let changed = text != self.text || t.cursor != self.cursor;
                self.text = text;
                self.cursor = t.cursor.min(self.text.len());
                // IME 已经把文本推给我们了，记录同步点避免回推。
                self.synced = Some((self.text(), self.cursor));
                if changed {
                    EditorEvent::Edited
                } else {
                    EditorEvent::None
                }
            }
            EditorEventInput::Key(key) => self.on_key(*key),
        }
    }

    fn on_key(&mut self, key: EditorKey) -> EditorEvent {
        match key {
            EditorKey::Enter | EditorKey::Done => {
                self.finish();
                EditorEvent::Submit
            }
            EditorKey::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.cursor);
                    self.sync_ime();
                }
                EditorEvent::Edited
            }
            EditorKey::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                self.sync_ime();
                EditorEvent::Edited
            }
            EditorKey::Right => {
                self.cursor = (self.cursor + 1).min(self.text.len());
                self.sync_ime();
                EditorEvent::Edited
            }
        }
    }

    /// 处理落在输入框上的手势。Android 上：
    /// - 点输入框 → 打开系统输入法（不再有"按键"需要命中）；
    /// - 点 × → 清空。
    ///
    /// 返回 `Edited`/`Submit` 与旧版语义一致，页面无需改判断。
    pub fn on_gesture(&mut self, hit: HitId, kind: GestureKind) -> EditorEvent {
        if !self.owns(hit) || kind != GestureKind::Tap {
            return EditorEvent::None;
        }
        match hit.0 - self.base {
            ID_CLEAR => {
                self.text.clear();
                self.cursor = 0;
                self.sync_ime();
                EditorEvent::Edited
            }
            ID_FIELD => {
                // 系统返回键可以单独隐藏 IME，此时逻辑编辑态仍在。
                self.opened = false;
                self.begin_edit();
                EditorEvent::Edited
            }
            _ => EditorEvent::None,
        }
    }

    /// 在 `rect`（宽 = 屏宽，高 = [`TextEditor::height`]）里画输入框并登记命中区域。
    /// `enter_label`: 输入法完成键的提示语，已不参与绘制（系统输入法自己显示）。
    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self, ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, rect: Rect, placeholder: &str, _enter_label: &str) {
        let side = m.margin as i32 / 2;
        let field = Rect::new(rect.x + side, rect.y + (rect.h as i32 - Self::field_height(m) as i32) / 2, (rect.w as i32 - 2 * side).max(0) as u32, Self::field_height(m));
        self.begin_edit();
        self.draw_field(ink, frame, hits, theme, m, field, placeholder);
    }

    /// 只画输入框 (高 [`TextEditor::field_height`])。
    #[allow(clippy::too_many_arguments)]
    pub fn render_field(&self, ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, field: Rect, placeholder: &str) {
        self.draw_field(ink, frame, hits, theme, m, field, placeholder);
    }

    /// 兼容旧调用点：Android 上没有自绘键盘，什么都不画。
    pub fn render_keys(&mut self, _ink: &mut Ink, _frame: &mut Bitmap, _hits: &mut Hits, _theme: &Theme, _m: &Metrics, _rect: Rect, _enter_label: &str) {}

    #[allow(clippy::too_many_arguments)]
    fn draw_field(&self, ink: &mut Ink, frame: &mut Bitmap, hits: &mut Hits, theme: &Theme, m: &Metrics, field: Rect, placeholder: &str) {
        frame.rounded_rect(field, m.radius, Some(theme.background), Some(theme.foreground), 2);
        hits.add(HitId(self.base + ID_FIELD), field).no_feedback();
        let pad = m.margin as i32 / 2;
        let size = m.body;
        let empty = self.text.is_empty();
        let clear_w = if empty { 0 } else { field.h as i32 };
        let avail = (field.w as i32 - 2 * pad - clear_w).max(0) as f32;
        let line_h = (size * 1.25) as i32;
        let top = field.y + (field.h as i32 - line_h) / 2;
        if empty {
            frame.fill_rect(Rect::new(field.x + pad, top, 3, line_h as u32), theme.foreground);
            ink.text_mid(frame, field.x + pad + 10, field, placeholder, size, theme.muted);
            return;
        }
        let shown = |chars: &[char]| -> String { if self.masked { "●".repeat(chars.len()) } else { chars.iter().collect() } };
        let after = shown(&self.text[self.cursor..]);
        // 放不下时从光标前面开始省略 (光标总在可见范围里)
        let mut skip = 0;
        let fixed = ink.width("…", size);
        while skip < self.cursor {
            let before = shown(&self.text[skip..self.cursor]);
            let after_w = ink.width(&after, size).min(avail / 3.0);
            if ink.width(&before, size) + fixed + after_w <= avail {
                break;
            }
            skip += 1;
        }
        // 光标两侧与省略号共用一条基线，移动光标不会让两段文字上下错位。
        let before = shown(&self.text[skip..self.cursor]);
        let prefix = if skip > 0 { "…" } else { "" };
        let rest = ink.fit(&after, size, (avail - ink.width(prefix, size) - ink.width(&before, size) - 6.0).max(0.0));
        let baseline = ink.centered_baseline(field, &format!("{prefix}{before}{rest}"), size);
        let mut x = (field.x + pad) as f32;
        if skip > 0 {
            x += ink.at_baseline(frame, x as i32, baseline, "…", size, theme.muted);
        }
        x += ink.at_baseline(frame, x as i32, baseline, &before, size, theme.foreground);
        frame.fill_rect(Rect::new(x as i32 + 1, top, 3, line_h as u32), theme.foreground);
        ink.at_baseline(frame, x as i32 + 6, baseline, &rest, size, theme.foreground);
        // 清空按钮 (×)
        let cr = Rect::new(field.right() - clear_w, field.y, clear_w as u32, field.h);
        let (cx, cy) = ((cr.x + cr.w as i32 / 2) as f32, (cr.y + cr.h as i32 / 2) as f32);
        let s = field.h as f32 * 0.17;
        let lw = (3.0 * m.scale).max(2.0);
        frame.line(cx - s, cy - s, cx + s, cy + s, lw, theme.muted);
        frame.line(cx - s, cy + s, cx + s, cy - s, lw, theme.muted);
        hits.add(HitId(self.base + ID_CLEAR), cr).no_feedback();
    }
}

/// 系统输入法事件（转发给 [`TextEditor::on_editor`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEventInput {
    Text(EditorText),
    Key(EditorKey),
}

/// 页面在 `on_input` 开头调用：若事件来自系统输入法且本输入框正在编辑，处理并返回结果。
///
/// 返回 `None` = 不是给这个输入框的（页面照常处理其它事件）。
pub fn editor_input(editor: &mut TextEditor, event: &kn_platform::InputEvent) -> Option<EditorEvent> {
    use kn_platform::InputEvent;
    let input = match event {
        InputEvent::Editor(t) => EditorEventInput::Text(t.clone()),
        InputEvent::EditorKey(k) => EditorEventInput::Key(*k),
        _ => return None,
    };
    // 输入法事件只属于当前正在编辑的输入框；否则忽略（避免后台页面抢输入）。
    if !editor.is_editing() {
        return Some(EditorEvent::None);
    }
    Some(editor.on_editor(&input))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> TextEditor {
        TextEditor::new(1000, "")
    }

    #[test]
    fn ime_text_replaces_content_and_moves_cursor() {
        let mut e = editor();
        e.begin_edit();
        let ev = e.on_editor(&EditorEventInput::Text(EditorText::new("动漫", 2)));
        assert_eq!(ev, EditorEvent::Edited);
        assert_eq!(e.text(), "动漫");
        assert_eq!(e.cursor(), 2);
        // 相同内容不再触发重绘
        assert_eq!(e.on_editor(&EditorEventInput::Text(EditorText::new("动漫", 2))), EditorEvent::None);
    }

    #[test]
    fn enter_submits_and_closes_ime() {
        let mut e = editor();
        e.begin_edit();
        e.on_editor(&EditorEventInput::Text(EditorText::new("abc", 3)));
        assert_eq!(e.on_editor(&EditorEventInput::Key(EditorKey::Enter)), EditorEvent::Submit);
        assert!(!e.is_editing());
        assert_eq!(e.text(), "abc");
    }

    #[test]
    fn backspace_and_cursor_keys_edit_text() {
        let mut e = editor();
        e.begin_edit();
        e.on_editor(&EditorEventInput::Text(EditorText::new("abcd", 4)));
        e.on_editor(&EditorEventInput::Key(EditorKey::Backspace));
        assert_eq!(e.text(), "abc");
        e.on_editor(&EditorEventInput::Key(EditorKey::Left));
        assert_eq!(e.cursor(), 2);
        e.on_editor(&EditorEventInput::Key(EditorKey::Right));
        assert_eq!(e.cursor(), 3);
    }

    #[test]
    fn clear_button_empties_the_field() {
        let mut e = TextEditor::new(0, "hello");
        let ev = e.on_gesture(HitId(ID_CLEAR), GestureKind::Tap);
        assert_eq!(ev, EditorEvent::Edited);
        assert_eq!(e.text(), "");
    }

    #[test]
    fn tapping_the_field_opens_the_ime() {
        let mut e = TextEditor::new(0, "");
        assert!(!e.is_editing());
        assert_eq!(e.on_gesture(HitId(ID_FIELD), GestureKind::Tap), EditorEvent::Edited);
        assert!(e.is_editing());
    }

    #[test]
    fn masked_editor_keeps_real_text() {
        let mut e = editor();
        e.set_masked(true);
        e.begin_edit();
        e.on_editor(&EditorEventInput::Text(EditorText::new("secret", 6)));
        assert_eq!(e.text(), "secret");
        assert!(e.is_masked());
    }

    #[test]
    fn max_chars_is_enforced() {
        let mut e = editor();
        e.set_max_chars(3);
        e.begin_edit();
        e.on_editor(&EditorEventInput::Text(EditorText::new("abcdef", 6)));
        assert_eq!(e.text(), "abc");
    }
}
