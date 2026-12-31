mod data;
#[cfg(test)]
pub(crate) use data::has_local_volume;
pub use data::{open_volume, open_volume_with_progress, DownloadStage};
use data::{fetch, rank_options};
// AutoNovel 读者功能：复用 KinNovel 列表/分页/键盘，页面只在工作池中请求网络。
use super::*;
use crate::{api::encode, model::NovelKey, repository::Repository, store::Config, Novelink};
use kn_platform::{GestureKind, InputEvent};
use kn_render::{Bitmap, Point, Rect};
use kn_ui::{
    keyboard::{EditorEvent, TextEditor},
    Cx, Page, PageId, Transition,
};
use serde_json::{json, Value};
use std::any::Any;
const WENKU_LEVELS: [&str; 7] = [
    "全部小说",
    "轻小说",
    "轻文学",
    "文学",
    "非小说",
    "R18男性向",
    "R18女性向",
];

// 文库请求与绘制共享同一个版面。标题留两行，封面按 2:3 等比放入。
#[derive(Clone, Copy)]
struct CoverGrid {
    cols: u32,
    rows: u32,
    left: u32,
    top: u32,
    gap: u32,
    width: u32,
    height: u32,
    cover_w: u32,
    line: u32,
}

fn anchored_page(page: usize, old_size: usize, new_size: usize) -> usize {
    page.saturating_mul(old_size) / new_size.max(1)
}

impl CoverGrid {
    fn new(m: &widgets::Metrics, width: u32, top: u32, available: u32) -> Self {
        let cols = match width {
            0..=779 => 2,
            780..=1399 => 3,
            _ => (width / 350).min(8),
        };
        let gap = m.section_gap();
        let line = (m.small * 1.25).ceil() as u32;
        let cell = width.saturating_sub(2 * m.margin + (cols - 1) * gap) / cols;
        let natural = cell * 3 / 2 + 2 * line + gap * 2;
        let rows = ((available + gap + natural / 2) / natural).clamp(1, 32 / cols);
        let height = available.saturating_sub(gap * (rows - 1)) / rows;
        // 一屏解码后的封面合计不超过 7 MiB，给缓存中的占位与其他条目留空间。
        let budget_w = (7.0 * 1024.0 * 1024.0 / (6 * rows * cols) as f32).sqrt() as u32;
        let cover_w = cell.min(height.saturating_sub(2 * line + gap) * 2 / 3).min(budget_w);
        Self { cols, rows, left: m.margin, top, gap, width: cell, height, cover_w, line }
    }

    fn capacity(self) -> usize {
        (self.cols * self.rows) as usize
    }

    fn cell(self, index: usize) -> (Rect, Rect) {
        let i = index as u32;
        let x = self.left + (i % self.cols) * (self.width + self.gap);
        let y = self.top + (i / self.cols) * (self.height + self.gap);
        let h = self.cover_w * 3 / 2;
        let padding = self.height.saturating_sub(h + self.gap + self.line * 2) / 2;
        let slot = Rect::new((x + (self.width - self.cover_w) / 2) as i32,
                             (y + padding) as i32, self.cover_w, h);
        (Rect::new(x as i32, y as i32, self.width, self.height), slot)
    }
}

#[derive(Clone)]
pub enum Mode {
    Wenku(String, u8),
    WenkuBook(String),
    Folders(bool, Option<NovelKey>),
    Favorites(bool, String),
    History,
    Rank(String, String),
    Comments(String, Option<u64>),
}
#[derive(Clone)]
enum Action {
    Web(NovelKey),
    Wenku(String),
    Folder(String),
    Volume(String, String, bool),
    Downloaded(NovelKey, String),
    Comment(Value),
    Info(Value),
}
mod input;
mod view;

#[derive(Clone)]
struct Item {
    info: bibliography::Info,
    title: String,
    subtitle: String,
    badge: String,
    action: Action,
    cover: String,
}
struct ResultMessage(u64, Result<(Vec<Item>, usize, String, usize), String>);
/// 缓存可立即操作，在线更新仍用同一个 generation 防止覆盖新筛选/翻页/修改。
struct CachedResult(ResultMessage);
struct Mutation(Result<(), String>);
struct EpubProgress(u64, u8);
struct EpubResult(Result<NovelKey, String>);
struct CoverResult(String, Result<Bitmap, String>, bool);
enum CloudConfirm {
    FolderMenu {
        wenku: bool,
        id: String,
        title: String,
    },
    DeletePath(String),
}

