use super::*;

impl LibraryPage {
    /// 搜索框 / 新建收藏夹 / 重命名收藏夹的提交（系统输入法的回车与输入框完成键共用）。
    fn submit_editor(&mut self, cx: &mut Cx<Novelink>) -> Transition<Novelink> {
        let text = self.editor.text();
        self.editing = false;
        self.editor.finish();
        if self.creating_folder {
            self.creating_folder = false;
            self.pending_action = None;
            if !text.trim().is_empty() {
                if cx.app.repo.offline {
                    self.notice = "离线模式不可修改云端数据".into();
                } else {
                    self.generation += 1;
                    self.loading = true;
                    let path = format!("user/favored-{}", self.folder_section());
                    let api = cx.app.repo.api.account_snapshot();
                    cx.spawn(move || {
                        FolderMutation(api.mutate(
                            "POST",
                            &path,
                            &serde_json::json!({ "title": text.trim() }),
                        ))
                    });
                }
            }
            cx.request_redraw();
        } else if self.renaming_folder {
            self.renaming_folder = false;
            self.pending_action = None;
            let folder = self.managing_folder.take();
            if !text.trim().is_empty() {
                if let Some((path, _)) = folder {
                    self.generation += 1;
                    self.loading = false;
                    if cx.app.repo.offline {
                        self.notice = "离线模式不可修改云端数据".into();
                    } else {
                        self.loading = true;
                        let api = cx.app.repo.api.account_snapshot();
                        cx.spawn(move || {
                            FolderMutation(api.mutate(
                                "PUT",
                                &path,
                                &serde_json::json!({ "title": text.trim() }),
                            ))
                        });
                    }
                }
            }
            cx.request_redraw();
        } else {
            self.query.query = text;
            self.page = 0;
            cx.app.repo.store.push_search_history(&self.query.query);
            self.load(cx, true);
        }
        Transition::None
    }

