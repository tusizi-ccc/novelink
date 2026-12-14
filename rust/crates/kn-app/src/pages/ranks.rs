//! 复用 KinNovel 发现分类的列表行；分类和条件来自源站 option.ts。
use super::*;
use kn_platform::InputEvent;
use kn_render::{Bitmap, Rect};
use kn_ui::{Cx, Page, PageId, Transition};
pub struct RankCategories;
const CATEGORIES: [(&str, &str, &str, usize); 4] = [
    ("成为小说家：流派", "按题材与流派浏览 Syosetu 榜单", "syosetu", 1),
    ("成为小说家：综合", "全站日榜 / 周榜 / 月榜 / 累计", "syosetu", 0),
    ("成为小说家：异世界转移/转生", "异世界转移与转生专属排行", "syosetu", 2),
    ("Kakuyomu：流派", "Kakuyomu 综合与流派热门排行", "kakuyomu", 0),
];
impl Page<Novelink> for RankCategories {
    fn id(&self) -> PageId {
        PageId(13)
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, f: &mut Bitmap) {
        header(cx, f, "发现", false);
        let m = cx.app.metrics;
        let seg_y = m.header_h() + m.section_gap();
        let mut ink = kn_ui::widgets::Ink {
            fonts: cx.fonts,
            glyphs: cx.glyphs,
            chain: &cx.app.ui_fonts,
        };
        widgets::segmented(
            &mut ink,
            f,
            cx.hits,
            &cx.theme,
            &m,
            Rect::new(
                m.margin as i32,
                seg_y as i32,
                cx.width - 2 * m.margin,
                m.touch,
            ),
            &["Web小说", "文库小说", "排行"],
            2,
            50,
        );
        let list_top = seg_y + m.touch + m.section_gap();
        for (i, (name, sub, _, _)) in CATEGORIES.iter().enumerate() {
            row(
                cx,
                f,
                Rect::new(
                    0,
                    (list_top + i as u32 * m.row_h()) as i32,
                    cx.width,
                    m.row_h(),
                ),
                name,
                sub,
                ">",
                Some(100 + i as u32),
            );
        }
        draw_tabs(cx, f, 2);
    }
    fn on_input(&mut self, cx: &mut Cx<Novelink>, e: &InputEvent) -> Transition<Novelink> {
        // 按下反馈由运行时负责；等完整手势再修改页面，避免按下/抬起各整页刷新一次。
        if matches!(e, InputEvent::Gesture(g) if g.kind == kn_platform::GestureKind::Down) {
            return Transition::None;
        }
        if let Some(t) = tab_input(cx, e, 2) {
            return t;
        }
        match hit(cx, e) {
            Some(50) => Transition::Root(Box::new(library::LibraryPage::discover())),
            Some(51) => Transition::Root(Box::new(cloud::CloudPage::root(cloud::Mode::Wenku(
                String::new(),
                0,
            )))),
            Some(52) => Transition::None,
            Some(id) if (100..104).contains(&id) => {
                let (_, _, p, k) = CATEGORIES[(id - 100) as usize];
                Transition::Push(Box::new(cloud::CloudPage::rank(p, k)))
            }
            _ => Transition::None,
        }
    }
}
