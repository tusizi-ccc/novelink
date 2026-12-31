//! KinNovel 的书架/发现页面结构与组件，数据源替换为本地书架及 AutoNovel。
use super::{book::BookPage, settings::SettingsPage, *};
use crate::{
    api::ListQuery,
    model::{NovelOutline, Page as ApiPage},
    repository::Loaded,
    store::ShelfEntry,
    Novelink,
};
use kn_platform::{GestureKind, InputEvent};
use kn_render::{Bitmap, Rect};
use kn_ui::{
    keyboard::{EditorEvent, TextEditor},
    widgets::{self, Ink},
    Cx, Page, PageId, Transition,
};
use std::any::Any;

mod input;
mod merged;
mod view;

struct ListResult(u64, Result<Loaded<ApiPage<NovelOutline>>, String>);
struct FoldersResult(u64, Result<Vec<serde_json::Value>, String>);
struct FavoredItemsResult(u64, Result<(Vec<FavoredBook>, usize), String>);
struct FolderMutation(Result<(), String>);
struct ExportResult(Result<String, String>);
struct ShelfResult(u64, Result<Vec<ShelfEntry>, String>);
struct ClearResult(Result<(), String>);
struct CachedEpubsResult(Vec<crate::epub::CachedEpub>);
struct DeleteEpubResult(Result<(), String>);
struct CoverResult(String, Result<Bitmap, String>, bool);
struct ArtResult(
    String,
    crate::covers::Metadata,
    Result<Bitmap, String>,
    bool,
);

#[derive(Clone)]
pub(super) struct FavoredBook {
    pub(super) key: crate::model::NovelKey,
    pub(super) title: String,
    info: bibliography::Info,
    folder: Option<String>,
    pub(super) badge: String,
    pub(super) cover: String,
    pub(super) wenku_id: Option<String>,
    local_only: bool,
    local_read: Option<(crate::model::NovelKey, String)>,
}

