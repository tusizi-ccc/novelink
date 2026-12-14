//! 登录页。两种入口:
//! - 欢迎页: 联网启动、没有登录、也没点过「先逛逛」时代替书架作为首页 (`Novelink::home_page`)。
//!   登录成功或「先逛逛」后以书架为根。
//! - 普通登录页: 「我的」账号卡片、需要登录的页面 (历史、评论、通知、商城) 的「登录」按钮压栈进入, 成功后返回。
//!
//! 版面固定: 标题、说明、邮箱、密码、登录按钮始终在上半屏; 点输入框时下半屏换成键盘
//! (`TextEditor::render_keys`), 收起时那里是「先逛逛」和注册说明。打字只刷新输入框和按下的键。
//! 邮箱、密码默认英文键盘; 密码默认显示成圆点, 旁边的「显示」可切换。
//! 使用 Novelia auth 的访问令牌和刷新 Cookie，不保存密码。

use std::any::Any;

use kn_platform::{GestureKind, InputEvent};
use kn_render::{Bitmap, Point, Rect};
use kn_ui::keyboard::{EditorEvent, TextEditor};
use kn_ui::widgets::{self, ButtonStyle, Ink, Metrics};
use kn_ui::{Cx, HitId, Hits, Page, PageId, Theme, Transition};

use crate::Novelink;

const HIT_BACK: HitId = HitId(1);
const HIT_EMAIL: HitId = HitId(2);
const HIT_PASSWORD: HitId = HitId(3);
const HIT_SHOW: HitId = HitId(4);
const HIT_LOGIN: HitId = HitId(5);
const HIT_SKIP: HitId = HitId(6);
const EMAIL_BASE: u32 = 5000;
const PASSWORD_BASE: u32 = 5300;

/// 注册只能在网页上做 (需要邮箱验证码)
const SITE: &str = "auth.novelia.cc";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Email,
    Password,
}

struct LoginDone(Result<(), String>);

pub struct LoginPage {
    welcome: bool,
    email: TextEditor,
    password: TextEditor,
    /// 正在输入的框 (键盘打开)
    focus: Option<Field>,
    logging_in: bool,
    message: Option<String>,
    /// 键盘顶边 (上次绘制); 点它上面的空白处收起键盘
    keys_top: i32,
    /// 登录成功或「先逛逛」后的导航 (`take_transition`)
    done: Option<Transition<Novelink>>,
}

impl LoginPage {
    fn build(welcome: bool) -> Self {
        let mut email = TextEditor::new(EMAIL_BASE, "");
        email.set_chinese(false);
        email.set_max_chars(128);
        let mut password = TextEditor::new(PASSWORD_BASE, "");
        password.set_chinese(false);
        password.set_masked(true);
        password.set_sensitive(true);
        password.set_max_chars(256);
        LoginPage {
            welcome,
            email,
            password,
            focus: None,
            logging_in: false,
            message: None,
            keys_top: i32::MAX,
            done: None,
        }
    }

    /// 启动时的欢迎页 (栈底)。
    pub fn welcome() -> Self {
        Self::build(true)
    }

    /// 从其它页面进入, 登录后返回。
    pub fn new() -> Self {
        Self::build(false)
    }

    /// 保存的账号被服务器拒绝 (密码改了等) 后弹出: 邮箱已填好。
    pub fn rejected(email: &str) -> Self {
        let mut page = Self::build(false);
        page.email.set_text(email);
        page.message = Some("保存的账号无法登录（密码可能已修改），请重新登录".into());
        page
    }

    fn editor(&mut self, field: Field) -> &mut TextEditor {
        match field {
            Field::Email => &mut self.email,
            Field::Password => &mut self.password,
        }
    }

    fn focus(&mut self, cx: &mut Cx<Novelink>, field: Option<Field>) {
        if self.focus == field {
            return;
        }
        if let Some(old) = self.focus {
            self.editor(old).finish();
        }
        self.focus = field;
        if let Some(f) = field {
            self.editor(f).begin_edit();
        }
        cx.request_redraw();
    }

