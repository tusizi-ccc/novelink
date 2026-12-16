//! 操作教程弹窗: 第一次用到某个页面时弹出该页的手势说明。两个按钮:
//! 「我知道了」= 不再提示 (记到 `config.tips_seen`); 「感觉会忘记」= 这次先关掉,
//! 下次启动 Novelink 后再进这个页面时仍会提示 (只记在内存 `tips_later` 里)。
//! 设置里关掉「操作提示」则全部不弹; 重新打开会把记录清空。
//!
//! 页面接入: `render` 最后调 [`show`], `on_input` 最前面调 [`input`]。

use kn_platform::{GestureKind, InputEvent};
use kn_render::{Bitmap, Point};
use kn_ui::widgets::{self, Ink};
use kn_ui::{Cx, HitId};

use crate::Novelink;

const HIT_GOT_IT: HitId = HitId(u32::MAX - 1);
const HIT_LATER: HitId = HitId(u32::MAX - 2);

pub struct Tip {
    pub key: &'static str,
    pub title: &'static str,
    pub lines: &'static [&'static str],
}

pub const SHELF: Tip = Tip {
    key: "shelf",
    title: "书架",
    lines: &["长按书籍可移动到其他收藏夹或移出。本地书籍在「我的 → 本地书籍」。"],
};

pub const READER: Tip = Tip {
    key: "reader",
    title: "阅读",
    lines: &[
        "点左右翻页，点中间或从顶部下滑打开菜单。",
        "长按书签按钮管理书签，点「注」查看注释。",
    ],
};

pub const BOOKMARKS: Tip = Tip {
    key: "bookmarks",
    title: "目录与书签",
    lines: &["长按一条书签可删除。"],
};

/// 这个提示现在该不该弹: 设置里开着、没点过「我知道了」、这次运行也没点过「感觉会忘记」。
fn pending(app: &Novelink, key: &str) -> bool {
    app.config.operation_tips
        && !app.tips_later.contains(key)
        && !app.config.tips_seen.iter().any(|k| k == key)
}

/// 在 `render` 最后调用: `when` 为真且该弹时弹出, 弹出中的这个提示画在最上层。
pub fn show(cx: &mut Cx<Novelink>, frame: &mut Bitmap, tip: &'static Tip, when: bool) {
    if when && cx.app.tip_open.is_none() && pending(cx.app, tip.key) {
        cx.app.tip_open = Some(tip.key);
    }
    if cx.app.tip_open == Some(tip.key) {
        let (theme, m) = (cx.theme, cx.app.metrics);
        let chain = cx.app.ui_fonts.clone();
        let mut ink = Ink {
            fonts: &*cx.fonts,
            glyphs: &mut *cx.glyphs,
            chain: &chain,
        };
        widgets::tip_dialog(
            &mut ink,
            frame,
            cx.hits,
            &theme,
            &m,
            tip.title,
            tip.lines,
            HIT_LATER,
            HIT_GOT_IT,
        );
    }
}

/// 在 `on_input` 最前面调用: 这个提示正弹着时处理并吞掉输入 (返回 true)。
pub fn input(cx: &mut Cx<Novelink>, event: &InputEvent, tip: &'static Tip) -> bool {
    if cx.app.tip_open != Some(tip.key) {
        return false;
    }
    if super::back_pressed(event) {
        cx.app.tips_later.insert(tip.key);
        close(cx);
        return true;
    }
    // 只吞手势。输入法事件必须继续交给页面里的输入框，否则打字会被弹窗吃掉。
    let InputEvent::Gesture(g) = event else {
        return false;
    };
    if g.kind == GestureKind::Tap {
        let hit = cx.hits.at(Point {
            x: g.start.0,
            y: g.start.1,
        });
        match hit {
            Some(HIT_GOT_IT) => {
                if !cx.app.config.tips_seen.iter().any(|k| k == tip.key) {
                    cx.app.config.tips_seen.push(tip.key.to_string());
                    let _ = cx.app.save_config();
                }
                close(cx);
            }
            Some(HIT_LATER) => {
                cx.app.tips_later.insert(tip.key);
                close(cx);
            }
            _ => {}
        }
    }
    true
}

fn close(cx: &mut Cx<Novelink>) {
    cx.app.tip_open = None;
    cx.request_redraw();
}