#[derive(Clone)]
pub(super) enum PendingFolderAction {
    Create,
    Rename,
    MoveBook { book: FavoredBook },
    RemoveBook { path: String },
    DeleteLocalEpub(crate::model::NovelKey),
}
fn art(
    art: &mut crate::cover_cache::Cache<Option<(crate::covers::Metadata, Bitmap)>>,
    cx: &mut Cx<Novelink>,
    key: &crate::model::NovelKey,
    size: (u32, u32),
) -> String {
    let tag = format!("{}:{}x{}", key.cache_id(), size.0, size.1);
    if !art.contains_key(&tag) {
        art.insert(tag.clone(), None);
        let key = key.clone();
        let id = tag.clone();
        crate::covers::spawn(cx, key, size, move |meta, image| {
            let failed = image.is_err();
            ArtResult(
                id,
                meta,
                image.or_else(|_| crate::covers::fallback(size)),
                failed,
            )
        });
    }
    tag
}
pub struct LibraryPage {
    discover: bool,
    local: bool,
    history: bool,
    shelf_source: u8,
    folders: Vec<serde_json::Value>,
    active_folder: String,
    favored_sort: &'static str,
    combined: bool,
    favored_items: Vec<FavoredBook>,
    folder_view: bool,
    query: ListQuery,
    books: Vec<NovelOutline>,
    shelf: Vec<ShelfEntry>,
    cached_epubs: Vec<crate::epub::CachedEpub>,
    pages: usize,
    page: usize,
    rows: usize,
    // 系统键盘异步收起，提交或返回时 cx.height 可能仍是被键盘压缩后的高度。
    list_height: u32,
    loading: bool,
    notice: String,
    generation: u64,
    editor: TextEditor,
    editing: bool,
    searching: bool,
    return_on_close: bool,
    picker: Option<(usize, choice::Choice)>,
    // Freeze the complete mutation path when selecting a folder, including Web/Wenku.
    managing_folder: Option<(String, String)>,
    renaming_folder: bool,
    creating_folder: bool,
    pending_action: Option<PendingFolderAction>,
    folder_pick_ids: Vec<(String, String)>,
    art: crate::cover_cache::Cache<Option<(crate::covers::Metadata, Bitmap)>>,
    credits: bibliography::Visible,
    covers: crate::cover_cache::Cache<Option<Bitmap>>,
}
impl LibraryPage {
    pub fn local_books() -> Self {
        Self {
            local: true,
            ..Self::new(false)
        }
    }
    pub fn shelf() -> Self {
        Self::new(false)
    }
    pub fn history() -> Self {
        let mut p = Self::new(false);
        p.history = true;
        p
    }
    pub fn search(query: String) -> Self {
        let mut page = Self::new(true);
        page.query.query = query;
        page.searching = true;
        page.return_on_close = true;
        page
    }
    pub fn discover() -> Self {
        Self::new(true)
    }
    fn new(discover: bool) -> Self {
        Self {
            discover,
            local: false,
            history: false,
            shelf_source: 1,
            folders: vec![],
            active_folder: "all".into(),
            favored_sort: "update",
            combined: false,
            favored_items: vec![],
            folder_view: false,
            query: ListQuery::default(),
            books: vec![],
            shelf: vec![],
            cached_epubs: vec![],
            pages: 1,
            page: 0,
            rows: 6,
            list_height: 0,
            loading: false,
            notice: String::new(),
            generation: 0,
            editor: TextEditor::new(1000, ""),
            editing: false,
            searching: false,
            return_on_close: false,
            picker: None,
            managing_folder: None,
            renaming_folder: false,
            creating_folder: false,
            pending_action: None,
            folder_pick_ids: vec![],
            art: Default::default(),
            credits: Default::default(),
            covers: Default::default(),
        }
    }
    fn folder_id<'a>(&'a self, book: &'a FavoredBook, info: &'a bibliography::Info) -> Option<&'a str> {
        if book.local_only { return None; }
        book.folder.as_deref()
            .or_else(|| (self.active_folder != "all").then_some(self.active_folder.as_str()))
            .or(info.folder.as_deref())
            .or_else(|| if self.folders.len() == 1 { self.folders[0]["id"].as_str() } else { None })
    }

    fn source_line(&self,book:&FavoredBook,info:&bibliography::Info)->String{
        let origin=if book.wenku_id.is_some(){info.imprint()}else{book.key.provider_id.as_str()};
        if book.local_only{return origin.to_owned()}
        let id=self.folder_id(book,info);
        let title=id.and_then(|id|self.folders.iter().find(|v|v["id"].as_str()==Some(id)))
            .and_then(|v|v["title"].as_str()).filter(|s|!s.is_empty())
            .unwrap_or(if id==Some("default"){"默认收藏夹"}else{"未知"});
        format!("{origin}  收藏夹：{title}")
    }
    fn book_offset(&self) -> usize { if self.combined { self.page * self.rows } else { 0 } }
    fn shelf_rows(&self, cx: &Cx<Novelink>, has_progress: bool) -> usize {
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let mut top = m.header_h() + gap;
        if !self.discover && !self.history && !self.local && has_progress {
            top += (m.touch as f32 * 2.15) as u32 + gap;
        }
        if !self.discover && !self.history && !self.local {
            top += m.touch + gap;
            if cx.app.repo.api.signed_in() {
                top += (m.touch as f32 * 0.92) as u32 + gap;
            }
        }
        let bottom = if self.local || self.return_on_close { 0 } else { m.tab_bar_h() };
        (cx.height.saturating_sub(top + m.pager_h() + bottom) / m.row_h_cover()).max(1) as usize
    }
    pub(super) fn active_folder_title(&self) -> String {
        if self.active_folder == "all" {
            return "全部收藏".into();
        }
        self.folders
            .iter()
            .find(|f| f["id"].as_str() == Some(self.active_folder.as_str()))
            .and_then(|f| f["title"].as_str())
            .unwrap_or("收藏夹")
            .to_owned()
    }
    pub(super) fn active_tip(&self) -> Option<(&'static tips::Tip, bool)> {
        if !self.editing && !self.discover && !self.history && !self.local {
            Some((&tips::SHELF, self.picker.is_none() && !self.loading))
        } else {
            None
        }
    }
    fn discover_rows(&self, cx: &Cx<Novelink>) -> usize {
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let controls = if self.searching {
            gap + m.touch + gap / 2 + m.option_h() + gap
        } else {
            m.discover_controls_h()
        };
        let bottom = if !self.return_on_close { m.tab_bar_h() } else { 0 };
        let reserved = m.header_h() + controls + m.pager_h() + bottom;
        (self.list_height.saturating_sub(reserved) / m.row_h_cover()).max(1) as usize
    }

    fn load(&mut self, cx: &mut Cx<Novelink>, refresh: bool) {
        if self.discover {
            self.rows = self.discover_rows(cx);
        }
        self.loading = true;

        self.notice = "加载中…".into();
        self.generation += 1;
        self.credits.clear();
        let mut repo = cx.app.repo.clone();
        if !self.discover && self.shelf_source == 2 {
            repo.api = repo.api.account_snapshot();
        }
        if self.discover {
            self.query.page = self.page;
            self.query.page_size = self.rows;
            let query = self.query.clone();
            let generation = self.generation;
            crate::repository::read_cache_then_refresh(
                cx,
                repo,
                !refresh,
                move |r, force| r.list(&query, force),
                move |r| ListResult(generation, r),
            );
        } else if self.local {
            let store = repo.store.clone();
            cx.spawn_local(move || CachedEpubsResult(crate::epub::list_cached(&store)));
        } else {
            let generation = self.generation;
            if self.history || !repo.api.signed_in() {
                let store = repo.store.clone();
                cx.spawn_local(move || ShelfResult(generation, store.shelf()));
            }
            if !self.history && !self.local {
                self.combined = false;
                self.favored_items.clear();
                if !repo.api.signed_in() && self.shelf_source == 2 {
                    self.folders.clear();
                    self.folder_view = false;
                    let store = repo.store.clone();
                    cx.spawn_local(move || {
                        let files = volumes::local(&store, "");
                        merged::Combined(generation, merged::merge(&files, vec![]))
                    });
                    return;
                }
                if !repo.api.signed_in() {
                    self.folders.clear();
                    self.favored_items.clear();
                    self.loading = false;
                    self.pages = 1;
                    self.page = 0;
                    self.notice = "登录后查看云端收藏夹".into();
                    cx.request_redraw();
                    return;
                }
                let rows_with_progress = self.shelf_rows(cx, true);
                let rows_without_progress = self.shelf_rows(cx, false);
                let source = self.shelf_source;
                let folder = self.active_folder.clone();
                let sort = self.favored_sort;
                let page = self.page;
                let poster = cx.page_poster();
                let spawner = cx.spawner();
                let parse_favored = |v: &serde_json::Value, is_wenku: bool, repo: &crate::repository::Repository| -> Result<(Vec<FavoredBook>, usize), String> {
                    let pages = v["pageNumber"].as_u64().unwrap_or(1).max(1) as usize;
                    let mut out = vec![];
                    for b in v["items"].as_array().ok_or("收藏列表响应格式无效")? {
                        let title = ["titleZh", "titleJp", "title"]
                            .iter()
                            .filter_map(|k| b[*k].as_str())
                            .find(|s| !s.is_empty())
                            .unwrap_or("")
                            .to_owned();
                        let wenku_id = is_wenku.then(|| b["id"].as_str().unwrap_or_default().to_owned());
                        let key = crate::model::NovelKey {
                            provider_id: if is_wenku { "wenku".into() } else { b["providerId"].as_str().unwrap_or_default().into() },
                            novel_id: wenku_id.clone().unwrap_or_else(|| b["novelId"].as_str().unwrap_or_default().into()),
                        };
                        let info = bibliography::Info::from(b);
                        let cover = b["cover"].as_str().filter(|v| !v.is_empty()).unwrap_or(crate::covers::DEFAULT_URL).to_owned();
                        if is_wenku {
                            crate::covers::remember(repo,&key,info.author.clone(),cover.clone());
                        }
                        out.push(FavoredBook {
                            local_only: false, local_read: None, key, title, info, cover, wenku_id,
                            folder: b["favored"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
                            badge: if is_wenku { "收藏".into() } else { crate::formatting::book_badge(b) },
                        });
                    }
                    Ok((out, pages))
                };
                cx.spawn_local_droppable(move || {
                    // Resolve the card height before choosing a server page size. Otherwise
                    // the first request can load more books than the View can show.
                    let shelf = repo.store.shelf();
                    let size = if shelf.as_ref().is_ok_and(|s| s.iter().any(|b| b.progress.is_some())) {
                        rows_with_progress
                    } else {
                        rows_without_progress
                    };
                    poster.post(ShelfResult(generation, shelf));
                    let cache = ("folders", repo.api.username());
                    let value: Option<serde_json::Value> = repo.store.read_cache("cloud", &cache);
                    if let Some(folders) = value.as_ref().and_then(|v| {
                        v[if source == 2 {
                            "favoredWenku"
                        } else {
                            "favoredWeb"
                        }]
                        .as_array()
                    }) {
                        poster.post(FoldersResult(generation, Ok(folders.clone())));
                    } else if repo.offline {
                        poster.post(FoldersResult(generation, Err("没有收藏夹缓存".into())));
                    }

                    let local = if source == 2 && folder == "all" {
                        volumes::local(&repo.store, &repo.api.username())
                    } else { vec![] };
                    let has_snapshot = source == 2 && folder == "all" && repo.offline
                        && merged::snapshot(&repo,sort,true).is_ok();
                    if !local.is_empty() || has_snapshot {
                        let cached = merged::snapshot(&repo, sort, true)
                            .and_then(|v| parse_favored(&v, true, &repo)).ok();
                        let rows = merged::merge(&local, cached.map_or_else(Vec::new, |v|v.0));
                        poster.post(merged::Combined(generation, rows));
                        if repo.offline { return; }
                        if let Some(spawner) = spawner {
                            spawner.spawn_on(kn_ui::Lane::Net, true, move || {
                                if let Ok(folders) = repo.api.get::<serde_json::Value>("user/favored") {
                                    let _ = repo.store.write_cache("cloud", &("folders", repo.api.username()), &folders);
                                    if let Some(items) = folders["favoredWenku"].as_array() {
                                        poster.post(FoldersResult(generation, Ok(items.clone())));
                                    }
                                }
                                if let Ok((books,_)) = merged::snapshot(&repo, sort, false)
                                    .and_then(|v| parse_favored(&v, true, &repo)) {
                                    poster.post(merged::Combined(generation, merged::merge(&local, books)));
                                }
                            });
                        }
                        return;
                    }
                    let fav_path = if source == 2 {
                        format!(
                            "user/favored-wenku/{}?page={page}&pageSize={size}&sort={sort}",
                            crate::api::encode(&folder)
                        )
                    } else {
                        format!(
                            "user/favored-web/{}?page={page}&pageSize={size}&sort={sort}&level=0&provider={}",
                            crate::api::encode(&folder),
                            crate::api::encode(crate::api::DEFAULT_PROVIDERS)
                        )
                    };
                    let fav_cache = (&fav_path, repo.api.username());
                    let mut cached_fav_ok = false;
                    if repo.offline || !refresh {
                        if let Some(v) = repo.store.read_cache::<serde_json::Value>("cloud", &fav_cache) {
                            if let Ok(parsed) = parse_favored(&v, source == 2, &repo) {
                                cached_fav_ok = true;
                                poster.post(FavoredItemsResult(generation, Ok(parsed)));
                            }
                        }
                    }
                    if repo.offline {
                        if !cached_fav_ok {
                            poster.post(FavoredItemsResult(generation, Err("离线状态，没有缓存此收藏列表".into())));
                        }
                        return;
                    }
                    let repo_net = repo.clone();
                    let work = move || {
                        let folders_res = (|| {
                            let cache = ("folders", repo_net.api.username());
                            let v: serde_json::Value = repo_net.api.get("user/favored")?;
                            repo_net.store.write_cache("cloud", &cache, &v)?;
                            v[if source == 2 {
                                "favoredWenku"
                            } else {
                                "favoredWeb"
                            }]
                            .as_array()
                            .cloned()
                            .ok_or_else(|| "收藏夹格式无效".into())
                        })();
                        poster.post(FoldersResult(generation, folders_res));
                        let items_res = (|| {
                            let v: serde_json::Value = repo_net.api.get(&fav_path)?;
                            repo_net.store.write_cache("cloud", &(&fav_path, repo_net.api.username()), &v)?;
                            parse_favored(&v, source == 2, &repo_net)
                        })();
                        FavoredItemsResult(generation, items_res)
                    };
                    if let Some(spawner) = spawner {
                        spawner.spawn_on(kn_ui::Lane::Net, true, work);
                    }
                });
            }
        }
        cx.request_redraw();
    }
}
impl Page<Novelink> for LibraryPage {
    fn ready(&self) -> bool {
        !self.loading
            || !self.books.is_empty()
            || !self.folders.is_empty()
            || !self.shelf.is_empty()
            || !self.cached_epubs.is_empty()
    }
    fn id(&self) -> PageId {
        PageId(if self.discover {
            if self.searching || self.return_on_close {
                111
            } else {
                11
            }
        } else if self.history {
            15
        } else if self.local {
            16
        } else {
            10
        })
    }
    fn enter(&mut self, cx: &mut Cx<Novelink>, _returning: bool) {
        self.list_height = cx.height;
        let m = cx.app.metrics;
        let gap = m.section_gap();
        if !_returning && !self.local && !self.discover && !self.history {
            self.shelf_source = 1;
            self.active_folder = "all".into();
            self.folder_view = false;
        }
        if let Some(q) = cx.app.discover_query.take() {
            self.query = q;
            self.page = 0;
        }
        self.rows = ((cx.height.saturating_sub(
            m.header_h()
                + gap * 3
                + m.touch * 2
                + m.tab_bar_h()
                + m.pager_h()
                + if !self.discover && !self.history && !self.local {
                    (m.touch as f32 * 2.15) as u32 + gap
                } else {
                    0
                },
        )) / m.row_h_cover())
        .max(1) as usize;
        self.load(cx, false);
    }
    fn on_resize(&mut self, cx: &mut Cx<Novelink>) {
        if self.editing || !self.discover {
            return;
        }
        self.list_height = cx.height;
        let rows = self.discover_rows(cx);
        if rows != self.rows {
            self.page = self.page.saturating_mul(self.rows) / rows;
            self.load(cx, false);
        }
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
        if self.credits.handle(cx,msg.as_ref()) { return; }
        let msg = match msg.downcast::<ArtResult>() {
            Ok(result) => {
                let ArtResult(key, meta, result, failed) = *result;
                if self.art.contains_key(&key) {
                    let value = result.ok().map(|image| (meta, image));
                    self.art.finish(key, value, failed);
                }
                cx.request_redraw();
                return;
            }
            Err(msg) => msg,
        };
        let msg = match msg.downcast::<ClearResult>() {
            Ok(r) => {
                self.loading = false;
                match r.0 {
                    Ok(()) => self.load(cx, false),
                    Err(e) => self.notice = e,
                };
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<CachedEpubsResult>() {
            Ok(r) => {
                self.loading = false;
                self.cached_epubs = r.0;
                self.pages = self.cached_epubs.len().div_ceil(self.rows).max(1);
                self.page = self.page.min(self.pages - 1);
                self.notice = if self.cached_epubs.is_empty() {
                    "暂无已缓存的 EPUB 书籍".into()
                } else {
                    String::new()
                };
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<DeleteEpubResult>() {
            Ok(r) => {
                self.loading = false;
                match r.0 {
                    Ok(()) => {
                        cx.toast("已删除本地 EPUB");
                        self.load(cx, false);
                    }
                    Err(e) => {
                        self.notice = e;
                        cx.request_redraw();
                    }
                }
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<FolderMutation>() {
            Ok(r) => {
                self.loading = false;
                match r.0 {
                    Ok(()) => {
                        cx.toast("操作已完成");
                        self.load(cx, true);
                    }
                    Err(e) => {
                        self.notice = e;
                        cx.request_redraw();
                    }
                }
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<ExportResult>() {
            Ok(r) => {
                self.loading = false;
                match r.0 {
                    Ok(name) => cx.toast(&format!("已导出：exports/{name}")),
                    Err(e) => self.notice = e,
                }
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<ListResult>() {
            Ok(result) => {
                if result.0 != self.generation {
                    return;
                }
                self.loading = false;
                match result.1 {
                    Ok(loaded) => {
                        self.books = loaded
                            .value
                            .items
                            .into_iter()
                            .filter(|b| {
                                (!cx.app.config.ignore_japanese
                                    || b.youdao + b.baidu + b.gpt + b.sakura > 0)
                                    && (!cx.app.config.ignore_ai
                                        || b.youdao + b.baidu > 0
                                        || b.gpt + b.sakura == 0)
                            })
                            .collect();
                        self.pages = loaded.value.page_number.max(1);
                        self.notice = loaded.notice.unwrap_or_else(|| {
                            if self.books.is_empty() {
                                "没有找到小说".into()
                            } else {
                                self.query.query.clone()
                            }
                        });
                    }
                    Err(e) => {
                        self.books.clear();
                        self.notice = e;
                    }
                }
                cx.request_redraw();
                return;
            }
            Err(msg) => msg,
        };
        let msg = match msg.downcast::<FoldersResult>() {
            Ok(r) => {
                if r.0 != self.generation {
                    return;
                }
                match r.1 {
                    Ok(folders) => {
                        self.folders = folders;
                        if self.active_folder != "all"
                            && !self
                                .folders
                                .iter()
                                .any(|f| f["id"].as_str() == Some(self.active_folder.as_str()))
                        {
                            self.active_folder = "all".into();
                        }
                        if self.folder_view {
                            self.loading = false;
                            self.pages = self.folders.len().div_ceil(self.rows).max(1);
                            self.page = self.page.min(self.pages - 1);
                            self.notice = if self.folders.is_empty() {
                                "暂无收藏夹".into()
                            } else {
                                String::new()
                            };
                        }
                    }
                    Err(e) => {
                        if self.folder_view {
                            self.loading = false;
                            self.notice = e;
                        }
                    }
                }
                cx.request_redraw();
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<merged::Combined>() {
            Ok(result) => {
                if result.0 == self.generation && !self.folder_view {
                    self.loading = false;
                    self.combined = true;
                    self.favored_items = result.1;
                    self.notice.clear();
                    self.pages = self.favored_items.len().div_ceil(self.rows.max(1)).max(1);
                    self.page = self.page.min(self.pages - 1);
                    cx.request_redraw();
                }
                return;
            }
            Err(m) => m,
        };
        let msg = match msg.downcast::<FavoredItemsResult>() {
            Ok(r) => {
                if r.0 != self.generation {
                    return;
                }
                self.loading = false;
                match r.1 {
                    Ok((items, pages)) => {
                        self.favored_items = items;
                        self.pages = pages.max(1);
                        self.page = self.page.min(self.pages - 1);
                        self.folder_view = false;
                        self.notice = if self.favored_items.is_empty() {
                            "该收藏夹暂无书籍".into()
                        } else {
                            String::new()
                        };
                    }
                    Err(e) => {
                        if !self.folders.is_empty() && cx.app.repo.offline {
                            self.folder_view = true;
                            self.pages = self.folders.len().div_ceil(self.rows).max(1);
                            self.page = self.page.min(self.pages - 1);
                            self.notice.clear();
                        } else {
                            self.favored_items.clear();
                            self.notice = e;
                        }
                    }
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
        if let Ok(result) = msg.downcast::<ShelfResult>() {
            if result.0 != self.generation {
                return;
            }
            if self.local || self.history {
                self.loading = false;
            }
            match result.1 {
                Ok(entries) => {
                    self.shelf = if self.history {
                        entries
                            .into_iter()
                            .filter(|b| b.progress.is_some())
                            .collect()
                    } else {
                        entries
                    };
                    if self.history {
                        self.pages = self.shelf.len().div_ceil(self.rows).max(1);
                        self.page = self.page.min(self.pages - 1);
                        self.notice = if self.shelf.is_empty() {
                            "书架为空，请到发现页选书".into()
                        } else {
                            String::new()
                        };
                    }
                }
                Err(e) => self.notice = e,
            }
            cx.request_redraw();
        }
    }
}