    fn submit(&mut self, cx: &mut Cx<Novelink>) {
        if self.logging_in {
            return;
        }
        self.focus(cx, None);
        cx.request_redraw();
        let username = self.email.text().trim().to_owned();
        let password = self.password.text();
        if username.is_empty() || password.is_empty() {
            self.message = Some("请输入用户名与密码".into());
            return;
        }
        if cx.app.repo.offline {
            self.message = Some("离线模式无法登录".into());
            return;
        }
        self.logging_in = true;
        self.password.set_text("");
        let api = cx.app.repo.api.clone();
        cx.spawn(move || LoginDone(api.login(&username, &password)));
        cx.request_redraw();
    }
    fn finish(&mut self, cx: &mut Cx<Novelink>) {
        self.done = Some(if self.welcome {
            Transition::Root(Box::new(super::library::LibraryPage::shelf()))
        } else {
            Transition::Back
        });
        cx.request_redraw();
    }
}

/// 不在输入时的输入框 (与 `TextEditor::render_field` 同样的外形, 没有光标)。
#[allow(clippy::too_many_arguments)]
fn draw_idle_field(
    ink: &mut Ink,
    frame: &mut Bitmap,
    hits: &mut Hits,
    theme: &Theme,
    m: &Metrics,
    r: Rect,
    editor: &TextEditor,
    placeholder: &str,
    id: HitId,
) {
    frame.rounded_rect(
        r,
        m.radius,
        Some(theme.background),
        Some(theme.foreground),
        2,
    );
    let pad = m.margin as i32 / 2;
    let text = editor.text();
    let (shown, color) = if text.is_empty() {
        (placeholder.to_string(), theme.muted)
    } else if editor.is_masked() {
        ("●".repeat(text.chars().count()), theme.foreground)
    } else {
        (text, theme.foreground)
    };
    let shown = ink.fit(&shown, m.body, (r.w as i32 - 2 * pad).max(0) as f32);
    ink.text(
        frame,
        r.x + pad,
        r.y + (r.h as i32 - (m.body * 1.25) as i32) / 2,
        &shown,
        m.body,
        color,
    );
    hits.add(id, r).rounded(m.radius);
}

impl Page<Novelink> for LoginPage {
    fn id(&self) -> PageId {
        PageId(190)
    }

