//! Only resolve missing fields for rows that are on screen. The site returns
//! short list records, so keep a small author/publisher cache separate from
//! the full novel. Wenku list responses omit membership, so refresh that
//! field for visible cloud favorites even when the author is already cached.
use crate::{api::encode, model::NovelKey, repository::Repository, Novelink};
use kn_ui::{Cx, Lane};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    any::Any,
    collections::HashMap,
    sync::{Arc, Weak},
};

#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Debug)]
pub(super) struct Info {
    pub publisher: String,
    pub author: String,
    #[serde(default)]
    pub folder: Option<String>,
}

impl Info {
    pub fn from(v: &Value) -> Self {
        let publisher = v["publisher"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                v["volumes"]
                    .as_array()?
                    .iter()
                    .rev()
                    .find_map(|vol| vol["publisher"].as_str().filter(|s| !s.trim().is_empty()))
            })
            .unwrap_or("")
            .trim()
            .to_owned();
        Self {
            publisher,
            folder: v["favored"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            author: crate::formatting::authors(v).join(" / "),
        }
    }
    fn missing(&self, key: &NovelKey) -> bool {
        self.author.is_empty() || (key.provider_id == "wenku" && self.publisher.is_empty())
    }
    pub fn fill(&mut self, other: &Self) {
        if self.author.is_empty() {
            self.author = other.author.clone()
        }
        if self.publisher.is_empty() {
            self.publisher = other.publisher.clone()
        }
    }
    fn cached(&mut self, repo: &Repository, key: &NovelKey) {
        let user = repo.api.username();
        if key.provider_id == "wenku" {
            let path = format!("wenku/{}", encode(&key.novel_id));
            if let Some(v) = repo.store.read_cache::<Value>("cloud", &(&path, &user)) {
                let detail = Self::from(&v);
                self.folder = detail.folder.clone();
                self.fill(&detail)
            }
        } else if let Some(v) = repo.store.read_cache::<Value>("novels", key) {
            self.fill(&Self::from(&v))
        }
        if let Some(info) = repo.store.read_cache::<Self>("listing-info", &(&user, key)) {
            if info.folder.is_some() {
                self.folder = info.folder.clone();
            }
            self.fill(&info)
        }
    }
    pub fn imprint(&self) -> &str {
        if self.publisher.is_empty() {
            "出版社未知"
        } else {
            &self.publisher
        }
    }
    pub fn byline(&self) -> &str {
        if self.author.is_empty() {
            "作者未知"
        } else {
            &self.author
        }
    }
}

struct Update(Weak<()>, Vec<(NovelKey, Info)>);
#[derive(Default)]
pub(super) struct Visible {
    current: Arc<()>,
    pending: Vec<(NovelKey, bool)>,
    data: HashMap<NovelKey, Info>,
}
impl Visible {
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn rows(&mut self, cx: &Cx<Novelink>, rows: Vec<(NovelKey, Info, bool)>) {
        let keys = rows
            .iter()
            .map(|(k, _, folder)| (k.clone(), *folder))
            .collect::<Vec<_>>();
        if self.pending == keys {
            return;
        }
        self.pending = keys;
        self.current = Arc::new(());
        let token = Arc::downgrade(&self.current);
        self.data.clear();
        let mut todo = vec![];
        for (key, info, folder) in rows {
            if (folder || info.missing(&key)) && !key.novel_id.is_empty() {
                todo.push((key, info, folder))
            }
        }
        if todo.is_empty() {
            return;
        }
        let mut repo = cx.app.repo.clone();
        repo.api = repo.api.account_snapshot();
        let poster = cx.page_poster();
        let Some(spawner) = cx.spawner() else { return };
        cx.spawn_local_droppable(move || {
            if token.upgrade().is_none() {
                return;
            }
            let mut missing = vec![];
            let mut cached = Vec::new();
            for (key, mut info, folder) in todo {
                info.cached(&repo, &key);
                if !repo.offline && (folder || info.missing(&key)) {
                    missing.push((key.clone(), info.clone()))
                }
                cached.push((key, info));
            }
            poster.post(Update(token.clone(), cached));
            if !missing.is_empty() {
                spawner.spawn_on(Lane::Net, true, move || {
                    for (key, mut info) in missing {
                        if token.upgrade().is_none() {
                            break;
                        }
                        let path = if key.provider_id == "wenku" {
                            format!("wenku/{}", encode(&key.novel_id))
                        } else {
                            format!(
                                "novel/{}/{}",
                                encode(&key.provider_id),
                                encode(&key.novel_id)
                            )
                        };
                        if let Ok(v) = repo.api.get::<Value>(&path) {
                            let detail = Info::from(&v);
                            info.folder = detail.folder.clone();
                            info.fill(&detail);
                            if info == Info::default() {
                                continue;
                            }
                            let _ = repo.store.write_cache(
                                "listing-info",
                                &(repo.api.username(), &key),
                                &info,
                            );
                            poster.post(Update(token.clone(), vec![(key, info)]));
                        }
                    }
                });
            }
        });
    }
    pub fn get(&self, key: &NovelKey, base: &Info) -> Info {
        let mut info = base.clone();
        if let Some(extra) = self.data.get(key) {
            info.folder = extra.folder.clone();
            info.fill(extra)
        }
        info
    }
    pub fn handle(&mut self, cx: &mut Cx<Novelink>, msg: &(dyn Any + Send)) -> bool {
        let Some(update) = msg.downcast_ref::<Update>() else {
            return false;
        };
        if update.0.ptr_eq(&Arc::downgrade(&self.current)) {
            self.data.extend(update.1.iter().cloned());
            cx.request_redraw();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn byline_accepts_both_formats_and_prefers_explicit_publisher() {
        let info = Info::from(&json!({
            "authors": [{"name":" A "}, "B", null, " "],
            "publisher":" KADOKAWA ",
            "volumes":[{"publisher":"Other"}]
        }));
        assert_eq!(info.byline(), "A / B");
        assert_eq!(info.imprint(), "KADOKAWA");
    }
    #[test]
    fn fill_missing_fields_only() {
        let mut info = Info::from(&json!({"authors":["A"]}));
        let mut key = NovelKey {
            provider_id: "pixiv".into(),
            novel_id: "3".into(),
        };
        assert!(!info.missing(&key));
        key.provider_id = "wenku".into();
        assert!(info.missing(&key));
        info.fill(&Info::from(
            &json!({"authors":["B"], "volumes":[{"publisher":"P"},{}]}),
        ));
        assert_eq!(info.byline(), "A");
        assert_eq!(info.imprint(), "P");
        assert!(!info.missing(&key));
    }
}