struct PauseState(Result<bool, String>);
pub struct CloudPage {
    mode: Mode,
    root: bool,
    book_catalog: bool,
    items: Vec<Item>,
    page: usize,
    pages: usize,
    rows: usize,
    grid: bool,
    // 系统键盘异步收起，提交或返回时 cx.height 可能仍是被键盘压缩后的高度。
    list_height: u32,
    loading: bool,
    generation: u64,
    notice: String,
    rank_type: usize,
    rank_genre: usize,
    rank_status: usize,
    rank_remote: usize,
    rank_source_pages: usize,
    editor: TextEditor,
    editing: bool,
    searching: bool,
    return_on_close: bool,
    choice: Option<(u8, choice::Choice)>,
    confirm: Option<CloudConfirm>,
    rename_target: Option<String>,
    edit_kind: u8,
    history_paused: Option<bool>,
    download_progress: Option<u8>,
    wenku_resume: Option<(NovelKey, String)>,
    shelf_folder: Option<String>,
    pending: Option<Transition<Novelink>>,
    credits: bibliography::Visible,
    covers: crate::cover_cache::Cache<Option<Bitmap>>,
}
fn string(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_owned()
}
fn title(v: &Value) -> String {
    let zh = string(v, "titleZh");
    if zh.is_empty() {
        let jp = string(v, "titleJp");
        if jp.is_empty() {
            string(v, "title")
        } else {
            jp
        }
    } else {
        zh
    }
}
impl CloudPage {
    pub(super) fn shelf_wenku(
        id: String,
        resume: Option<(NovelKey, String)>,
        folder: Option<String>,
    ) -> Self {
        Self {
            wenku_resume: resume,
            shelf_folder: folder,
            ..Self::new(Mode::WenkuBook(id))
        }
    }

    pub fn wenku_search(query: String) -> Self {
        let mut page = Self::new(Mode::Wenku(query, 0));
        page.searching = true;
        page.return_on_close = true;
        page
    }
    pub fn rank(provider: &str, kind: usize) -> Self {
        Self {
            rank_type: kind,
            ..Self::new(Mode::Rank(provider.into(), "总计".into()))
        }
    }
    fn rank_choices(&self, field: u8) -> (&'static str, Vec<String>, usize) {
        let Mode::Rank(p, r) = &self.mode else {
            return ("", vec![], 0);
        };
        let (_, genres, status) = rank_options(p, self.rank_type);
        match field {
            0 => (
                "流派",
                genres.iter().map(|s| s.to_string()).collect(),
                self.rank_genre,
            ),
            1 => {
                let ranges: &[&str] = if p == "syosetu" {
                    &["总计", "每年", "季度", "每月", "每周", "每日"]
                } else {
                    &["总计", "每年", "每月", "每周", "每日"]
                };
                (
                    "范围",
                    ranges.iter().map(|s| s.to_string()).collect(),
                    ranges.iter().position(|s| *s == r).unwrap_or(0),
                )
            }
            _ => (
                "状态",
                status.iter().map(|s| s.to_string()).collect(),
                self.rank_status,
            ),
        }
    }
    fn tab(&self) -> Option<usize> {
        if !self.root {
            return None;
        }
        match self.mode {
            Mode::Wenku(..) | Mode::Rank(..) => Some(2),
            Mode::Folders(..) | Mode::Favorites(..) => Some(0),
            Mode::History => Some(1),
            _ => None,
        }
    }

