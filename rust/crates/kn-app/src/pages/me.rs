use super::*;
use crate::Novelink;
use kn_platform::InputEvent;
use kn_render::{Bitmap, Rect};
use kn_ui::{Cx, Page, PageId, Transition};
struct LoginResult(Result<(), String>);
#[derive(Default)]
pub struct MePage {
    busy: bool,
    notice: String,
    confirm: Option<(u8, choice::Choice)>,
    about: bool,
    about_backdrop: Option<Bitmap>,
}
impl Page<Novelink> for MePage {
    fn id(&self) -> PageId {
        PageId(130)
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, f: &mut Bitmap) {
        if let Some((_, c)) = &mut self.confirm {
            c.render(cx, f);
            return;
        }
        let m = cx.app.metrics;
        if self.about {
            if let Some(bg) = &self.about_backdrop {
                f.blit(bg, bg.bounds(), 0, 0);
            }
            cx.hits.clear();
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::dialog(
                &mut ink,
                f,
                cx.hits,
                &cx.theme,
                &m,
                "关于 Novelink",
                &[
                    &format!("Novelink Android {}", crate::update::APP_VERSION),
                    "Novelia 第三方阅读客户端",
                    "开源许可 · GPL-3.0-or-later",
                    "感谢 mmnnwjw 的 Kindlia 与 KinNovel",
                    crate::update::PROJECT_URL,
                ],
                &[
                    ("检查更新", HitId(2), ButtonStyle::Primary),
                    ("关闭", HitId(1), ButtonStyle::Secondary),
                ],
            );
            return;
        }
        header(cx, f, "我的", false);
        let w = cx.width;
        let top = (m.header_h() + m.section_gap()) as i32;
        let signed = cx.app.repo.api.signed_in();
        let username = cx.app.repo.api.username();
        let card_h = (m.touch as f32 * 1.45).round() as u32;
        let card = Rect::new(m.margin as i32, top, w - 2 * m.margin, card_h);
        widgets::card(f, &cx.theme, &m, card);

        let mut ink = Ink {
            fonts: cx.fonts,
            glyphs: cx.glyphs,
            chain: &cx.app.ui_fonts,
        };
        let pad = (m.margin as i32 * 2 / 3).max(16);
        let btn_w = (m.touch * 2).min(card.w / 3);
        let btn_h = (m.touch * 4 / 5).max(m.tiny as u32 * 2);
        let btn_r = Rect::new(
            card.right() - pad - btn_w as i32,
            card.y + (card.h as i32 - btn_h as i32) / 2,
            btn_w,
            btn_h,
        );
        let text_w = (btn_r.x - card.x - pad * 2).max(1) as f32;
        let line1 = ink.fit(
            if signed {
                &username
            } else {
                "未登录 Novelia 账号"
            },
            m.body,
            text_w,
        );
        let status_line = if cx.app.repo.offline {
            "离线模式 · 仅限已缓存内容"
        } else if signed && cx.app.config.gateway_enabled {
            "已登录 · 反代已启用"
        } else if signed {
            "已登录 · 直连模式"
        } else if cx.app.config.gateway_enabled {
            "反代已启用 · 登录后同步收藏与历史"
        } else {
            "直连模式 · 仅在登录时使用密码"
        };
        let line2 = ink.fit(status_line, m.small, text_w);
        let text_total = (m.body * 1.25 + m.small * 1.3) as i32;
        let ty = card.y + (card.h as i32 - text_total) / 2;
        ink.text(f, card.x + pad, ty, &line1, m.body, cx.theme.foreground);
        ink.text(
            f,
            card.x + pad,
            ty + (m.body * 1.35) as i32,
            &line2,
            m.small,
            cx.theme.muted,
        );
        widgets::button(
            &mut ink,
            f,
            &cx.theme,
            &m,
            btn_r,
            if signed { "退出登录" } else { "登录" },
            if self.busy {
                ButtonStyle::Disabled
            } else if signed {
                ButtonStyle::Secondary
            } else {
                ButtonStyle::Primary
            },
        );
        cx.hits
            .add(HitId(if signed { 13 } else { 10 }), btn_r)
            .rounded(m.radius)
            .enabled(!self.busy);

        let rows_list: [(&str, &str, u32); 7] = [
            ("阅读统计", "阅读时长与偏好概览", 24),
            ("设置", "阅读排版、显示、内容与网络", 20),
            ("本地书籍", "已缓存的 EPUB 文件 · 长按删除", 26),
            ("存储空间", "缓存大小统计与清理", 21),
            ("检查更新", "从 GitHub 查询 Novelink 新版本", 25),
            ("关于 Novelink", "Android 版 · 通过 APK 更新", 22),
            ("退出应用", "返回系统桌面", 23),
        ];
        let start = card.bottom() as u32 + m.section_gap();
        let avail = cx
            .height
            .saturating_sub(m.tab_bar_h() + m.touch + start);
        let row_h = (avail / rows_list.len() as u32)
            .min((m.touch as f32 * 1.12) as u32)
            .max(m.small as u32 * 2);
        for (i, (t, sub, id)) in rows_list.iter().enumerate() {
            row(
                cx,
                f,
                Rect::new(0, (start + i as u32 * row_h) as i32, w, row_h),
                t,
                sub,
                ">",
                Some(*id),
            );
        }
        let status = if self.notice.is_empty() {
            cx.app.history_status.clone()
        } else {
            self.notice.clone()
        };
        label(
            cx,
            f,
            Rect::new(
                0,
                cx.height.saturating_sub(m.tab_bar_h() + m.touch) as i32,
                w,
                m.touch,
            ),
            &status,
            true,
        );
        draw_tabs(cx, f, 3);
    }
    fn wants_backdrop(&self) -> kn_ui::Backdrop {
        if self.about {
            if self.about_backdrop.is_none() {
                kn_ui::Backdrop::CleanFrame
            } else {
                kn_ui::Backdrop::None
            }
        } else {
            self.confirm
                .as_ref()
                .map(|(_, c)| c.wants_backdrop())
                .unwrap_or(kn_ui::Backdrop::None)
        }
    }
    fn set_backdrop(&mut self, b: Option<Bitmap>) {
        if self.about {
            self.about_backdrop = b;
        } else if let Some((_, c)) = &mut self.confirm {
            c.set_backdrop(b);
        }
    }
    fn on_input(&mut self, cx: &mut Cx<Novelink>, e: &InputEvent) -> Transition<Novelink> {
        if matches!(e,InputEvent::Gesture(g) if g.kind==kn_platform::GestureKind::Down) {
            return Transition::None;
        }
        if self.about {
            match hit(cx, e) {
                Some(1) | Some(u32::MAX) => {
                    self.about = false;
                    self.about_backdrop = None;
                    cx.request_redraw();
                }
                Some(2) => {
                    self.about = false;
                    self.about_backdrop = None;
                    return Transition::Push(Box::new(update::UpdatePage::new()));
                }
                _ => {}
            }
            return Transition::None;
        }

        if let Some((action, choice)) = &mut self.confirm {
            let action = *action;
            match choice.input(cx, e) {
                choice::Event::Selected(1) => {
                    self.confirm = None;
                    if action == 23 {
                        return Transition::Exit;
                    }
                    let api = cx.app.repo.api.clone();
                    self.busy = true;
                    cx.spawn(move || LoginResult(api.logout()));
                }
                choice::Event::Selected(_) | choice::Event::Cancel => self.confirm = None,
                _ => {}
            }
            cx.request_redraw();
            return Transition::None;
        }
        if let Some(t) = tab_input(cx, e, 3) {
            return t;
        }
        match hit(cx, e) {
            Some(10) => return Transition::Push(Box::new(login::LoginPage::new())),
            Some(13) if !self.busy => {
                self.confirm = Some((
                    13,
                    choice::Choice::new("退出当前账号？", ["取消", "退出登录"], Some(0)),
                ))
            }
            Some(23) => {
                self.confirm = Some((
                    23,
                    choice::Choice::new("退出 Novelink？", ["取消", "退出应用"], Some(0)),
                ))
            }
            Some(20) => return Transition::Push(Box::new(settings::SettingsPage::new(cx.app))),
            Some(21) => return Transition::Push(Box::new(storage::StoragePage::default())),
            Some(25) => return Transition::Push(Box::new(update::UpdatePage::new())),
            Some(22) => {
                self.about = true;
                self.about_backdrop = None;
                cx.request_redraw();
                return Transition::None;
            }
            Some(24) => return Transition::Push(Box::new(stats::StatsPage::default())),
            Some(26) => return Transition::Push(Box::new(library::LibraryPage::local_books())),
            _ => {}
        }
        cx.request_redraw();
        Transition::None
    }
    fn on_message(&mut self, cx: &mut Cx<Novelink>, m: Box<dyn std::any::Any + Send>) {
        if let Ok(r) = m.downcast::<LoginResult>() {
            self.busy = false;
            self.notice = match r.0 {
                Ok(()) => {
                    cx.toast("账号状态已更新");
                    String::new()
                }
                Err(e) => e,
            };
            cx.request_redraw();
        }
    }
}