    fn render(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        let theme = cx.theme;
        let m = cx.app.metrics;
        let chain = cx.app.ui_fonts.clone();
        let mut ink = Ink {
            fonts: &*cx.fonts,
            glyphs: &mut *cx.glyphs,
            chain: &chain,
        };
        let back = !self.welcome || self.focus.is_some();
        let bar = widgets::header(
            &mut ink,
            frame,
            &theme,
            &m,
            if self.welcome { "欢迎" } else { "登录" },
            "",
            back,
            false,
        );
        if back {
            cx.hits.add(HIT_BACK, Rect::new(0, 0, bar.h, bar.h));
        }
        let side = m.margin as i32;
        let width = cx.width as i32 - 2 * side;
        let gap = m.margin as i32 / 3;
        let mut y = bar.bottom() + m.margin as i32;

        let title = if self.welcome {
            "欢迎使用 Novelink"
        } else {
            "登录 Novelia 账号"
        };
        ink.text(frame, side, y, title, m.title, theme.foreground);
        y += (m.title * 1.4) as i32;
        let intro = ink.fit("登录后同步书架、阅读进度和历史记录", m.small, width as f32);
        ink.text(frame, side, y, &intro, m.small, theme.muted);
        y += (m.small * 1.4) as i32 + m.margin as i32;

        // 邮箱 / 密码
        let label_h = (m.small * 1.5) as i32;
        let field_h = TextEditor::field_height(&m);
        let show_w = (m.touch as f32 * 1.3) as i32;
        let fields = [
            (Field::Email, "用户名", "注册时的用户名", HIT_EMAIL),
            (Field::Password, "密码", "密码", HIT_PASSWORD),
        ];
        for (field, label, placeholder, id) in fields {
            ink.text(frame, side, y, label, m.small, theme.muted);
            y += label_h;
            let w = if field == Field::Password {
                width - show_w - gap
            } else {
                width
            };
            let r = Rect::new(side, y, w.max(0) as u32, field_h);
            if self.focus == Some(field) {
                let editor = match field {
                    Field::Email => &self.email,
                    Field::Password => &self.password,
                };
                editor.render_field(&mut ink, frame, cx.hits, &theme, &m, r, placeholder);
            } else {
                let editor = match field {
                    Field::Email => &self.email,
                    Field::Password => &self.password,
                };
                draw_idle_field(
                    &mut ink,
                    frame,
                    cx.hits,
                    &theme,
                    &m,
                    r,
                    editor,
                    placeholder,
                    id,
                );
            }
            if field == Field::Password {
                let sr = Rect::new(r.right() + gap, y, show_w as u32, field_h);
                widgets::button(
                    &mut ink,
                    frame,
                    &theme,
                    &m,
                    sr,
                    if self.password.is_masked() {
                        "显示"
                    } else {
                        "隐藏"
                    },
                    ButtonStyle::Secondary,
                );
                cx.hits.add(HIT_SHOW, sr).rounded(m.radius);
            }
            y += field_h as i32 + gap;
        }

        // 错误提示 (一行) + 登录按钮
        let msg_h = (m.small * 1.6) as i32;
        if let Some(msg) = &self.message {
            let text = ink.fit(msg, m.small, width as f32);
            ink.text(
                frame,
                side,
                y + (msg_h - (m.small * 1.25) as i32) / 2,
                &text,
                m.small,
                theme.foreground,
            );
        }
        y += msg_h;
        let br = Rect::new(side, y, width as u32, m.touch);
        let (label, style) = if self.logging_in {
            ("登录中…", ButtonStyle::Disabled)
        } else {
            ("登录", ButtonStyle::Primary)
        };
        widgets::button(&mut ink, frame, &theme, &m, br, label, style);
        cx.hits
            .add(HIT_LOGIN, br)
            .rounded(m.radius)
            .enabled(!self.logging_in);
        let y = br.bottom() + m.margin as i32;

        if let Some(field) = self.focus {
            let kh = TextEditor::keys_height(&m);
            let kr = Rect::new(0, cx.height as i32 - kh as i32, cx.width, kh);
            self.keys_top = kr.y;
            let enter = if field == Field::Email {
                "下一项"
            } else {
                "登录"
            };
            self.editor(field)
                .render_keys(&mut ink, frame, cx.hits, &theme, &m, kr, enter);
        } else {
            // 次要操作贴在屏幕底部 (键盘打开时这里是键盘)
            let line = (m.small * 1.6) as i32;
            let notes = if self.welcome { 2 } else { 1 };
            let mut y = (cx.height as i32
                - m.margin as i32
                - notes * line
                - if self.welcome {
                    m.touch as i32 + gap
                } else {
                    0
                })
            .max(y);
            if self.welcome {
                let sr = Rect::new(side, y, width as u32, m.touch);
                widgets::button(
                    &mut ink,
                    frame,
                    &theme,
                    &m,
                    sr,
                    "先逛逛",
                    ButtonStyle::Secondary,
                );
                cx.hits.add(HIT_SKIP, sr).rounded(m.radius);
                y = sr.bottom() + gap;
                let note = ink.fit(
                    "不登录也能浏览 Web小说、文库小说和排行，之后可在「我的」里登录",
                    m.small,
                    width as f32,
                );
                ink.text_centered(
                    frame,
                    Rect::new(side, y, width as u32, line as u32),
                    &note,
                    m.small,
                    theme.muted,
                );
                y += line;
            }
            let reg = format!("还没有账号？请在手机或电脑上访问 {SITE} 注册");
            let reg = ink.fit(&reg, m.small, width as f32);
            ink.text_centered(
                frame,
                Rect::new(side, y, width as u32, line as u32),
                &reg,
                m.small,
                theme.muted,
            );
        }
        super::tips::show(cx, frame, &super::tips::KEYBOARD, self.focus.is_some());
    }