    pub fn root(mode: Mode) -> Self {
        Self {
            root: true,
            ..Self::new(mode)
        }
    }
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            root: false,
            book_catalog: false,
            items: vec![],
            page: 0,
            pages: 1,
            rows: 6,
            grid: false,
            list_height: 0,
            loading: false,
            generation: 0,
            notice: String::new(),
            rank_type: 0,
            rank_genre: 0,
            rank_status: 0,
            rank_remote: 0,
            rank_source_pages: 1,
            editor: TextEditor::new(1000, ""),
            editing: false,
            searching: false,
            return_on_close: false,
            choice: None,
            confirm: None,
            rename_target: None,
            edit_kind: 0,
            history_paused: None,
            download_progress: None,
            wenku_resume: None,
            shelf_folder: None,
            pending: None,
            credits: Default::default(),
            covers: Default::default(),
        }
    }
    fn name(&self) -> &str {
        match self.mode {
            Mode::Wenku(..) => "文库小说",
            Mode::WenkuBook(_) => "文库详情与卷数",
            Mode::Folders(..) => "收藏夹",
            Mode::Favorites(..) => "我的收藏",
            Mode::History => "历史",
            Mode::Rank(ref p, _) => {
                if p == "kakuyomu" {
                    "Kakuyomu：流派"
                } else {
                    [
                        "成为小说家：综合",
                        "成为小说家：流派",
                        "成为小说家：异世界转移/转生",
                    ][self.rank_type % 3]
                }
            }
            Mode::Comments(..) => "书籍评论",
        }
    }
    fn wenku_layout(&self, cx: &Cx<Novelink>) -> (usize, Option<CoverGrid>) {
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let controls = if self.searching {
            gap + m.touch + gap
        } else {
            m.discover_controls_h()
        };
        let bottom = if self.tab().is_some() { m.tab_bar_h() } else { 0 };
        let top = m.header_h() + controls;
        let available = self.list_height.saturating_sub(top + m.pager_h() + bottom);
        if self.grid {
            let grid = CoverGrid::new(&m, cx.width, top, available);
            if grid.cover_w > 0 {
                return (grid.capacity(), Some(grid));
            }
        }
        ((available / m.row_h_cover()).max(1) as usize, None)
    }

    fn reflow_wenku(&mut self, cx: &mut Cx<Novelink>) {
        let rows = self.wenku_layout(cx).0;
        if rows != self.rows {
            self.page = anchored_page(self.page, self.rows, rows);
            self.loading = false;
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Cx<Novelink>) {
        self.load_with_cache(cx, true);
    }
    fn load_with_cache(&mut self, cx: &mut Cx<Novelink>, cache_first: bool) {
        if self.loading {
            return;
        }
        if matches!(self.mode, Mode::Wenku(..)) {
            self.rows = self.wenku_layout(cx).0;
        }
        if matches!(self.mode, Mode::History) && !cx.app.repo.api.signed_in() {
            self.loading = false;
            self.items.clear();
            self.pages = 1;
            self.page = 0;
            self.notice = "登录后同步与查看云端阅读历史".into();
            cx.request_redraw();
            return;
        }
        self.loading = true;
        self.notice = "加载中…".into();
        self.items.clear();
        self.credits.clear();

        let mut repo = cx.app.repo.clone();
        repo.api = repo.api.account_snapshot();
        // The shelf already resolved the latest local volume, including unread downloads.
        // Recheck progress when returning from the reader, which may have opened another volume.
        if matches!(self.mode, Mode::WenkuBook(_))
            && (self.generation != 0 || self.wenku_resume.is_none())
        {
            if let Some(resume) = self.find_wenku_resume(&repo) {
                self.wenku_resume = Some(resume);
            }
        }
        let has_download = self.wenku_resume.is_some();
        let folder = self.shelf_folder.clone();
        if matches!(self.mode, Mode::History) && !repo.offline && repo.api.signed_in() {
            let api = repo.api.clone();
            if let Some(s) = cx.spawner() {
                s.spawn_on(kn_ui::Lane::Net, true, move || {
                    PauseState(api.get::<bool>("user/read-history/paused"))
                });
            }
        }
        let config = cx.app.config.clone();
        let mode = self.mode.clone();
        let page = self.page;
        let rows = self.rows;
        let rank = (
            self.rank_type,
            self.rank_genre,
            self.rank_status,
            self.rank_remote,
        );
        self.generation += 1;
        let generation = self.generation;
        let poster = cx.page_poster();
        let spawner = cx.spawner();
        cx.spawn_local_droppable(move || {
            if repo.offline || cache_first {
                let mut cached = repo.clone();
                cached.offline = true;
                let result = fetch(&cached, &config, &mode, page, rows, rank).or_else(|error| {
                    match &mode {
                        Mode::WenkuBook(id) if has_download => {
                            data::downloaded_detail(&cached, id, folder).ok_or(error)
                        }
                        _ => Err(error),
                    }
                });
                if repo.offline {
                    poster.post(ResultMessage(generation, result));
                    return;
                }
                if result.is_ok() {
                    poster.post(CachedResult(ResultMessage(generation, result)));
                }
            }
            if let Some(spawner) = spawner {
                spawner.spawn_on(kn_ui::Lane::Net, true, move || {
                    ResultMessage(generation, fetch(&repo, &config, &mode, page, rows, rank))
                });
            }
        });
        cx.request_redraw();
    }
    fn mutate(&mut self, cx: &mut Cx<Novelink>, method: &str, path: String, body: Value) {
        if self.loading {
            return;
        }
        if cx.app.repo.offline {
            self.notice = "离线模式不可修改云端数据".into();
            return;
        }
        self.loading = true;
        self.generation += 1;
        let api = cx.app.repo.api.account_snapshot();
        let method = method.to_owned();
        let store = cx.app.repo.store.clone();
        cx.spawn(move || {
            Mutation(if method == "DELETE" && path == "user/read-history" {
                crate::history::clear_remote(&api, &store)
            } else {
                api.mutate(&method, &path, &body)
            })
        });
        cx.request_redraw();
    }
    fn editor(&mut self, text: &str, kind: u8) {
        self.editor
            .set_max_chars(if matches!(self.mode, Mode::Comments(..)) {
                3000
            } else {
                256
            });
        self.editor.set_text(text);
        self.editing = true;
        self.edit_kind = kind;
    }
    fn find_wenku_resume(&self, repo: &Repository) -> Option<(NovelKey, String)> {
        let Mode::WenkuBook(novel_id) = &self.mode else {
            return None;
        };
        let shelf = repo.store.shelf().ok()?;
        let mut best: Option<(u64, NovelKey, String)> = None;
        for entry in shelf {
            if entry.key.provider_id != "epub" {
                continue;
            }
            let Some(progress) = entry.progress else {
                continue;
            };
            let Some(src) = repo
                .store
                .read_cache::<serde_json::Value>("epub-source", &entry.key)
            else {
                continue;
            };
            if src["novel"].as_str() == Some(novel_id.as_str()) {
                if best.as_ref().is_none_or(|(t, _, _)| progress.updated_at >= *t) {
                    best = Some((progress.updated_at, entry.key, progress.chapter_id));
                }
            }
        }
        best.map(|(_, k, c)| (k, c))
    }
    fn submit(&mut self, cx: &mut Cx<Novelink>) {
        let text = self.editor.text();
        self.editor.finish();
        self.editing = false;
        if text.trim().is_empty() && !matches!(self.mode, Mode::Wenku(..)) {
            cx.request_redraw();
            return;
        }
        match &self.mode.clone() {
            Mode::Wenku(_, level) => {
                if !text.trim().is_empty() {
                    cx.app.repo.store.push_search_history(&text);
                }
                self.loading = false;
                self.mode = Mode::Wenku(text, *level);
                self.page = 0;
                self.load(cx);
            }
            Mode::Folders(wenku, _) => {
                let section = if *wenku { "wenku" } else { "web" };
                if self.edit_kind == 2 {
                    if let Some(path) = self.rename_target.take() {
                        self.mutate(cx, "PUT", path, json!({"title":text}));
                    }
                } else {
                    self.mutate(
                        cx,
                        "POST",
                        format!("user/favored-{section}"),
                        json!({"title":text}),
                    );
                }
            }
            Mode::Comments(subject, root) => {
                let mut body = json!({"content":text});
                if let Some(root) = root {
                    body["rootId"] = json!(root);
                }
                self.mutate(
                    cx,
                    "POST",
                    format!("forum:external/comment/novel/{}", encode(subject)),
                    body,
                );
            }
            _ => {}
        }
    }
}
impl Page<Novelink> for CloudPage {
    fn id(&self) -> PageId {
        PageId(if self.root && !self.searching {
            if matches!(self.mode, Mode::History) {
                14
            } else {
                12
            }
        } else {
            50
        })
    }
    fn enter(&mut self, cx: &mut Cx<Novelink>, _: bool) {
        self.list_height = cx.height;
        if matches!(self.mode, Mode::Wenku(..)) {
            let rows = self.wenku_layout(cx).0;
            self.page = anchored_page(self.page, self.rows, rows);
            self.loading = false;
            self.load(cx);
            return;
        }
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let controls = match self.mode {
            Mode::Favorites(..) => gap,
            Mode::Rank(..) => gap + m.option_h() + gap,
            Mode::History => {
                if cx.app.repo.api.signed_in() {
                    gap + m.touch + gap
                } else {
                    gap
                }
            }
            _ => gap + m.touch * 2 + gap,
        };
        self.rows = (cx.height.saturating_sub(
            m.header_h()
                + controls
                + m.pager_h()
                + if self.tab().is_some() {
                    m.tab_bar_h()
                } else {
                    0
                },
        ) / m.row_h_cover())
        .max(1) as usize;
        self.load(cx);
    }
    fn on_resize(&mut self, cx: &mut Cx<Novelink>) {
        if !self.editing && matches!(self.mode, Mode::Wenku(..)) {
            self.list_height = cx.height;
            self.reflow_wenku(cx);
        }
    }

