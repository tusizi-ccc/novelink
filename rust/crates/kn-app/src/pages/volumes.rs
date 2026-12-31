//! Per-book downloads. A volume may have several local translation variants.
use super::*;
use crate::{epub, model::NovelKey, store::Store};
use cloud::DownloadStage;
use kn_ui::{Page, PageId, Transition};
use serde_json::Value;
use std::any::Any;

pub(super) fn advance(last: &mut u8, stage: DownloadStage, mut update: impl FnMut(u8)) {
    let step = match stage {
        DownloadStage::Downloading {
            received,
            total: Some(t),
        } if t > 0 => (received.saturating_mul(5) / t).min(4) as u8,
        DownloadStage::Downloading { .. } => 0,
        DownloadStage::Parsing => 5,
    };
    if step > *last {
        *last = step;
        update(step);
    }
}

pub(super) fn download_message(step: u8) -> &'static str {
    if step == 5 {
        "下载完成，正在解析…"
    } else {
        "正在下载 EPUB…"
    }
}
pub(super) fn cells(cx: &Cx<Novelink>, f: &mut Bitmap, y: u32, h: u32, step: u8) {
    let size = h
        .saturating_sub(3)
        .clamp(8, cx.app.metrics.touch.max(24) / 3);
    let gap = (size / 2).max(4);
    let left = cx.width.saturating_sub(5 * size + 4 * gap) / 2;
    for i in 0..5 {
        let rect = Rect::new(
            (left + i * (size + gap)) as i32,
            (y + h.saturating_sub(size) / 2) as i32,
            size,
            size,
        );
        let ink = cx.theme.foreground;
        f.rounded_rect(
            rect,
            1,
            Some(if i < u32::from(step) {
                ink
            } else {
                cx.theme.background
            }),
            Some(ink),
            2,
        );
    }
}

pub(super) fn volume_title(cx: &mut Cx<Novelink>, input: &str, meta: &str) -> String {
    let mut title = input
        .strip_suffix(".epub")
        .or_else(|| input.strip_suffix(".EPUB"))
        .unwrap_or(input);
    if let Some((name, credits)) = title.rsplit_once(" - ") {
        if credits.contains(" & ") && !name.is_empty() {
            title = name;
        }
    }
    let m = cx.app.metrics;
    let ink = Ink {
        fonts: cx.fonts,
        glyphs: cx.glyphs,
        chain: &cx.app.ui_fonts,
    };
    let extra = if meta.is_empty() {
        0.0
    } else {
        ink.width(meta, m.small).ceil() + (m.margin / 2) as f32
    };
    let width = cx.width.saturating_sub(2 * m.margin) as f32 - extra;
    if ink.width(title, m.body) <= width {
        return title.to_owned();
    }
    let mut tail = "";
    for (start, _) in title.char_indices().rev().take(14) {
        let suffix = &title[start..];
        if ink.width(suffix, m.body) > width * 0.40 {
            break;
        }
        tail = suffix;
    }
    let prefix = ink.fit(
        title,
        m.body,
        (width - ink.width(tail, m.body) - 2.0).max(0.0),
    );
    format!("{prefix}{tail}")
}

#[derive(Clone)]
pub(super) struct Local {
    pub id: String,
    pub title: String,
    pub info: bibliography::Info,
    pub cover: String,
    pub key: NovelKey,
    pub chapter: String,
    pub(super) volume: String,
    human: bool,
    pub(super) variant: String,
}

#[cfg(test)]
impl Local {
    pub(super) fn fixture(key: NovelKey, info: bibliography::Info) -> Self {
        Self {
            id: key.novel_id.clone(), key, info,
            title: "test".into(), cover: String::new(), chapter: "v1".into(),
            volume: "1".into(), human: true, variant: String::new(),
        }
    }
}