    fn folder_section(&self) -> &'static str {
        if self.shelf_source == 2 {
            "wenku"
        } else {
            "web"
        }
    }

    fn open_folder_actions(&mut self, id: String, title: String) {
        let section = self.folder_section();
        let path = format!("user/favored-{section}/{}", crate::api::encode(&id));
        self.managing_folder = Some((path.clone(), title.clone()));
        let mut options = vec!["重命名收藏夹".to_owned()];
        if id != "default" {
            options.push("删除收藏夹".to_owned());
        }
        options.push("取消".to_owned());
        self.pending_action = Some(PendingFolderAction::Rename);
        self.picker = Some((
            usize::MAX - 1,
            choice::Choice::new(&title, options, None),
        ));
    }

    pub(super) fn handle_input(
        &mut self,
        cx: &mut Cx<Novelink>,
        event: &InputEvent,
    ) -> Transition<Novelink> {
        if let Some((tip, _)) = self.active_tip() {
            if super::tips::input(cx, event, tip) {
                return Transition::None;
            }
        }
        // 按下反馈由运行时负责；等完整手势再修改页面，避免按下/抬起各整页刷新一次。
        if matches!(event, InputEvent::Gesture(g) if g.kind == kn_platform::GestureKind::Down) {
            return Transition::None;
        }
        if let Some((field, picker)) = &mut self.picker {
            match picker.input(cx, event) {
                choice::Event::Selected(n) => {
                    let field = *field;
                    self.picker = None;
                    if field == usize::MAX {
                        if n == 1 {
                            let store = cx.app.repo.store.clone();
                            self.loading = true;
                            cx.spawn_local(move || ClearResult(store.clear_history()));
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 收藏夹切换弹窗 (65)
                    if field == 65 {
                        if n == 0 {
                            self.active_folder = "all".into();
                            self.folder_view = false;
                            self.page = 0;
                            self.load(cx, false);
                        } else if let Some(folder) = self.folders.get(n - 1) {
                            if let Some(id) = folder["id"].as_str() {
                                self.active_folder = id.to_owned();
                                self.folder_view = false;
                                self.page = 0;
                                self.load(cx, false);
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 收藏排序弹窗 (66)
                    if field == 66 {
                        self.favored_sort = if n == 1 { "create" } else { "update" };
                        self.page = 0;
                        self.load(cx, false);
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 收藏夹管理入口弹窗 (67)
                    if field == 67 {
                        if n == 0 {
                            self.creating_folder = true;
                            self.renaming_folder = false;
                            self.editing = true;
                            self.pending_action = Some(PendingFolderAction::Create);
                            self.editor.set_max_chars(20);
                            self.editor.set_text("");
                            cx.request_redraw();
                            return Transition::None;
                        }
                        let mut actions = vec!["new"];
                        if self.active_folder != "all" {
                            actions.push("rename");
                            if self.active_folder != "default" {
                                actions.push("delete");
                            }
                        } else if self.folders.iter().any(|f| f["id"].as_str().is_some()) {
                            actions.push("manage_list");
                        }
                        actions.push("export");
                        match actions.get(n).copied() {
                            Some("rename") => {
                                let title = self.active_folder_title();
                                let path = format!(
                                    "user/favored-{}/{}",
                                    self.folder_section(),
                                    crate::api::encode(&self.active_folder)
                                );
                                self.managing_folder = Some((path, title.clone()));
                                self.renaming_folder = true;
                                self.creating_folder = false;
                                self.editing = true;
                                self.editor.set_max_chars(20);
                                self.editor.set_text(&title);
                            }
                            Some("delete") => {
                                let title = self.active_folder_title();
                                let path = format!(
                                    "user/favored-{}/{}",
                                    self.folder_section(),
                                    crate::api::encode(&self.active_folder)
                                );
                                self.managing_folder = Some((path, title));
                                self.picker = Some((
                                    usize::MAX - 2,
                                    choice::Choice::new("删除当前收藏夹？", ["取消", "删除"], Some(0)),
                                ));
                            }
                            Some("manage_list") => {
                                self.folder_view = true;
                                self.page = 0;
                                self.pages = self.folders.len().div_ceil(self.rows).max(1);
                                self.notice.clear();
                            }
                            Some("export") => {
                                let options = if self.active_folder != "all" {
                                    vec![
                                        "导出当前收藏夹 (TXT)".to_owned(),
                                        "导出当前收藏夹 (JSON)".to_owned(),
                                        "导出全部收藏夹 (TXT)".to_owned(),
                                        "导出全部收藏夹 (JSON)".to_owned(),
                                    ]
                                } else {
                                    vec![
                                        "导出全部收藏夹 (TXT)".to_owned(),
                                        "导出全部收藏夹 (JSON)".to_owned(),
                                    ]
                                };
                                self.picker = Some((
                                    71,
                                    choice::Choice::new("导出云端收藏夹", options, None),
                                ));
                            }
                            _ => {}
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 导出云端收藏夹 (71)
                    if field == 71 {
                        if cx.app.repo.offline {
                            self.notice = "离线模式不可导出云端收藏夹".into();
                        } else {
                            let has_current = self.active_folder != "all";
                            let (kind, folder_id, json_format) = if has_current && n < 2 {
                                (
                                    Some(self.folder_section()),
                                    Some(self.active_folder.clone()),
                                    n == 1,
                                )
                            } else {
                                let offset = if has_current { n - 2 } else { n };
                                (None, None, offset == 1)
                            };
                            self.loading = true;
                            let api = cx.app.repo.api.clone();
                            let root = cx.app.repo.store.root.clone();
                            cx.spawn(move || {
                                ExportResult(crate::favored_export::export(
                                    &api,
                                    &root,
                                    kind,
                                    folder_id.as_deref(),
                                    json_format,
                                ))
                            });
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 书籍长按菜单 (68)
                    if field == 68 {
                        if let Some(PendingFolderAction::MoveBook { book }) =
                            self.pending_action.take()
                        {
                            let section = if book.wenku_id.is_some() { "wenku" } else { "web" };
                            if let Some(id) = &book.wenku_id {
                                let local = book.local_read.is_some();
                                if (local && n == 0) || (!local && n == 2) {
                                    return Transition::Push(Box::new(volumes::Manager::new(id.clone(), local)));
                                }
                                if local { cx.request_redraw(); return Transition::None; }
                            }
                            let info = self.credits.get(&book.key, &book.info);
                            let folder = self.folder_id(&book, &info).map(str::to_owned);
                            if n == 0 {
                                let mut names = Vec::new();
                                self.folder_pick_ids.clear();
                                for f in &self.folders {
                                    if let (Some(id), Some(title)) =
                                        (f["id"].as_str(), f["title"].as_str())
                                    {
                                        if Some(id) != folder.as_deref() {
                                            self.folder_pick_ids
                                                .push((id.to_owned(), title.to_owned()));
                                            names.push(title.to_owned());
                                        }
                                    }
                                }
                                if names.is_empty() {
                                    cx.toast("没有其他可选收藏夹");
                                } else {
                                    self.pending_action =
                                        Some(PendingFolderAction::MoveBook { book });
                                    self.picker = Some((
                                        69,
                                        choice::Choice::new("移动到收藏夹", names, None),
                                    ));
                                }
                            } else if n == 1 {
                                let Some(folder) = folder.as_deref() else {
                                    cx.toast("尚未获取收藏夹，请稍后重试");
                                    cx.request_redraw();
                                    return Transition::None;
                                };
                                let path = if let Some(id) = &book.wenku_id {
                                    format!(
                                        "user/favored-{section}/{}/{}",
                                        crate::api::encode(folder),
                                        crate::api::encode(id)
                                    )
                                } else {
                                    format!(
                                        "user/favored-{section}/{}/{}/{}",
                                        crate::api::encode(folder),
                                        crate::api::encode(&book.key.provider_id),
                                        crate::api::encode(&book.key.novel_id)
                                    )
                                };
                                self.pending_action = Some(PendingFolderAction::RemoveBook { path });
                                self.picker = Some((
                                    70,
                                    choice::Choice::new("从云收藏移出？", ["取消", "移出"], Some(0)),
                                ));
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 选择移动目标收藏夹 (69)
                    if field == 69 {
                        if let Some(PendingFolderAction::MoveBook { book }) =
                            self.pending_action.take()
                        {
                            if let Some((folder_id, _)) = self.folder_pick_ids.get(n) {
                                if cx.app.repo.offline {
                                    self.notice = "离线模式不可修改云端数据".into();
                                } else {
                                    let path = if let Some(id) = &book.wenku_id {
                                        format!(
                                            "user/favored-wenku/{}/{}",
                                            crate::api::encode(folder_id),
                                            crate::api::encode(id)
                                        )
                                    } else {
                                        format!(
                                            "user/favored-web/{}/{}/{}",
                                            crate::api::encode(folder_id),
                                            crate::api::encode(&book.key.provider_id),
                                            crate::api::encode(&book.key.novel_id)
                                        )
                                    };
                                    self.generation += 1;
                                    self.loading = true;
                                    let api = cx.app.repo.api.account_snapshot();
                                    cx.spawn(move || {
                                        FolderMutation(api.mutate(
                                            "PUT",
                                            &path,
                                            &serde_json::Value::Null,
                                        ))
                                    });
                                }
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 删除本地缓存 EPUB (72)
                    if field == 72 {
                        if let Some(PendingFolderAction::DeleteLocalEpub(key)) =
                            self.pending_action.take()
                        {
                            if n == 1 {
                                self.loading = true;
                                let store = cx.app.repo.store.clone();
                                cx.spawn_local(move || {
                                    DeleteEpubResult(crate::epub::delete_cached(&store, &key))
                                });
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    // 确认移出收藏 (70)
                    if field == 70 {
                        if let Some(PendingFolderAction::RemoveBook { path, .. }) =
                            self.pending_action.take()
                        {
                            if n == 1 {
                                if cx.app.repo.offline {
                                    self.notice = "离线模式不可修改云端数据".into();
                                } else {
                                    self.generation += 1;
                                    self.loading = true;
                                    let api = cx.app.repo.api.account_snapshot();
                                    cx.spawn(move || {
                                        FolderMutation(api.mutate(
                                            "DELETE",
                                            &path,
                                            &serde_json::Value::Null,
                                        ))
                                    });
                                }
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    if field == usize::MAX - 1 {
                        let can_delete = self
                            .managing_folder
                            .as_ref()
                            .is_some_and(|(p, _)| !p.ends_with("/default"));
                        if n == 0 {
                            if let Some((_, title)) = &self.managing_folder {
                                self.renaming_folder = true;
                                self.creating_folder = false;
                                self.editing = true;
                                self.editor.set_max_chars(20);
                                self.editor.set_text(title);
                            }
                        } else if n == 1 && can_delete {
                            self.picker = Some((
                                usize::MAX - 2,
                                choice::Choice::new("删除收藏夹？", ["取消", "删除"], Some(0)),
                            ));
                        } else {
                            self.managing_folder = None;
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    if field == usize::MAX - 2 {
                        let folder = self.managing_folder.take();
                        if n == 1 {
                            if let Some((path, _)) = folder {
                                self.generation += 1;
                                self.loading = false;
                                if cx.app.repo.offline {
                                    self.notice = "离线模式不可修改云端数据".into();
                                } else {
                                    self.loading = true;
                                    if path.ends_with(&format!("/{}", crate::api::encode(&self.active_folder))) {
                                        self.active_folder = "all".into();
                                    }
                                    let api = cx.app.repo.api.account_snapshot();
                                    cx.spawn(move || {
                                        FolderMutation(api.mutate(
                                            "DELETE",
                                            &path,
                                            &serde_json::Value::Null,
                                        ))
                                    });
                                }
                            }
                        }
                        cx.request_redraw();
                        return Transition::None;
                    }
                    if field == 0 && n == 7 {
                        return Transition::Push(Box::new(filters::FilterPage::new(
                            self.query.clone(),
                        )));
                    }
                    filters::apply(field, n, &mut self.query);
                    self.page = 0;
                    if !self.editing {
                        self.load(cx, true);
                    }
                    cx.request_redraw();
                }
                choice::Event::Cancel => {
                    if *field == usize::MAX - 1 || *field == usize::MAX - 2 {
                        self.managing_folder = None;
                    }
                    if matches!(*field, 68..=70 | 72) {
                        self.pending_action = None;
                    }
                    self.picker = None;
                    cx.request_redraw();
                }
                _ => {}
            }
            return Transition::None;
        }
        if !self.editing && !self.discover && !self.loading {
            if let InputEvent::Gesture(g) = event {
                if g.kind == GestureKind::Long {
                    if let Some(id) = cx
                        .hits
                        .at(kn_render::Point {
                            x: g.end.0,
                            y: g.end.1,
                        })
                    {
                        // 长按继续阅读卡片 -> 书籍详情
                        if id.0 == 40 {
                            if let Some(book) = self.shelf.iter().find(|b| b.progress.is_some()) {
                                if book.key.provider_id == "epub" {
                                    if let Some(v) = cx
                                        .app
                                        .repo
                                        .store
                                        .read_cache::<serde_json::Value>("epub-source", &book.key)
                                    {
                                        if let Some(id) = v["novel"].as_str() {
                                            return Transition::Push(Box::new(
                                                cloud::CloudPage::new(cloud::Mode::WenkuBook(
                                                    id.into(),
                                                )),
                                            ));
                                        }
                                    }
                                }
                                return Transition::Push(Box::new(BookPage::new(
                                    book.key.clone(),
                                )));
                            }
                        }
                        // 长按当前选中的收藏夹按钮 -> 管理该收藏夹
                        if id.0 == 65 && self.active_folder != "all" {
                            let title = self.active_folder_title();
                            self.open_folder_actions(self.active_folder.clone(), title);
                            cx.request_redraw();
                            return Transition::None;
                        }
                        if (200..1000).contains(&id.0) {
                            if !self.history && !self.local && self.folder_view {
                                if let Some(folder) = self
                                    .folders
                                    .get(self.page * self.rows + (id.0 - 200) as usize)
                                {
                                    let folder_id = folder["id"].as_str().unwrap_or("").to_owned();
                                    let title =
                                        folder["title"].as_str().unwrap_or("收藏夹").to_owned();
                                    self.open_folder_actions(folder_id, title);
                                    cx.request_redraw();
                                }
                                return Transition::None;
                            }
                            if self.local {
                                if let Some(book) = self
                                    .cached_epubs
                                    .get(self.page * self.rows + (id.0 - 200) as usize)
                                    .cloned()
                                {
                                    self.pending_action = Some(
                                        PendingFolderAction::DeleteLocalEpub(book.key),
                                    );
                                    self.picker = Some((
                                        72,
                                        choice::Choice::new(
                                            &format!("删除缓存《{}》？", book.title),
                                            ["取消", "删除"],
                                            Some(0),
                                        ),
                                    ));
                                    cx.request_redraw();
                                }
                                return Transition::None;
                            }
                            if !self.history && !self.local {
                                if let Some(book) =
                                    self.favored_items.get(self.book_offset() + (id.0 - 200) as usize).cloned()
                                {
                                    self.pending_action =
                                        Some(PendingFolderAction::MoveBook { book: book.clone() });
                                    self.picker = Some((
                                        68,
                                        choice::Choice::new(
                                            &book.title,
                                            if book.local_read.is_some() {
                                                vec!["本地文件管理", "取消"]
                                            } else if book.wenku_id.is_some() {
                                                vec!["移到其他收藏夹", "移出收藏", "本地文件管理", "取消"]
                                            } else { vec!["移到其他收藏夹", "移出收藏", "取消"] },
                                            None,
                                        ),
                                    ));
                                    cx.request_redraw();
                                }
                                return Transition::None;
                            }
                            if let Some(book) = self
                                .shelf
                                .get(self.page * self.rows + (id.0 - 200) as usize)
                            {
                                return Transition::Push(Box::new(BookPage::new(book.key.clone())));
                            }
                        }
                    }
                }
            }
        }
        if self.editing {
            // 系统输入法事件：文本整体替换 / 回车提交 / 退格等
            if let Some(ev) = kn_ui::keyboard::editor_input(&mut self.editor, event) {
                match ev {
                    EditorEvent::Submit => return self.submit_editor(cx),
                    EditorEvent::Edited => cx.request_redraw(),
                    EditorEvent::None => {}
                }
                return Transition::None;
            }
            if (self.renaming_folder || self.creating_folder)
                && matches!(hit(cx, event), Some(1) | Some(25))
            {
                self.editing = false;
                self.renaming_folder = false;
                self.creating_folder = false;
                self.managing_folder = None;
                self.pending_action = None;
                self.editor.set_text("");
                self.editor.finish();
                cx.request_redraw();
                return Transition::None;
            }
            if let Some(h) = hit(cx, event) {
                if h == 420 {
                    cx.app.repo.store.clear_search_history();
                    cx.request_redraw();
                    return Transition::None;
                }
                if (400..410).contains(&h) {
                    if let Some(term) = cx.app.repo.store.search_history().get((h - 400) as usize) {
                        self.editor.finish();
                        self.editor.set_text(term);
                        self.editing = false;
                        self.query.query = term.clone();
                        self.page = 0;
                        cx.app.repo.store.push_search_history(term);
                        self.load(cx, true);
                        return Transition::None;
                    }
                }
            }
            if let InputEvent::Gesture(g) = event {
                if let Some(id) = cx
                    .hits
                    .at(kn_render::Point {
                        x: g.end.0,
                        y: g.end.1,
                    })
                    .filter(|id| self.editor.owns(*id))
                {
                    match self.editor.on_gesture(id, g.kind) {
                        EditorEvent::Submit => return self.submit_editor(cx),
                        EditorEvent::Edited => cx.request_redraw(),
                        _ => {}
                    }
                    return Transition::None;
                }
            }
            if self.renaming_folder || self.creating_folder {
                // 文件夹名称编辑为模态状态
                return Transition::None;
            }
            // 点键盘上方空白区收起键盘（保留已输入内容，不丢失筛选）
            if let InputEvent::Gesture(g) = event {
                let m = cx.app.metrics;
                let editor_top = cx.height.saturating_sub(TextEditor::height(&m)) as i32;
                if g.kind == GestureKind::Tap
                    && g.start.1 < editor_top
                    && cx
                        .hits
                        .at(kn_render::Point {
                            x: g.start.0,
                            y: g.start.1,
                        })
                        .is_none()
                {
                    self.editor.finish();
                    self.query.query = self.editor.text();
                    self.editing = false;
                    cx.request_redraw();
                    return Transition::None;
                }
            }
        }
        if !self.local && !self.return_on_close && !(self.searching && super::back_pressed(event)) {
            if let Some(t) = tab_input(
                cx,
                event,
                if self.discover {
                    2
                } else if self.history {
                    1
                } else {
                    0
                },
            ) {
                return t;
            }
        }
        match page_hit(cx, event) {
            Some(98) => self.load(cx, true),
            Some(40) => {
                if let Some(book) = self.shelf.iter().find(|b| b.progress.is_some()) {
                    return Transition::Push(Box::new(reader::ReaderPage::new(
                        book.key.clone(),
                        book.progress.as_ref().unwrap().chapter_id.clone(),
                    )));
                }
            }
            Some(50) => {}
            Some(51) => {
                return Transition::Root(Box::new(cloud::CloudPage::root(cloud::Mode::Wenku(
                    String::new(),
                    0,
                ))))
            }
            Some(52) => return Transition::Root(Box::new(ranks::RankCategories)),
            Some(63) => {
                self.picker = Some((
                    usize::MAX,
                    choice::Choice::new("清除本地阅读历史？", ["取消", "清除"], Some(0)),
                ))
            }
            Some(30) if !self.local => return Transition::Push(Box::new(Self::local_books())),
            Some(1) if self.local => return Transition::Back,
            Some(64) => return Transition::Push(Box::new(login::LoginPage::new())),
            Some(60) if !self.history && self.shelf_source != 1 => {
                self.shelf_source = 1;
                self.active_folder = "all".into();
                self.folder_view = false;
                self.page = 0;
                self.load(cx, false);
            }
            Some(61) if !self.history && self.shelf_source != 2 => {
                self.shelf_source = 2;
                self.active_folder = "all".into();
                self.folder_view = false;
                self.page = 0;
                self.load(cx, false);
            }
            Some(65) if !self.history && !self.local && !self.discover => {
                let mut options = vec!["全部收藏".to_owned()];
                for f in &self.folders {
                    options.push(f["title"].as_str().unwrap_or("收藏夹").to_owned());
                }
                let selected = if self.active_folder == "all" {
                    Some(0)
                } else {
                    self.folders
                        .iter()
                        .position(|f| f["id"].as_str() == Some(self.active_folder.as_str()))
                        .map(|i| i + 1)
                };
                self.picker = Some((65, choice::Choice::new("选择收藏夹", options, selected)));
                cx.request_redraw();
            }
            Some(66) if !self.history && !self.local && !self.discover => {
                self.picker = Some((
                    66,
                    choice::Choice::new(
                        "收藏排序",
                        ["最近更新", "收藏时间"],
                        Some(usize::from(self.favored_sort == "create")),
                    ),
                ));
                cx.request_redraw();
            }
            Some(67) if !self.history && !self.local && !self.discover => {
                let mut options = vec!["新建收藏夹".to_owned()];
                if self.active_folder != "all" {
                    options.push("重命名当前收藏夹".to_owned());
                    if self.active_folder != "default" {
                        options.push("删除当前收藏夹".to_owned());
                    }
                } else if !self.folders.is_empty() {
                    options.push("管理收藏夹列表".to_owned());
                }
                options.push("导出收藏夹…".to_owned());
                options.push("取消".to_owned());
                self.picker = Some((67, choice::Choice::new("收藏夹管理", options, None)));
                cx.request_redraw();
            }
            Some(29) if self.discover => {
                self.query.query.clear();
                self.editor.set_text("");
                self.page = 0;
                self.load(cx, true);
            }
            Some(100) => return Transition::Root(Box::new(Self::shelf())),
            Some(101) => return Transition::Root(Box::new(Self::discover())),
            Some(102) => return Transition::Root(Box::new(SettingsPage::new(cx.app))),
            Some(1) if self.searching => {
                self.editor.finish();
                if self.return_on_close {
                    return Transition::Back;
                }
                self.searching = false;
                self.editing = false;
                self.query.query.clear();
                self.page = 0;
                self.load(cx, true);
            }
            Some(id) if (71..76).contains(&id) => {
                let field = (id - 71) as usize;
                let (name, options, selected) = filters::options(field, &self.query);
                self.picker = Some((field, choice::Choice::new(&name, options, Some(selected))));
                cx.request_redraw();
            }
            Some(20) => {
                self.searching = true;
                self.editing = true;
                self.editor.set_text(&self.query.query);
                cx.request_redraw();
            }
            Some(29) if self.searching || self.discover => {
                self.query.query.clear();
                self.editor.set_text("");
                self.page = 0;
                self.load(cx, true);
            }
            Some(21) => {
                return Transition::Push(Box::new(filters::FilterPage::new(self.query.clone())))
            }
            Some(22) => {
                let (name, options, selected) = filters::options(4, &self.query);
                self.picker = Some((4, choice::Choice::new(&name, options, Some(selected))));
            }
            Some(24) => return Transition::Exit,
            Some(25) => {
                self.editor.finish();
                self.editing = false;
                self.renaming_folder = false;
                self.creating_folder = false;
                self.managing_folder = None;
                self.pending_action = None;
                cx.request_redraw();
            }
            Some(2) if self.page > 0 && !self.loading => {
                self.page -= 1;
                if self.folder_view || self.combined {
                    cx.request_redraw();
                } else {
                    self.load(cx, false);
                }
            }
            Some(3) if self.page + 1 < self.pages && !self.loading => {
                self.page += 1;
                if self.folder_view || self.combined {
                    cx.request_redraw();
                } else {
                    self.load(cx, false);
                }
            }
            Some(id) if id >= 200 && id < 1000 => {
                let i = (id - 200) as usize;
                if self.discover {
                    if let Some(book) = self.books.get(i) {
                        return Transition::Push(Box::new(BookPage::new(book.key())));
                    }
                } else if self.local {
                    if let Some(book) = self.cached_epubs.get(self.page * self.rows + i) {
                        let ch = book
                            .progress
                            .as_ref()
                            .map(|p| p.chapter_id.clone())
                            .unwrap_or_else(|| "0".into());
                        return Transition::Push(Box::new(super::reader::ReaderPage::new(
                            book.key.clone(),
                            ch,
                        )));
                    }
                } else if !self.history && !self.local && self.folder_view {
                    if let Some(folder) = self.folders.get(self.page * self.rows + i) {
                        if let Some(fid) = folder["id"].as_str() {
                            self.active_folder = fid.to_owned();
                            self.folder_view = false;
                            self.page = 0;
                            self.load(cx, false);
                        }
                    }
                } else if !self.history && !self.local {
                    if let Some(book) = self.favored_items.get(self.book_offset()+i) {
                        if let Some((key,chapter)) = &book.local_read {
                            return Transition::Push(Box::new(reader::ReaderPage::new(key.clone(),chapter.clone())));
                        }
                        if let Some(id) = &book.wenku_id {
                            return Transition::Push(Box::new(cloud::CloudPage::new(
                                cloud::Mode::WenkuBook(id.clone()),
                            )));
                        }
                        return Transition::Push(Box::new(BookPage::new(book.key.clone())));
                    }
                } else if let Some(book) = self.shelf.get(self.page * self.rows + i) {
                    if let Some(progress) = &book.progress {
                        return Transition::Push(Box::new(super::reader::ReaderPage::new(
                            book.key.clone(),
                            progress.chapter_id.clone(),
                        )));
                    }
                    return Transition::Push(Box::new(BookPage::new(book.key.clone())));
                }
            }
            _ => {}
        }
        Transition::None
    }
}
