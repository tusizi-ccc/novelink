//! Only the unfiltered Wenku shelf includes uncollected downloads.
//! Keep one row per novel, and never infer membership from just one cloud page.
use super::*;
use crate::repository::Repository;
use serde_json::{json, Value};

pub(super) struct Combined(pub u64, pub Vec<FavoredBook>);

pub(super) fn merge(files: &[volumes::Local], mut books: Vec<FavoredBook>) -> Vec<FavoredBook> {
    let mut seen = std::collections::HashSet::new();
    books.retain(|b| seen.insert(b.key.clone()));
    let indices = books
        .iter()
        .enumerate()
        .map(|(i, b)| (b.key.clone(), i))
        .collect::<std::collections::HashMap<_, _>>();
    let mut local = vec![];
    for file in files {
        let key = crate::model::NovelKey {
            provider_id: "wenku".into(),
            novel_id: file.id.clone(),
        };
        if let Some(&i) = indices.get(&key) {
            books[i].info.fill(&file.info);
            // Files are sorted by last read time, then download time.
            books[i].local_read.get_or_insert_with(|| (file.key.clone(), file.chapter.clone()));
            continue;
        }
        if !seen.insert(key.clone()) {
            continue;
        }
        local.push(FavoredBook {
            key,
            title: file.title.clone(),
            info: file.info.clone(),
            folder: None,
            badge: "本地".into(),
            cover: file.cover.clone(),
            wenku_id: Some(file.id.clone()),
            local_only: true,
            local_read: Some((file.key.clone(), file.chapter.clone())),
        });
    }
    local.extend(books);
    local
}

// A complete account-scoped snapshot supports merging even when the screen
// size or the visible page changes. Never replace it with a partial response.
pub(super) fn snapshot(repo: &Repository, sort: &str, cached: bool) -> Result<Value, String> {
    let key = ("wenku-all-v1", repo.api.username(), sort);
    if cached {
        return repo
            .store
            .read_cache("cloud", &key)
            .ok_or("未缓存收藏".into());
    }
    let mut items = vec![];
    for page in 0..200 {
        let path = format!("user/favored-wenku/all?page={page}&pageSize=30&sort={sort}");
        let v: Value = repo.api.get(&path)?;
        let entries = v["items"].as_array().ok_or("文库收藏格式错误")?;
        items.extend_from_slice(entries);
        if page + 1 >= v["pageNumber"].as_u64().unwrap_or(1) {
            let data = json!({"items":items,"pageNumber":1});
            repo.store.write_cache("cloud", &key, &data)?;
            return Ok(data);
        }
    }
    Err("收藏过多，未更新本地索引".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NovelKey;
    #[test]
    fn collection_title_and_local_volume_membership() {
        let mut shelf = LibraryPage::shelf();
        shelf.folders = vec![json!({"id":"x","title":"123"})];
        let mut book = FavoredBook {
            key: NovelKey {
                provider_id: "pixiv".into(),
                novel_id: "1".into(),
            },
            title: "test".into(),
            info: Default::default(),
            folder: Some("x".into()),
            badge: "收藏".into(),
            cover: String::new(),
            wenku_id: None,
            local_only: false,
            local_read: None,
        };
        assert_eq!(shelf.source_line(&book, &book.info), "pixiv  收藏夹：123");
        book.key.provider_id = "wenku".into();
        book.wenku_id = Some("1".into());
        // Unlike Web, a Wenku list item may have no favored field.
        book.folder = None;
        shelf
            .folders
            .push(json!({"id":"default","title":"默认收藏夹"}));
        let detail = bibliography::Info::from(&json!({"publisher":"KADOKAWA","favored":"x"}));
        assert_eq!(shelf.source_line(&book, &detail), "KADOKAWA  收藏夹：123");
        shelf.active_folder = "default".into();
        assert_eq!(
            shelf.source_line(&book, &detail),
            "KADOKAWA  收藏夹：默认收藏夹"
        );
        shelf.active_folder = "all".into();
        book.folder = Some("x".into());
        let files = [volumes::Local::fixture(
            book.key.clone(),
            bibliography::Info::from(&json!({"publisher":"KADOKAWA","authors":["A"]})),
        )];
        let local = merge(&files, vec![]);
        assert_eq!(local[0].badge, "本地");
        assert!(local[0].local_only);
        assert!(local[0].local_read.is_some());
        assert_eq!(shelf.source_line(&local[0], &local[0].info), "KADOKAWA");
        let both = merge(&files, vec![book]);
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].badge, "收藏");
        assert!(!both[0].local_only);
        assert_eq!(both[0].local_read, local[0].local_read);
        assert_eq!(
            shelf.source_line(&both[0], &both[0].info),
            "KADOKAWA  收藏夹：123"
        );
        assert_eq!(both[0].info.byline(), "A");
    }
}