    fn wants_backdrop(&self) -> kn_ui::Backdrop {
        self.choice
            .as_ref()
            .map(|(_, p)| p)
            .map(|p| p.wants_backdrop())
            .unwrap_or(kn_ui::Backdrop::None)
    }
    fn set_backdrop(&mut self, bg: Option<Bitmap>) {
        if let Some(p) = self.choice.as_mut().map(|(_, p)| p) {
            p.set_backdrop(bg);
        }
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        self.render_view(cx, frame)
    }

    fn leave(&mut self, _: &mut Cx<Novelink>) {
        self.credits.clear();
        self.editor.finish();
    }

    fn on_input(&mut self, cx: &mut Cx<Novelink>, event: &InputEvent) -> Transition<Novelink> {
        self.handle_input(cx, event)
    }

    fn on_message(&mut self, cx: &mut Cx<Novelink>, msg: Box<dyn Any + Send>) {
        if self.credits.handle(cx,msg.as_ref()) {return;}
        let msg = match msg.downcast::<PauseState>() {
            Ok(p) => {
                if let Ok(paused) = p.0 {
                    self.history_paused = Some(paused);
                    cx.request_redraw();
                }
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<CachedResult>() {
            Ok(cached) => {
                self.on_message(cx, Box::new(cached.0));
                return;
            }
            Err(msg) => msg,
        };
        let msg = match msg.downcast::<ResultMessage>() {
            Ok(r) => {
                if r.0 != self.generation {
                    return;
                }
                self.loading = false;
                match r.1 {
                    Ok((items, pages, notice, source_pages)) => {
                        self.rank_source_pages = source_pages;
                        self.items = items;
                        // The volume catalog paginates all loaded volumes using its own row height.
                        if !self.book_catalog {
                            self.pages = pages;
                            self.page = self.page.min(pages - 1);
                        }
                        self.notice = notice;
                    }
                    Err(e) => self.notice = e,
                }
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<Mutation>() {
            Ok(r) => {
                self.loading = false;
                match r.0 {
                    Ok(()) => {
                        self.notice = "操作已完成".into();
                        cx.toast("操作已完成");
                        self.load_with_cache(cx, false);
                    }
                    Err(e) => self.notice = e,
                }
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<CoverResult>() {
            Ok(r) => {
                if self.covers.contains_key(&r.0) {
                    let failed = r.2;
                    self.covers.finish(r.0, r.1.ok(), failed);
                }
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<EpubProgress>() {
            Ok(p) => {
                if p.0 == self.generation && self.loading {
                    self.notice = volumes::download_message(p.1).into();
                    self.download_progress = Some(p.1);
                    cx.request_redraw();
                }
                return;
            }
            Err(m) => m,
        };
        if let Ok(r) = msg.downcast::<EpubResult>() {
            self.loading = false;
            self.download_progress = None;
            match r.0 {
                Ok(key) => {
                    let id = cx
                        .app
                        .repo
                        .store
                        .progress(&key)
                        .map(|p| p.chapter_id)
                        .unwrap_or("0".into());
                    self.pending =
                        Some(Transition::Push(Box::new(reader::ReaderPage::new(key, id))));
                }
                Err(e) => self.notice = e,
            }
            cx.request_redraw();
        }
    }
    fn take_transition(&mut self) -> Transition<Novelink> {
        self.pending.take().unwrap_or(Transition::None)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn discover_controls_share_edges_and_height() {
        for (w, h) in [(600, 800), (1072, 1448), (1220, 2712), (2400, 1080)] {
            let m = widgets::Metrics::for_screen(w, h);
            let [search, left, right] = discover_rects(w, &m, 133);
            assert_eq!(left.w, right.w);
            assert_eq!(right.right(), (w - m.margin) as i32);
            assert_eq!(left.x - search.right(), right.x - left.right());
            for rect in [search, left, right] {
                assert_eq!((rect.y, rect.h), (133, m.touch));
            }
        }
    }

    #[test]
    fn grid_fits_complete_cells_and_retains_first_book() {
        for (width, height, cols) in [(600, 800, 2), (1072, 1448, 3), (1220, 2712, 3), (2400, 1080, 6)] {
            let m = widgets::Metrics::for_screen(width, height);
            let top = m.header_h() + m.discover_controls_h();
            let available = height - top - m.tab_bar_h() - m.pager_h();
            let grid = CoverGrid::new(&m, width, top, available);
            assert_eq!(grid.cols, cols);
            assert!(grid.cover_w > 0);
            for i in 0..grid.capacity() {
                let (cell, cover) = grid.cell(i);
                assert_eq!(cell.intersect(&cover), Some(cover));
                assert!(cell.right() <= (width - m.margin) as i32);
                assert!(cell.bottom() <= (top + available) as i32);
                assert!(cover.bottom() + (grid.gap + 2 * grid.line) as i32 <= cell.bottom());
            }
            for old in 1..=12 {
                let next = grid.capacity();
                let start = anchored_page(7, old, next) * next;
                assert!((start..start + next).contains(&(7 * old)));
            }
        }
    }
}
