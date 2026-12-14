use super::*;

impl CloudPage {
    pub(super) fn render_view(&mut self, cx: &mut Cx<Novelink>, frame: &mut Bitmap) {
        if let Some((_, picker)) = &mut self.choice {
            picker.render(cx, frame);
            return;
        }
        if matches!(self.mode, Mode::WenkuBook(_)) && !self.book_catalog {
            if let Some(item) = self.items.first().cloned() {
                if let Action::Info(v) = item.action {
                    let cover = v["cover"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(crate::covers::DEFAULT_URL)
                        .to_owned();
                    let size = detail::cover_rect(cx);
                    let cover_key = format!("{cover}:{}x{}", size.w, size.h);
                    if !self.covers.contains_key(&cover_key) {
                        self.covers.insert(cover_key.clone(), None);
                        let repo = cx.app.repo.clone();
                        let url = cover.clone();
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
                    let author = v["authors"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(" / ")
                        })
                        .unwrap_or_default();
                    let tags = v["keywords"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("、")
                        })
                        .unwrap_or_default();
                    let volumes = self
                        .items
                        .iter()
                        .filter(|i| matches!(i.action, Action::Volume(..)))
                        .count();
                    let mut meta = vec![
                        format!("{} · {} 卷", string(&v, "level"), volumes),
                        format!("出版社：{}", string(&v, "publisher")),
                        format!("标签：{tags}"),
                    ];
                    // Publication date is distinct from Web chapter update time.
                    let published = crate::formatting::date(v["latestPublishAt"].as_i64());
                    if !published.is_empty() {
                        meta.insert(1, format!("最新出版于 {}", &published[..10]));
                    }
                    let volumes_label = format!("选卷 ({volumes})");
                    let favored_label = if v["favored"].as_str().is_some() {
                        "移出收藏"
                    } else {
                        "加入书架"
                    };
                    let mut actions: Vec<(&str, u32, bool)> = Vec::new();
                    if self.wenku_resume.is_some() {
                        actions.push(("继续阅读", 42, !self.loading));
                    }
                    actions.push((&volumes_label, 40, !self.loading));
                    actions.push((favored_label, 10, !self.loading));
                    actions.push(("评论", 11, !self.loading));
                    detail::render(
                        cx,
                        frame,
                        detail::Detail {
                            title: &title(&v),
                            author: &author,
                            meta: &meta,
                            intro: &string(&v, "introduction"),
                            notice: if !self.notice.is_empty() {
                                &self.notice
                            } else if self.loading {
                                "下载/加载中…"
                            } else {
                                ""
                            },
                        },
                        self.covers.get(&cover_key).and_then(|b| b.as_ref()),
                        &actions,
                        41,
                    );
                    return;
                }
            }
            header(cx, frame, "书籍详情", true);
            let m = cx.app.metrics;
            let area = Rect::new(
                0,
                m.header_h() as i32,
                cx.width,
                cx.height.saturating_sub(m.header_h()),
            );
            let mut ink = Ink {
                fonts: cx.fonts,
                glyphs: cx.glyphs,
                chain: &cx.app.ui_fonts,
            };
            widgets::state_message(
                &mut ink,
                frame,
                cx.hits,
                &cx.theme,
                &m,
                area,
                &self.notice,
                if self.loading {
                    None
                } else {
                    Some(("重试", HitId(12)))
                },
            );
            return;
        }

        if matches!(self.mode, Mode::Wenku(..)) {
            if self.searching {
                header(cx, frame, "搜索文库小说", true);
            } else {
                header(cx, frame, "发现", !self.root);
            }
        } else {
            header(
                cx,
                frame,
                if self.book_catalog && matches!(self.mode, Mode::WenkuBook(_)) {
                    "选择卷数"
                } else {
                    self.name()
                },
                !self.root,
            );
        }
        let m = cx.app.metrics;
        let gap = m.section_gap();
        let w = cx.width;
        let cell = w / 3;
        let y = m.header_h() + gap;
        let actions = match self.mode {
            Mode::Wenku(..) => ["搜索", "分级", "刷新"],
            Mode::WenkuBook(..) => ["云收藏", "书籍评论", "刷新"],
            Mode::Folders(..) => ["Web/文库", "新建收藏夹", "刷新"],
            Mode::History => ["暂停/恢复", "清空历史", "刷新"],
            Mode::Rank(..) => ["来源", "范围", "刷新"],
            Mode::Comments(..) => ["发表评论", "", ""],
            _ => ["收藏夹", "返回", "刷新"],
        };
        let list_top = if self.book_catalog && matches!(self.mode, Mode::WenkuBook(_)) {
            if self.loading || !self.notice.is_empty() {
                let text_h = if self.download_progress.is_some() {
                    (m.touch as f32 * 0.65).round() as u32
                } else {
                    m.touch
                };
                label(
                    cx,
                    frame,
                    Rect::new(0, y as i32, w, text_h),
                    if self.notice.is_empty() && self.loading {
                        "正在下载并解析…"
                    } else {
                        &self.notice
                    },
                    true,
                );
                if let Some(ratio) = self.download_progress {
                    let bar_h = (8.0 * m.scale).round().max(6.0) as u32;
                    widgets::progress_bar(
                        frame,
                        &cx.theme,
                        Rect::new(
                            m.margin as i32,
                            (y + text_h + 4) as i32,
                            w - 2 * m.margin,
                            bar_h,
                        ),
                        ratio,
                    );
                }
                y + m.touch
            } else {
                y
            }
        } else if matches!(self.mode, Mode::Wenku(..)) && self.searching {
            let level = if let Mode::Wenku(_, l) = self.mode {
                l as usize
            } else {
                0
            };
            let q = if let Mode::Wenku(q, _) = &self.mode {
                q.as_str()
            } else {
                ""
            };
            if !self.editing {
                let inner_w = w - 2 * m.margin;
                let cell_gap = (m.margin / 4).max(8);
                let level_w = (inner_w as f32 * 0.34).round() as u32;
                let bar_w = inner_w.saturating_sub(level_w + cell_gap);
                search_bar(
                    cx,
                    frame,
                    Rect::new(m.margin as i32, y as i32, bar_w, m.touch),
                    q,
                    "点按输入文库关键词",
                    10,
                    29,
                );
                select_button(
                    cx,
                    frame,
                    Rect::new(
                        (m.margin + bar_w + cell_gap) as i32,
                        y as i32,
                        level_w,
                        m.touch,
                    ),
                    WENKU_LEVELS[level.min(6)],
                    11,
                    !self.loading,
                );
                y + m.touch + gap
            } else {
                select_button(
                    cx,
                    frame,
                    Rect::new(m.margin as i32, y as i32, w - 2 * m.margin, m.touch),
                    &format!("分级：{}", WENKU_LEVELS[level.min(6)]),
                    11,
                    !self.loading,
                );
                y + m.touch + gap
            }
        } else if matches!(self.mode, Mode::Wenku(..)) {
            let level = if let Mode::Wenku(_, l) = self.mode {
                l as usize
            } else {
                0
            };
            let q = if let Mode::Wenku(q, _) = &self.mode {
                q.as_str()
            } else {
                ""
            };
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
                Rect::new(m.margin as i32, y as i32, w - 2 * m.margin, m.touch),
                &["Web小说", "文库小说", "排行"],
                1,
                60_000,
            );
            let y2 = y + m.touch + gap / 2;
            let bar_h = (m.touch as f32 * 0.92).round() as u32;
            let inner_w = w - 2 * m.margin;
            let cell_gap = (m.margin / 4).max(8);
            let level_w = (inner_w as f32 * 0.34).round() as u32;
            let bar_w = inner_w.saturating_sub(level_w + cell_gap);
            search_bar(
                cx,
                frame,
                Rect::new(m.margin as i32, y2 as i32, bar_w, bar_h),
                q,
                "搜索文库小说…",
                10,
                29,
            );
            select_button(
                cx,
                frame,
                Rect::new(
                    (m.margin + bar_w + cell_gap) as i32,
                    y2 as i32,
                    level_w,
                    bar_h,
                ),
                WENKU_LEVELS[level.min(6)],
                11,
                !self.loading,
            );
            y2 + bar_h + gap
        } else if matches!(self.mode, Mode::Comments(..)) {
            button(
                cx,
                frame,
                Rect::new(m.margin as i32, y as i32, w - 2 * m.margin, m.touch),
                "发表评论",
                10,
                !self.loading,
            );
            y + m.touch + gap
        } else if matches!(self.mode, Mode::Favorites(..)) {
            y
        } else if matches!(self.mode, Mode::Rank(..)) {
            let fields: Vec<u8> = if let Mode::Rank(p, _) = &self.mode {
                if rank_options(p, self.rank_type).1.is_empty() {
                    vec![1, 2]
                } else {
                    vec![0, 1, 2]
                }
            } else {
                vec![]
            };
            let n = fields.len().max(1) as u32;
            let height = m.option_h();
            let inner_w = w - 2 * m.margin;
            let cell_gap = (m.margin / 4).max(8);
            let total_gap = cell_gap * n.saturating_sub(1);
            let cw = inner_w.saturating_sub(total_gap) / n;
            for (i, field) in fields.iter().enumerate() {
                let (name, options, selected) = self.rank_choices(*field);
                let value = options.get(selected).map(String::as_str).unwrap_or("");
                let rx = (m.margin + i as u32 * (cw + cell_gap)) as i32;
                let rw = if i + 1 == fields.len() {
                    (w - m.margin) as i32 - rx
                } else {
                    cw as i32
                };
                option_button(
                    cx,
                    frame,
                    Rect::new(rx, y as i32, rw.max(1) as u32, height),
                    name,
                    value,
                    80 + *field as u32,
                );
            }
            y + height + gap
        } else if matches!(self.mode, Mode::History) {
            if !cx.app.repo.api.signed_in() {
                y
            } else {
                let inner_w = w - 2 * m.margin;
                let cell_gap = (m.margin / 3).max(10);
                let bw = (inner_w - cell_gap) / 2;
                let pause_label = match self.history_paused {
                    Some(true) => "恢复云端记录",
                    Some(false) => "暂停云端记录",
                    None => "暂停/恢复记录",
                };
                button(
                    cx,
                    frame,
                    Rect::new(m.margin as i32, y as i32, bw, m.touch),
                    pause_label,
                    10,
                    !self.loading,
                );
                button(
                    cx,
                    frame,
                    Rect::new((m.margin + bw + cell_gap) as i32, y as i32, bw, m.touch),
                    "清除历史",
                    11,
                    !self.loading,
                );
                y + m.touch + gap
            }
        } else {
            for (i, t) in actions.iter().enumerate() {
                button(
                    cx,
                    frame,
                    Rect::new((i as u32 * cell) as i32, y as i32, cell, m.touch),
                    t,
                    10 + i as u32,
                    !self.loading,
                );
            }
            if !self.items.is_empty() && !self.notice.is_empty() {
                label(
                    cx,
                    frame,
                    Rect::new(0, (y + m.touch) as i32, w, m.touch),
                    &self.notice,
                    true,
                );
            }
            y + m.touch * 2
        };
        let volume_catalog = self.book_catalog && matches!(self.mode, Mode::WenkuBook(_));
        let row_height = if volume_catalog {
            m.row_h()
        } else {
            m.row_h_cover()
        };
        if volume_catalog {
            self.rows =
                (cx.height.saturating_sub(list_top + m.pager_h()) / row_height).max(1) as usize;
            self.pages = self
                .items
                .len()
                .saturating_sub(1)
                .div_ceil(self.rows)
                .max(1);
            self.page = self.page.min(self.pages - 1);
        }
        let offset = if matches!(
            self.mode,
            Mode::WenkuBook(_) | Mode::Folders(..) | Mode::Rank(..)
        ) {
            self.page * self.rows + usize::from(volume_catalog)
        } else {
            0
        };
        if self.items.is_empty() {
            state_message(
                cx,
                frame,
                Rect::new(
                    0,
                    list_top as i32,
                    w,
                    cx.height.saturating_sub(
                        list_top
                            + m.pager_h()
                            + if self.tab().is_some() {
                                m.tab_bar_h()
                            } else {
                                0
                            },
                    ),
                ),
                if self.notice.is_empty() {
                    "暂无内容"
                } else {
                    &self.notice
                },
                if self.loading {
                    None
                } else if matches!(self.mode, Mode::History) && !cx.app.repo.api.signed_in() {
                    Some(("去登录", 99))
                } else {
                    Some(("重试", 98))
                },
            );
        }
        if !self.editing {
            for (i, item) in self.items.iter().skip(offset).take(self.rows).enumerate() {
                let rect = Rect::new(0, (list_top + i as u32 * row_height) as i32, w, row_height);
                if !item.cover.is_empty() {
                    let size = kn_ui::widgets::cover_slot(&m, rect);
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
                    let mut ink = kn_ui::widgets::Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    kn_ui::widgets::list_row_cover_badged(
                        &mut ink,
                        frame,
                        &cx.theme,
                        &m,
                        rect,
                        self.covers.get(&cover_key).and_then(|b| b.as_ref()),
                        &item.badge,
                        &item.title,
                        &item.subtitle,
                        "",
                    );
                    cx.hits.add(kn_ui::HitId(200 + i as u32), rect).long_press();
                } else if matches!(self.mode, Mode::Comments(..)) {
                    let side = m.margin as i32;
                    let text_w = (rect.w as i32 - 2 * side).max(1) as f32;
                    let author_h = (m.small * 1.25) as i32;
                    let body_h = (m.body * 1.3) as i32;
                    let gap = (m.small * 0.25) as i32;
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    let mut lines = widgets::wrap(&ink, &item.subtitle, m.body, text_w);
                    let truncated = lines.len() > 2;
                    lines.truncate(2);
                    if truncated {
                        if let Some(last) = lines.last_mut() {
                            last.push('…');
                            *last = ink.fit(last, m.body, text_w);
                        }
                    }
                    let total_h = author_h + gap + lines.len() as i32 * body_h;
                    let mut ty = rect.y + (rect.h as i32 - total_h) / 2;
                    let header_text = ink.fit(&item.title, m.small, text_w);
                    ink.text(frame, rect.x + side, ty, &header_text, m.small, cx.theme.muted);
                    ty += author_h + gap;
                    for line in &lines {
                        ink.text(frame, rect.x + side, ty, line, m.body, cx.theme.foreground);
                        ty += body_h;
                    }
                    frame.fill_rect(
                        Rect::new(
                            rect.x + side,
                            rect.bottom() - 1,
                            (rect.w as i32 - 2 * side).max(0) as u32,
                            1,
                        ),
                        cx.theme.mid,
                    );
                    cx.hits.add(HitId(200 + i as u32), rect);
                } else {
                    let mut title = item.title.as_str();
                    let abbreviated;
                    if volume_catalog {
                        // Keep the volume number at the end of long file names visible.
                        title = title.strip_suffix(".epub").or_else(|| title.strip_suffix(".EPUB")).unwrap_or(title);
                        // Site file names commonly end with the author and illustrator.
                        if let Some((name, credits)) = title.rsplit_once(" - ") {
                            if credits.contains(" & ") && !name.is_empty() {
                                title = name;
                            }
                        }
                        let ink = Ink {
                            fonts: cx.fonts,
                            glyphs: cx.glyphs,
                            chain: &cx.app.ui_fonts,
                        };
                        let width = w.saturating_sub(2 * m.margin) as f32;
                        if ink.width(title, m.body) > width {
                            let mut tail = "";
                            for (start, _) in title.char_indices().rev().take(14) {
                                let suffix = &title[start..];
                                if ink.width(suffix, m.body) > width * 0.40 {
                                    break;
                                }
                                tail = suffix;
                            }
                            let prefix = ink.fit(title, m.body, width - ink.width(tail, m.body) - 2.0);
                            abbreviated = format!("{prefix}{tail}");
                            title = &abbreviated;
                        }
                    }
                    row(
                        cx,
                        frame,
                        rect,
                        title,
                        &item.subtitle,
                        "",
                        Some(200 + i as u32),
                    );
                }
            }
            let bottom = if self.tab().is_some() {
                m.tab_bar_h()
            } else {
                0
            };
            if let Mode::Rank(p, _) = &self.mode {
                if p == "syosetu" {
                    let rect = Rect::new(
                        0,
                        cx.height.saturating_sub(bottom + m.pager_h()) as i32,
                        w,
                        m.pager_h(),
                    );
                    let mut ink = Ink {
                        fonts: cx.fonts,
                        glyphs: cx.glyphs,
                        chain: &cx.app.ui_fonts,
                    };
                    widgets::pager_with_label(
                        &mut ink,
                        frame,
                        cx.hits,
                        &cx.theme,
                        &m,
                        rect,
                        &format!("{}·{}/{}", self.rank_remote + 1, self.page + 1, self.pages),
                        self.page > 0 || self.rank_remote > 0,
                        self.page + 1 < self.pages || self.rank_remote + 1 < self.rank_source_pages,
                        HitId(2),
                        HitId(3),
                    );
                } else {
                    pager(cx, frame, self.page, self.pages, bottom);
                }
            } else {
                pager(cx, frame, self.page, self.pages, bottom);
            }
            if let Some(tab) = self.tab() {
                draw_tabs(cx, frame, tab);
            }
        } else {
            let h = TextEditor::height(&m);
            let editor_top = cx.height.saturating_sub(h);
            if matches!(self.mode, Mode::Wenku(..)) && self.searching && editor_top > list_top + gap {
                let history = cx.app.repo.store.search_history();
                draw_search_history(
                    cx,
                    frame,
                    Rect::new(0, list_top as i32, w, editor_top - list_top - gap / 2),
                    &history,
                    400,
                    420,
                );
            }
            let mut ink = kn_ui::widgets::Ink {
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
                Rect::new(0, editor_top as i32, w, h),
                "输入内容",
                if self.searching { "搜索" } else { "确定" },
            );
        }
        if let Some((tip, when)) = self.active_tip() {
            super::tips::show(cx, frame, tip, when);
        }
    }
}