pub(super) fn local(store: &Store, user: &str) -> Vec<Local> {
    let mut details = std::collections::HashMap::<String, Value>::new();
    epub::list_cached(store)
        .into_iter()
        .filter_map(|b| {
            let src = store.read_cache::<Value>("epub-source", &b.key)?;
            let id = src["novel"].as_str()?.to_owned();
            let volume = src["volume"].as_str()?.to_owned();
            if id.is_empty() || volume.is_empty() {
                return None;
            }
            let info = details.entry(id.clone()).or_insert_with(|| {
                store
                    .read_cache(
                        "cloud",
                        &(format!("wenku/{}", crate::api::encode(&id)), user),
                    )
                    .unwrap_or(Value::Null)
            });
            let title = ["titleZh", "titleJp", "title"]
                .iter()
                .filter_map(|k| info[*k].as_str())
                .find(|s| !s.is_empty())
                .unwrap_or(&b.title)
                .to_owned();
            let cover = info["cover"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(crate::covers::DEFAULT_URL)
                .to_owned();
            let human = src["human"].as_bool().unwrap_or(true);
            let variant = if human {
                "中文".to_owned()
            } else {
                format!(
                    "日文 · {} · {}",
                    match src["translation"].as_str().unwrap_or("auto") {
                        "auto" => "自动",
                        "youdao" => "有道",
                        "baidu" => "百度",
                        "sakura" => "Sakura",
                        "gpt" => "GPT",
                        other => other,
                    },
                    match (src["original"].as_bool(), src["translated"].as_bool()) {
                        (Some(true), Some(true)) => "双语",
                        (Some(true), _) => "原文",
                        _ => "译文",
                    }
                )
            };
            let mut credits=bibliography::Info::from(info);
            if credits.author.is_empty(){credits.author=b.authors;}
            Some(Local {
                info:credits,
                id,
                title,
                cover,
                key: b.key,
                volume,
                human,
                variant,
                chapter: b.progress.map_or_else(|| "0".into(), |p| p.chapter_id),
            })
        })
        .collect()
}

#[derive(Clone)]
struct Volume {
    name: String,
    human: bool,
    files: Vec<Local>,
}
fn catalog(info: &Value, files: Vec<Local>) -> Vec<Volume> {
    let mut rows = Vec::new();
    let mut index = std::collections::HashMap::new();
    let mut add = |name: &str, human: bool, file: Option<Local>| {
        if name.is_empty() {
            return;
        }
        let i = *index.entry((name.to_owned(), human)).or_insert_with(|| {
            rows.push(Volume {
                name: name.into(),
                human,
                files: vec![],
            });
            rows.len() - 1
        });
        if let Some(f) = file {
            rows[i].files.push(f)
        }
    };
    for v in info["volumeZh"].as_array().into_iter().flatten() {
        if let Some(n) = v.as_str() {
            add(n, true, None)
        }
    }
    for v in info["volumeJp"].as_array().into_iter().flatten() {
        if let Some(n) = v["volumeId"].as_str() {
            add(n, false, None)
        }
    }
    for file in files {
        add(&file.volume.clone(), file.human, Some(file))
    }
    rows
}
struct Loaded(Vec<Volume>, String);
struct Step(u8);
struct Done(Result<String, String>);
enum Prompt {
    Actions(Volume),
    Delete(Volume),
}
pub(super) struct Manager {
    id: String,
    local_only: bool,
    rows: Vec<Volume>,
    page: usize,
    size: usize,
    busy: bool,
    progress: Option<u8>,
    notice: String,
    prompt: Option<(Prompt, choice::Choice)>,
}
impl Manager {
    pub fn new(id: String, local_only: bool) -> Self {
        Self {
            id,
            local_only,
            rows: vec![],
            page: 0,
            size: 1,
            busy: false,
            progress: None,
            notice: String::new(),
            prompt: None,
        }
    }
    fn load(&mut self, cx: &mut Cx<Novelink>, message: String) {
        self.busy = true;
        let id = self.id.clone();
        let mut repo = cx.app.repo.clone();
        repo.api = repo.api.account_snapshot();
        let poster = cx.page_poster();
        let spawner = cx.spawner();
        cx.spawn_local(move || {
            let user = repo.api.username();
            let files = local(&repo.store, &user)
                .into_iter()
                .filter(|v| v.id == id)
                .collect::<Vec<_>>();
            let path = format!("wenku/{}", crate::api::encode(&id));
            let cache = (&path, &user);
            let cached = repo.store.read_cache::<Value>("cloud", &cache);
            if let Some(info) = cached {
                poster.post(Loaded(catalog(&info, files), message));
                return;
            }
            if !repo.offline {
                if let Some(s) = spawner {
                    s.spawn_on(kn_ui::Lane::Net, true, move || {
                        match repo.api.get::<Value>(&path) {
                            Ok(info) => {
                                let _ = repo.store.write_cache("cloud", &(&path, &user), &info);
                                Loaded(catalog(&info, files), message)
                            }
                            Err(_) => Loaded(
                                catalog(&Value::Null, files),
                                "目录加载失败，仅显示本地卷".into(),
                            ),
                        }
                    });
                    return;
                }
            }
            poster.post(Loaded(
                catalog(&Value::Null, files),
                "离线，仅显示本地卷".into(),
            ));
        });
    }
    fn download(&mut self, cx: &mut Cx<Novelink>, vol: Volume) {
        self.busy = true;
        self.progress = Some(0);
        let id = self.id.clone();
        let repo = cx.app.repo.clone();
        let config = cx.app.config.clone();
        let poster = cx.page_poster();
        cx.spawn(move || {
            let mut last = 0;
            Done(
                cloud::open_volume_with_progress(&repo, &config, &id, &vol.name, vol.human, |s| {
                    advance(&mut last, s, |step| {
                        poster.post(Step(step));
                    })
                })
                .map(|_| "下载完成".into()),
            )
        });
    }
    fn confirm(&mut self, v: Volume) {
        let last = self.local_only && self.rows.iter().filter(|r| !r.files.is_empty()).count() == 1;
        let title = if last {
            "删除后无本地文件，将从书架移除"
        } else {
            "删除本卷的本地文件？"
        };
        let button = if v.files.len() > 1 {
            format!("删除本卷全部 {} 份", v.files.len())
        } else {
            "删除本卷".into()
        };
        self.prompt = Some((
            Prompt::Delete(v),
            choice::Choice::new(title, ["取消".to_owned(), button], Some(0)),
        ));
    }
}
impl Page<Novelink> for Manager {
    fn id(&self) -> PageId {
        PageId(173)
    }
    fn enter(&mut self, cx: &mut Cx<Novelink>, _: bool) {
        self.load(cx, String::new())
    }
    fn render(&mut self, cx: &mut Cx<Novelink>, f: &mut Bitmap) {
        // Paint the list behind each dialog. Never snapshot the preceding menu.
        header(cx, f, "本地文件管理", true);
        let m = cx.app.metrics;
        let w = cx.width;
        let y = m.header_h() + m.section_gap();
        let count = self.rows.iter().filter(|r| !r.files.is_empty()).count();
        let text = if let Some(s) = self.progress {
            download_message(s).to_owned()
        } else if !self.notice.is_empty() {
            self.notice.clone()
        } else if self.busy {
            "正在读取目录…".into()
        } else {
            format!("本地 {} / {} 卷 · 点按卷名管理", count, self.rows.len())
        };
        label(
            cx,
            f,
            Rect::new(0, y as i32, w, m.touch * 2 / 3),
            &text,
            false,
        );
        if let Some(s) = self.progress {
            cells(cx, f, y + m.touch * 2 / 3, m.touch / 3, s)
        }
        let top = y + m.touch;
        let h = m.row_h();
        self.size = (cx.height.saturating_sub(top + m.pager_h()) / h).max(1) as usize;
        let pages = self.rows.len().div_ceil(self.size).max(1);
        self.page = self.page.min(pages - 1);
        for (i, v) in self
            .rows
            .iter()
            .skip(self.page * self.size)
            .take(self.size)
            .enumerate()
        {
            let name = &v.name;
            let state = if v.files.is_empty() {
                if v.human {
                    "中文 · 未下载".into()
                } else {
                    "日文 · 未下载".into()
                }
            } else if v.files.len() == 1 {
                format!("{} · 已下载", v.files[0].variant)
            } else {
                format!("已下载 · {} 个版本", v.files.len())
            };
            let r = Rect::new(0, (top + i as u32 * h) as i32, w, h);
            let action = if v.files.is_empty() {
                "下载"
            } else {
                "管理"
            };
            let title = volume_title(
                cx,
                &format!("{}  {}", self.page * self.size + i + 1, name),
                action,
            );
            row(cx, f, r, &title, &state, action, Some(200 + i as u32));
        }
        pager(cx, f, self.page, pages, 0);
        if let Some((_, picker)) = self.prompt.as_mut() {
            picker.render(cx, f);
        }
    }
    fn on_input(&mut self, cx: &mut Cx<Novelink>, e: &InputEvent) -> Transition<Novelink> {
        if let Some((_, picker)) = &mut self.prompt {
            let event = picker.input(cx, e);
            if matches!(event, choice::Event::Pending) {
                return Transition::None;
            }
            let (prompt, _) = self.prompt.take().unwrap();
            if let choice::Event::Selected(i) = event {
                match prompt {
                    Prompt::Actions(v) if i < v.files.len() => {
                        let b = &v.files[i];
                        return Transition::Push(Box::new(reader::ReaderPage::new(
                            b.key.clone(),
                            b.chapter.clone(),
                        )));
                    }
                    Prompt::Actions(v) if i == v.files.len() => self.confirm(v),
                    Prompt::Delete(v) if i == 1 => {
                        self.busy = true;
                        self.notice = "正在删除…".into();
                        let store = cx.app.repo.store.clone();
                        cx.spawn_local(move || {
                            Done(
                                v.files
                                    .iter()
                                    .try_for_each(|file| epub::delete_cached(&store, &file.key))
                                    .map(|_| "已删除本卷".into()),
                            )
                        });
                    }
                    _ => {}
                }
            }
            cx.request_redraw();
            return Transition::None;
        }
        match page_hit(cx, e) {
            Some(1) if !self.busy || (self.progress.is_none() && self.rows.is_empty()) => {
                return Transition::Back
            }
            _ if self.busy => {}
            Some(2) => self.page = self.page.saturating_sub(1),
            Some(3) => self.page += 1,
            Some(i) if i >= 200 => {
                if let Some(v) = self
                    .rows
                    .get(self.page * self.size + (i - 200) as usize)
                    .cloned()
                {
                    if v.files.is_empty() {
                        self.download(cx, v)
                    } else {
                        let mut options = v
                            .files
                            .iter()
                            .map(|b| format!("阅读 · {}", b.variant))
                            .collect::<Vec<_>>();
                        options.extend(["删除本卷".to_owned(), "取消".to_owned()]);
                        let picker = choice::Choice::new(&v.name, options, None);
                        self.prompt = Some((Prompt::Actions(v), picker));
                    }
                }
            }
            _ => return Transition::None,
        }
        cx.request_redraw();
        Transition::None
    }
    fn on_message(&mut self, cx: &mut Cx<Novelink>, msg: Box<dyn Any + Send>) {
        if let Some(s) = msg.downcast_ref::<Step>() {
            self.progress = Some(s.0)
        } else if let Some(d) = msg.downcast_ref::<Done>() {
            self.progress = None;
            let text = d.0.clone().unwrap_or_else(|e| e);
            self.load(cx, text);
        } else if let Ok(v) = msg.downcast::<Loaded>() {
            self.busy = false;
            self.rows = v.0;
            self.notice = v.1;
            if self.local_only
                && !self.rows.iter().any(|v| !v.files.is_empty())
                && self.notice == "已删除本卷"
            {
                self.notice = "无本地文件，已从书架移除".into();
            }
        }
        cx.request_redraw();
    }
}
#[test]
fn download_cells_only_advance_on_thresholds() {
    let mut last = 0;
    let mut steps = vec![];
    for received in [0, 1, 19, 20, 39, 40, 59, 60, 79, 80, 99, 100] {
        advance(
            &mut last,
            DownloadStage::Downloading {
                received,
                total: Some(100),
            },
            |v| steps.push(v),
        );
    }
    advance(&mut last, DownloadStage::Parsing, |v| steps.push(v));
    assert_eq!(steps, [1, 2, 3, 4, 5]);
}