    fn leave(&mut self, _: &mut Cx<Novelink>) {
        self.email.finish();
        self.password.finish();
        self.focus = None;
    }

    fn take_transition(&mut self) -> Transition<Novelink> {
        self.done.take().unwrap_or(Transition::None)
    }

    fn on_message(&mut self, cx: &mut Cx<Novelink>, msg: Box<dyn Any + Send>) {
        if let Ok(done) = msg.downcast::<LoginDone>() {
            self.logging_in = false;
            match done.0 {
                Ok(()) => {
                    log::info!("[account] 已登录");
                    cx.app.config.welcome_skipped = true;
                    if let Err(e) = cx.app.save_config() {
                        self.message = Some(e);
                    }
                    self.finish(cx);
                }
                Err(e) => {
                    self.message = Some(format!("登录失败: {e}"));
                    cx.request_redraw();
                }
            }
        }
    }

    fn on_input(&mut self, cx: &mut Cx<Novelink>, event: &InputEvent) -> Transition<Novelink> {
        if super::tips::input(cx, event, &super::tips::KEYBOARD) {
            return Transition::None;
        }
        if super::back_pressed(event) {
            if self.focus.is_some() {
                self.focus(cx, None);
                return Transition::None;
            }
            return if self.welcome { Transition::Exit } else { Transition::Back };
        }
        // 系统输入法事件：文本整体替换 / 回车 / 退格
        if let Some(field) = self.focus {
            let ev = kn_ui::keyboard::editor_input(self.editor(field), event);
            if let Some(ev) = ev {
                match ev {
                    EditorEvent::None => {}
                    EditorEvent::Edited => cx.request_redraw(),
                    EditorEvent::Submit if field == Field::Email => {
                        self.focus(cx, Some(Field::Password))
                    }
                    EditorEvent::Submit => self.submit(cx),
                }
                return Transition::None;
            }
        }
        let InputEvent::Gesture(g) = event else {
            return Transition::None;
        };
        if g.kind == GestureKind::Down {
            return Transition::None;
        }
        let hit = cx.hits.at(Point {
            x: g.start.0,
            y: g.start.1,
        });
        if let Some(field) = self.focus {
            if let Some(hit) = hit.filter(|h| self.editor(field).owns(*h)) {
                match self.editor(field).on_gesture(hit, g.kind) {
                    EditorEvent::None => {}
                    EditorEvent::Edited => cx.request_redraw(),
                    EditorEvent::Submit if field == Field::Email => {
                        self.focus(cx, Some(Field::Password))
                    }
                    EditorEvent::Submit => self.submit(cx),
                }
                return Transition::None;
            }
        }
        if g.kind != GestureKind::Tap {
            return Transition::None;
        }
        match hit {
            Some(HIT_BACK) if self.focus.is_some() => self.focus(cx, None),
            Some(HIT_BACK) => return Transition::Back,
            Some(HIT_EMAIL) => self.focus(cx, Some(Field::Email)),
            Some(HIT_PASSWORD) => self.focus(cx, Some(Field::Password)),
            Some(HIT_SHOW) => {
                let masked = self.password.is_masked();
                self.password.set_masked(!masked);
                cx.request_redraw();
            }
            Some(HIT_LOGIN) => self.submit(cx),
            Some(HIT_SKIP) => {
                cx.app.config.welcome_skipped = true;
                let _ = cx.app.save_config();
                return Transition::Root(Box::new(super::library::LibraryPage::shelf()));
            }
            // 点键盘上方的空白处收起键盘 (键盘里键与键之间的空隙不算)
            None if self.focus.is_some() && g.start.1 < self.keys_top => self.focus(cx, None),
            _ => {}
        }
        Transition::None
    }
}
