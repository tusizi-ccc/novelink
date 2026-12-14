use super::*;

impl LibraryPage {
    pub(super) fn render_view(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        if let Some((_, picker)) = &mut self.picker {
            picker.render(cx, frame);
            return;
        }
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let width = cx.width;
        if self.renaming_folder || self.creating_folder {
            header(
                cx,
                frame,
                if self.creating_folder {
                    "新建收藏夹"
                } else {
                    "重命名收藏夹"
                },
                true,
            );
            button(
                cx,
                frame,
                Rect::new(
                    m.margin as i32,
                    (m.header_h() + gap) as i32,
                    width - 2 * m.margin,
                    m.touch,
                ),
                "取消",
                25,
                true,
            );
            self.render_editor(cx, frame);
            tips::show(cx, frame, &tips::KEYBOARD, true);
            return;
        }
        if self.discover && self.searching {
            header(cx, frame, "搜索Web小说", true);
        } else if self.discover {
            header(cx, frame, "发现", false);
        } else {
            header(
                cx,
                frame,
                if self.local {
                    "本地书籍"
                } else if self.history {
                    "本机阅读记录"
                } else {
                    "书架"
                },
                self.local,
            );
        }

        let mut y = m.header_h() + gap;
        if !self.discover
            && !self.history
            && !self.local
            && !self.editing
            && self.shelf.iter().any(|b| b.progress.is_some())
        {
            let rect = Rect::new(
                m.margin as i32,
                y as i32,
                width - 2 * m.margin,
                (m.touch as f32 * 2.15) as u32,
            );
            widgets::card(frame, &cx.theme, &m, rect);
            let pad = (m.margin as i32 / 2).max(10);
            let h = (rect.h as i32 - 2 * pad).max(1);
            let cover = Rect::new(
                rect.x + pad,
                rect.y + pad,
                (h as f32 * 0.72) as u32,
                h as u32,
            );
            let current_key = self
                .shelf
                .iter()
                .find(|b| b.progress.is_some())
                .map(|b| b.key.clone());
            if let Some(key) = current_key {
                let id = art(&mut self.art, cx, &key, (cover.w, cover.h));
                if let Some(Some((_, image))) = self.art.get(&id) {
                    frame.blit(
                        image,
                        image.bounds(),
                        cover.x + (cover.w - image.width()) as i32 / 2,
                        cover.y + (cover.h - image.height()) as i32 / 2,
                    );
                } else {
                    frame.rounded_rect(cover, (m.radius / 2).max(4), None, Some(cx.theme.mid), 2);
                }
            }
            let x = cover.right() + m.margin as i32 / 2;
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            let current = self.shelf.iter().find_map(|b| b.progress.as_ref());
            let age = current
                .map(|p| crate::formatting::relative_time(p.updated_at))
                .unwrap_or_default();
            let text_w = (rect.right() - pad - x).max(1) as f32;
            let meta_line = if age.is_empty() {
                "继续阅读".to_owned()
            } else {
                format!("继续阅读 · {age}")
            };
            ink.text(frame, x, cover.y, &meta_line, m.tiny, cx.theme.muted);
            let title = self
                .shelf
                .iter()
                .find(|b| b.progress.is_some())
                .map(|b| b.title.as_str())
                .unwrap_or("还没有阅读记录");
            let title = ink.fit(title, m.body, text_w);
            ink.text(
                frame,
                x,
                cover.y + (m.tiny * 1.45) as i32,
                &title,
                m.body,
                cx.theme.foreground,
            );
            let subtitle = current
                .map(|p| {
                    let title = if p.chapter_title.is_empty() {
                        "已保存章节"
                    } else {
                        &p.chapter_title
                    };
                    if p.pages > 0 {
                        format!("{title} · {} / {}", p.page, p.pages)
                    } else {
                        title.to_owned()
                    }
                })
                .unwrap_or_default();
            let subtitle = ink.fit(&subtitle, m.small, text_w);
            ink.text(
                frame,
                x,
                cover.y + (m.tiny * 1.45 + m.body * 1.4) as i32,
                &subtitle,
                m.small,
                cx.theme.muted,
            );
            if let Some(p) = current.filter(|p| p.pages > 0) {
                let bar_h = (8.0 * m.scale).round().max(6.0) as u32;
                let bar = Rect::new(
                    x,
                    rect.bottom() - pad - bar_h as i32,
                    text_w as u32,
                    bar_h,
                );
                widgets::progress_bar(
                    frame,
                    &cx.theme,
                    bar,
                    (p.page as f32 / p.pages as f32).clamp(0.0, 1.0),
                );
            }
            cx.hits
                .add(kn_ui::HitId(40), rect)
                .rounded(m.radius)
                .long_press();
            y = rect.bottom() as u32 + gap;
        }

        if self.discover && !self.searching {
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::segmented(
                &mut ink,
                frame,
                cx.hits,
                &cx.theme,
                &m,
                Rect::new(m.margin as i32, y as i32, width - 2 * m.margin, m.touch),
                &["Web小说", "文库小说", "排行"],
                0,
                50,
            );
            y += m.touch + gap / 2;
            let bar_h = (m.touch as f32 * 0.92).round() as u32;
            let inner_w = width - 2 * m.margin;
            let cell_gap = (m.margin / 4).max(8);
            let w1 = (inner_w as f32 * 0.56).round() as u32;
            let w2 = (inner_w as f32 * 0.24).round() as u32;
            let w3 = inner_w.saturating_sub(w1 + w2 + cell_gap * 2);
            let x1 = m.margin as i32;
            let x2 = x1 + w1 as i32 + cell_gap as i32;
            let x3 = x2 + w2 as i32 + cell_gap as i32;
            search_bar(
                cx,
                frame,
                Rect::new(x1, y as i32, w1, bar_h),
                &self.query.query,
                "搜索 Web 小说…",
                20,
                29,
            );
            let sort_label = ["更新", "点击", "相关"][(self.query.sort as usize).min(2)];
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::select_button(
                &mut ink,
                frame,
                &cx.theme,
                &m,
                Rect::new(x2, y as i32, w2, bar_h),
                sort_label,
                !self.loading,
            );
            cx.hits
                .add(HitId(22), Rect::new(x2, y as i32, w2, bar_h))
                .rounded(m.radius)
                .enabled(!self.loading);
            let filtered = self.query.provider != crate::api::DEFAULT_PROVIDERS
                || self.query.novel_type != 0
                || self.query.level != 0
                || self.query.translate != 0;
            button(
                cx,
                frame,
                Rect::new(x3, y as i32, w3, bar_h),
                if filtered { "筛选●" } else { "筛选" },
                21,
                !self.loading,
            );
            y += bar_h + gap;
        }
        if self.searching {
            if !self.editing {
                search_bar(
                    cx,
                    frame,
                    Rect::new(m.margin as i32, y as i32, width - 2 * m.margin, m.touch),
                    &self.query.query,
                    "点按输入小说关键词搜索",
                    20,
                    29,
                );
                y += m.touch + gap / 2;
            }
            let inner_w = width - 2 * m.margin;
            let cell_gap = (m.margin / 6).max(6);
            let cw = inner_w.saturating_sub(cell_gap * 4) / 5;
            for field in 0..5 {
                let (name, options, selected) = filters::options(field, &self.query);
                let rx = (m.margin + field as u32 * (cw + cell_gap)) as i32;
                let rw = if field == 4 {
                    (width - m.margin) as i32 - rx
                } else {
                    cw as i32
                };
                option_button(
                    cx,
                    frame,
                    Rect::new(rx, y as i32, rw.max(1) as u32, m.option_h()),
                    &name,
                    &options[selected],
                    71 + field as u32,
                );
            }
            y += m.option_h() + gap;
        }

        if !self.local && !self.discover && !self.history {
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::segmented(
                &mut ink,
                frame,
                cx.hits,
                &cx.theme,
                &m,
                Rect::new(m.margin as i32, y as i32, width - 2 * m.margin, m.touch),
                &["Web收藏", "文库收藏"],
                usize::from(self.shelf_source == 2),
                60,
            );
            y += m.touch + gap / 2;
            if cx.app.repo.api.signed_in() {
                let bar_h = (m.touch as f32 * 0.92).round() as u32;
                let inner_w = width - 2 * m.margin;
                let cell_gap = (m.margin / 4).max(8);
                let w1 = (inner_w as f32 * 0.44).round() as u32;
                let w2 = (inner_w as f32 * 0.30).round() as u32;
                let w3 = inner_w.saturating_sub(w1 + w2 + cell_gap * 2);
                let x1 = m.margin as i32;
                let x2 = x1 + w1 as i32 + cell_gap as i32;
                let x3 = x2 + w2 as i32 + cell_gap as i32;
                let folder_label = if self.folder_view {
                    "收藏夹列表".to_owned()
                } else {
                    self.active_folder_title()
                };
                widgets::select_button(
                    &mut ink,
                    frame,
                    &cx.theme,
                    &m,
                    Rect::new(x1, y as i32, w1, bar_h),
                    &folder_label,
                    !self.loading,
                );
                cx.hits
                    .add(HitId(65), Rect::new(x1, y as i32, w1, bar_h))
                    .rounded(m.radius)
                    .long_press()
                    .enabled(!self.loading);

                let sort_label = if self.favored_sort == "create" {
                    "收藏时间"
                } else {
                    "最近更新"
                };
                widgets::select_button(
                    &mut ink,
                    frame,
                    &cx.theme,
                    &m,
                    Rect::new(x2, y as i32, w2, bar_h),
                    sort_label,
                    !self.loading && !self.folder_view,
                );
                cx.hits
                    .add(HitId(66), Rect::new(x2, y as i32, w2, bar_h))
                    .rounded(m.radius)
                    .enabled(!self.loading && !self.folder_view);

                widgets::button(
                    &mut ink,
                    frame,
                    &cx.theme,
                    &m,
                    Rect::new(x3, y as i32, w3, bar_h),
                    "收藏夹…",
                    if !self.loading {
                        ButtonStyle::Secondary
                    } else {
                        ButtonStyle::Disabled
                    },
                );
                cx.hits
                    .add(HitId(67), Rect::new(x3, y as i32, w3, bar_h))
                    .rounded(m.radius)
                    .enabled(!self.loading);
                y += bar_h + gap;
            }
        } else if self.history {
            button(
                cx,
                frame,
                Rect::new(m.margin as i32, y as i32, width - 2 * m.margin, m.touch),
                "清除本机记录",
                63,
                !self.loading,
            );
            y += m.touch + gap;
        }

        let top = y;
        let show_cloud_shelf = !self.discover && !self.history && !self.local;
        let show_folders = show_cloud_shelf && self.folder_view;
        let row_h = if show_folders {
            m.row_h()
        } else {
            m.row_h_cover()
        };
        let empty = if self.discover {
            self.books.is_empty()
        } else if self.local {
            self.cached_epubs.is_empty()
        } else if show_folders {
            self.folders.is_empty()
        } else if show_cloud_shelf {
            self.favored_items.is_empty()
        } else {
            self.shelf.is_empty()
        };
        let bottom = if self.local || self.return_on_close {
            0
        } else {
            m.tab_bar_h()
        };
        let notice_h =
            if !empty && !self.notice.is_empty() && self.notice != "我的收藏" && !self.loading {
                m.touch / 2
            } else {
                0
            };
        if notice_h > 0 && !self.editing {
            label(
                cx,
                frame,
                Rect::new(
                    0,
                    cx.height.saturating_sub(bottom + m.pager_h() + notice_h) as i32,
                    width,
                    notice_h,
                ),
                &self.notice,
                true,
            );
        }
        if !self.discover && !show_cloud_shelf {
            self.rows = (cx
                .height
                .saturating_sub(top + m.pager_h() + bottom + notice_h)
                / row_h)
                .max(1) as usize;
            let count = if self.local { self.cached_epubs.len() } else { self.shelf.len() };
            self.pages = count.div_ceil(self.rows).max(1);
            self.page = self.page.min(self.pages - 1);
        } else if show_folders {
            self.rows = (cx
                .height
                .saturating_sub(top + m.pager_h() + bottom + notice_h)
                / row_h)
                .max(1) as usize;
            self.pages = self.folders.len().div_ceil(self.rows).max(1);
            self.page = self.page.min(self.pages - 1);
        } else if show_cloud_shelf {
            self.rows = self.shelf_rows(cx, self.shelf.iter().any(|b| b.progress.is_some()));
        }

        if !self.editing {
            if empty {
                let need_login = show_cloud_shelf && !cx.app.repo.api.signed_in();
                let area = Rect::new(
                    0,
                    top as i32,
                    width,
                    cx.height.saturating_sub(top + m.pager_h() + bottom),
                );
                if need_login {
                    state_message(
                        cx,
                        frame,
                        area,
                        "登录后同步云端收藏夹\n也可点下方浏览本地书架",
                        Some(("去登录", 64)),
                    );
                    let btn_w = (area.w as f32 * 0.45) as u32;
                    let btn_y = area.y + area.h as i32 / 2 + m.touch as i32 + m.margin as i32;
                    if btn_y + m.touch as i32 <= area.bottom() {
                        button(
                            cx,
                            frame,
                            Rect::new(
                                area.x + (area.w - btn_w) as i32 / 2,
                                btn_y,
                                btn_w,
                                m.touch,
                            ),
                            "本地书籍",
                            30,
                            true,
                        );
                    }
                } else {
                    state_message(
                        cx,
                        frame,
                        area,
                        if self.loading {
                            "加载中…"
                        } else if !self.notice.is_empty() {
                            &self.notice
                        } else if show_folders {
                            "暂无收藏夹"
                        } else if show_cloud_shelf {
                            "该收藏夹暂无书籍"
                        } else {
                            "暂无书籍"
                        },
                        if self.loading {
                            None
                        } else if self.local {
                            None
                        } else {
                            Some(("重试", 98))
                        },
                    );
                }
            } else if self.local {
                for (i, book) in self
                    .cached_epubs
                    .iter()
                    .skip(self.page * self.rows)
                    .take(self.rows)
                    .enumerate()
                {
                    let rect = Rect::new(
                        0,
                        (top + m.row_h_cover() * i as u32) as i32,
                        width,
                        m.row_h_cover(),
                    );
                    let size = widgets::cover_slot(&m, rect);
                    let id = art(&mut self.art, cx, &book.key, (size.w, size.h));
                    let info = self.art.get(&id).and_then(|a| a.as_ref());
                    let size_mb = book.size_bytes as f64 / 1_048_576.0;
                    let author = info
                        .map(|(m, _)| m.author.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(book.authors.as_str());
                    let subtitle = if author.is_empty() {
                        format!("{size_mb:.1} MB · {} 章", book.chapters)
                    } else {
                        format!("{author} · {size_mb:.1} MB · {} 章", book.chapters)
                    };
                    let meta = book
                        .progress
                        .as_ref()
                        .map(|p| {
                            let ch = if p.chapter_title.is_empty() {
                                "已读章节".to_owned()
                            } else {
                                p.chapter_title.clone()
                            };
                            format!("{ch} · 长按删除")
                        })
                        .unwrap_or_else(|| "长按删除".into());
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    widgets::list_row_cover(
                        &mut ink,
                        frame,
                        &cx.theme,
                        &m,
                        rect,
                        info.map(|(_, i)| i),
                        &book.title,
                        &subtitle,
                        &meta,
                    );
                    cx.hits.add(HitId(200 + i as u32), rect).long_press();
                }
            } else if self.discover {
                for (i, book) in self.books.iter().take(self.rows).enumerate() {
                    let rect = Rect::new(
                        0,
                        (top + m.row_h_cover() * i as u32) as i32,
                        width,
                        m.row_h_cover(),
                    );
                    let size = widgets::cover_slot(&m, rect);
                    let id = art(&mut self.art, cx, &book.key(), (size.w, size.h));
                    let info = self.art.get(&id).and_then(|a| a.as_ref());
                    let subtitle = (!book.authors.is_empty())
                        .then(|| book.authors.join(" / "))
                        .or_else(|| info.map(|(m, _)| m.author.clone()))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("{} · {} 章", book.provider_id, book.total));
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    widgets::list_row_cover_badged(
                        &mut ink,
                        frame,
                        &cx.theme,
                        &m,
                        rect,
                        info.map(|(_, i)| i),
                        &crate::formatting::web_badge(book.novel_type.as_deref(), &book.attentions),
                        book.title(),
                        &subtitle,
                        &format!(
                            "有道 {} · GPT {} · Sakura {}",
                            book.youdao, book.gpt, book.sakura
                        ),
                    );
                    cx.hits.add(HitId(200 + i as u32), rect).long_press();
                }
            } else if show_folders {
                for (i, folder) in self
                    .folders
                    .iter()
                    .skip(self.page * self.rows)
                    .take(self.rows)
                    .enumerate()
                {
                    folder_row(
                        cx,
                        frame,
                        Rect::new(0, (top + row_h * i as u32) as i32, width, row_h),
                        folder["title"].as_str().unwrap_or("收藏夹"),
                        "点按查看 · 长按管理",
                        200 + i as u32,
                    );
                }
            } else if show_cloud_shelf {
                for (i, item) in self.favored_items.iter().take(self.rows).enumerate() {
                    let rect = Rect::new(
                        0,
                        (top + m.row_h_cover() * i as u32) as i32,
                        width,
                        m.row_h_cover(),
                    );
                    let size = widgets::cover_slot(&m, rect);
                    let cover = if item.wenku_id.is_some() {
                        let cover_key = format!("{}:{}x{}", item.cover, size.w, size.h);
                        if !self.covers.contains_key(&cover_key) {
                            self.covers.insert(cover_key.clone(), None);
                            let url = item.cover.clone();
                            let repo = cx.app.repo.clone();
                            let tag = cover_key.clone();
                            crate::images::spawn_fit(cx, repo, url, (size.w, size.h), move |r| {
                                let failed = r.is_err();
                                CoverResult(
                                    tag,
                                    r.or_else(|_| crate::covers::fallback((size.w, size.h))),
                                    failed,
                                )
                            });
                        }
                        self.covers.get(&cover_key).and_then(|b| b.as_ref())
                    } else {
                        let id = art(&mut self.art, cx, &item.key, (size.w, size.h));
                        self.art
                            .get(&id)
                            .and_then(|a| a.as_ref())
                            .map(|(_, img)| img)
                    };
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    widgets::list_row_cover_badged(
                        &mut ink,
                        frame,
                        &cx.theme,
                        &m,
                        rect,
                        cover,
                        &item.badge,
                        &item.title,
                        &item.subtitle,
                        "长按移动或移出收藏",
                    );
                    cx.hits.add(HitId(200 + i as u32), rect).long_press();
                }
            } else {
                for (i, book) in self
                    .shelf
                    .iter()
                    .skip(self.page * self.rows)
                    .take(self.rows)
                    .enumerate()
                {
                    let rect = Rect::new(
                        0,
                        (top + m.row_h_cover() * i as u32) as i32,
                        width,
                        m.row_h_cover(),
                    );
                    let size = widgets::cover_slot(&m, rect);
                    let id = art(&mut self.art, cx, &book.key, (size.w, size.h));
                    let info = self.art.get(&id).and_then(|a| a.as_ref());
                    let subtitle = info
                        .map(|(m, _)| m.author.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("点按继续阅读");
                    let meta = book
                        .progress
                        .as_ref()
                        .map(|p| {
                            let ch = if p.chapter_title.is_empty() {
                                "已读章节".to_owned()
                            } else {
                                p.chapter_title.clone()
                            };
                            format!("{ch} · {}", crate::formatting::relative_time(p.updated_at))
                        })
                        .unwrap_or_else(|| if book.favorite { "已收藏" } else { "最近阅读" }.into());
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    widgets::list_row_cover(
                        &mut ink,
                        frame,
                        &cx.theme,
                        &m,
                        rect,
                        info.map(|(_, i)| i),
                        &book.title,
                        subtitle,
                        &meta,
                    );
                    cx.hits.add(HitId(200 + i as u32), rect).long_press();
                }
            }
            pager(cx, frame, self.page, self.pages, bottom);
            if !self.local && !self.return_on_close {
                draw_tabs(
                    cx,
                    frame,
                    if self.discover {
                        2
                    } else if self.history {
                        1
                    } else {
                        0
                    },
                );
            }
        } else {
            let editor_h = TextEditor::height(&m);
            let editor_top = cx.height.saturating_sub(editor_h);
            if self.searching && editor_top > top + gap {
                let history = cx.app.repo.store.search_history();
                draw_search_history(
                    cx,
                    frame,
                    Rect::new(0, top as i32, width, editor_top - top - gap / 2),
                    &history,
                    400,
                    420,
                );
            }
            self.render_editor(cx, frame);
        }
        if let Some((tip, when)) = self.active_tip() {
            super::tips::show(cx, frame, tip, when);
        }
    }

    pub(super) fn render_editor(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        let m = cx.app.metrics;
        let h = TextEditor::height(&m);
        let mut ink = Ink {
            fonts: cx.fonts,
            glyphs: cx.glyphs,
            chain: &cx.app.ui_fonts,
        };
        self.editor.render(
            &mut ink,
            frame,
            cx.hits,
            &cx.theme,
            &m,
            Rect::new(0, cx.height.saturating_sub(h) as i32, cx.width, h),
            if self.creating_folder || self.renaming_folder {
                "收藏夹名称（最多20字）"
            } else {
                "小说关键词"
            },
            if self.creating_folder || self.renaming_folder {
                "保存"
            } else {
                "搜索"
            },
        );
    }
}
