use super::*;
use std::io::Write;
fn temporary() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "novelink-v2-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}
#[cfg(any(windows, target_os = "android"))]
fn test_font() -> &'static std::path::Path {
    std::path::Path::new(if cfg!(windows) {
        "C:/Windows/Fonts/arial.ttf"
    } else {
        "/system/fonts/Roboto-Regular.ttf"
    })
}

fn synthetic_epub() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in [
        (
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/book.opf",
            r#"<package><metadata><title>合成测试书</title></metadata><manifest><item id="b" href="text/second.xhtml"/><item id="a" href="text/first.xhtml"/><item id="nav" properties="nav" href="nav.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#,
        ),
        (
            "OEBPS/nav.xhtml",
            r#"<html><body><nav><a href="text/first.xhtml">第一章</a><a href="text/second.xhtml">第二章</a></nav></body></html>"#,
        ),
        (
            "OEBPS/text/first.xhtml",
            r#"<html><body><p>译文甲</p><p style="opacity:0.4;">原文あ</p><p>未翻译的段落</p><img src="../images/插图.png"/></body></html>"#,
        ),
        (
            "OEBPS/text/second.xhtml",
            "<html><body><p>第二章</p></body></html>",
        ),
        ("OEBPS/images/插图.png", "synthetic-image"),
    ] {
        zip.start_file(name, zip::write::FileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
#[test]
fn epub_spine_labels_and_relative_images() {
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    let key = epub::import(&store, &"synthetic", &synthetic_epub(), "test.epub").unwrap();
    let book = epub::index(&store, &key).unwrap();
    assert_eq!(book.chapters[0].title, "第一章");
    assert_eq!(book.chapters[1].path, "OEBPS/text/second.xhtml");
    let doc = epub::document(&store, &key, "0").unwrap();
    let image = doc
        .blocks
        .iter()
        .find(|b| b.kind == kn_text::BlockKind::Image)
        .unwrap();
    assert_eq!(
        epub::image(&store, &image.source_url).unwrap(),
        b"synthetic-image"
    );
    assert_eq!(
        epub::chapter(&store, &key, "0").unwrap().next_id.as_deref(),
        Some("1")
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn epub_original_only_keeps_untranslated_paragraph() {
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    let key = epub::import(&store, &"synthetic", &synthetic_epub(), "test.epub").unwrap();
    store
        .write_cache(
            "epub-source",
            &key,
            &serde_json::json!({"human":false,"original":true,"translated":false}),
        )
        .unwrap();
    let doc = epub::document(&store, &key, "0").unwrap();
    let text = doc
        .blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<String>();
    assert!(text.contains("原文あ"));
    assert!(text.contains("未翻译的段落"));
    assert!(!text.contains("译文甲"));
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn translation_preference_and_original_are_independent() {
    let c:model::Chapter=serde_json::from_value(serde_json::json!({"titleJp":"title","paragraphs":["原文あ","<图片>https://example.com/i.png",""],"youdaoParagraphs":["有道","ignored",""],"gptParagraphs":["GPT","ignored",""]})).unwrap();
    let text = |p: &str, original, translated| {
        paragraphs::build_preferences(&c, p, original, translated)
            .blocks
            .into_iter()
            .map(|b| b.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(text("youdao", false, true)[0], "有道");
    assert_eq!(&text("gpt", true, true)[..2], &["GPT", "原文あ"]);
    assert_eq!(text("gpt", true, false)[0], "原文あ");
    let b = paragraphs::build_preferences(&c, "youdao", true, true);
    let original = b.blocks.iter().find(|b| b.path == "/jp/0").unwrap();
    assert!(original.spans.iter().all(|s| s.style.muted));
    assert_eq!(b.blocks[0].path, "/p/0");
    assert_eq!(
        b.blocks
            .iter()
            .filter(|b| b.kind == kn_text::BlockKind::Image)
            .count(),
        1
    );
}
#[test]
fn old_config_migrates_bilingual_without_losing_preferences() {
    let root = temporary();
    std::fs::write(
        root.join("config.toml"),
        "reading_mode = 'bilingual'\nfont_size = 52\n",
    )
    .unwrap();
    let c = store::Config::load(&root).unwrap();
    assert!(c.show_original && c.show_translation);
    assert_eq!(c.font_size, 52);
    c.save(&root).unwrap();
    assert!(store::Config::load(&root).unwrap().show_original);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn invalid_epub_does_not_publish_an_index() {
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    assert!(epub::import(&store, &"bad", b"<html>gateway</html>", "bad.epub").is_err());
    let key = model::NovelKey {
        provider_id: "epub".into(),
        novel_id: model::digest(&"bad"),
    };
    assert!(epub::index(&store, &key).is_err());
    assert_eq!(epub::unescape("%あ"), "%あ");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn epub_css_notes_encoding_and_root_images() {
    use std::io::Read;
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    let mut original = zip::ZipArchive::new(std::io::Cursor::new(synthetic_epub())).unwrap();
    let mut output = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..original.len() {
        let mut entry = original.by_index(i).unwrap();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        let replacement = match entry.name() {
            "OEBPS/nav.xhtml" => Some(
                r#"<!DOCTYPE html><html xmlns:epub="http://www.idpf.org/2007/ops"><nav epub:type="landmarks"><a href="text/first.xhtml">错误标题</a></nav><nav epub:type="toc"><a href="text/first.xhtml">正确目录</a></nav></html>"#,
            ),
            "OEBPS/text/first.xhtml" => Some(
                r##"<!DOCTYPE html><html xmlns:epub="http://www.idpf.org/2007/ops"><head><link rel="stylesheet" href="../theme.css"/></head><body><p class="center" style="font-weight:normal">正文<ruby>字<rt>じ</rt></ruby><a epub:type="noteref" href="../notes.xhtml#n1">注</a></p><p class="gone">隐藏文字</p><img src="/OEBPS/images/%E6%8F%92%E5%9B%BE%25%23.png"/></body></html>"##,
            ),
            _ => None,
        };
        output
            .start_file(entry.name(), zip::write::FileOptions::default())
            .unwrap();
        output
            .write_all(replacement.map(str::as_bytes).unwrap_or(&data))
            .unwrap();
    }
    for (name, data) in [
        ("OEBPS/theme.css", b"p {text-align:right;} .center {text-align:center;} p.center {font-weight:bold !important;} .gone {display:none;}".as_slice()),
        ("OEBPS/images/插图%#.png", b"image-body".as_slice()),
    ] {
        output.start_file(name, zip::write::FileOptions::default()).unwrap();
        output.write_all(data).unwrap();
    }
    output
        .start_file("OEBPS/notes.xhtml", zip::write::FileOptions::default())
        .unwrap();
    output.write_all(&[0xff, 0xfe]).unwrap();
    for unit in "<?xml version=\"1.0\" encoding=\"UTF-16\"?><html><body><aside id=\"n1\">跨文件注释</aside></body></html>".encode_utf16() {
        output.write_all(&unit.to_le_bytes()).unwrap();
    }
    let key = epub::import(
        &store,
        &"compatibility",
        &output.finish().unwrap().into_inner(),
        "compat.epub",
    )
    .unwrap();
    assert_eq!(
        epub::index(&store, &key).unwrap().chapters[0].title,
        "正确目录"
    );
    let doc = epub::document(&store, &key, "0").unwrap();
    let body = doc.blocks.iter().find(|b| b.text.contains("正文")).unwrap();
    assert_eq!(body.style.align, kn_text::style::Align::Center);
    assert!(body.spans.iter().any(|s| s.style.bold));
    assert!(body.spans.iter().any(|s| s.style.ruby));
    assert_eq!(doc.notes, vec!["跨文件注释"]);
    assert!(!doc.blocks.iter().any(|b| b.text.contains("隐藏文字")));
    let image = doc
        .blocks
        .iter()
        .find(|b| b.kind == kn_text::BlockKind::Image)
        .unwrap();
    assert_eq!(
        epub::image(&store, &image.source_url).unwrap(),
        b"image-body"
    );
    assert_eq!(epub::document(&store, &key, "0").unwrap().notes, doc.notes);
    // Pooled ZIP metadata must not survive replacement of the same logical volume.
    let replaced =
        epub::import(&store, &"compatibility", &synthetic_epub(), "compat.epub").unwrap();
    assert_eq!(replaced, key);
    assert!(epub::document(&store, &key, "0").unwrap().notes.is_empty());
    assert!(epub::import(&store, &"compatibility", b"broken", "compat.epub").is_err());
    assert!(epub::document(&store, &key, "0")
        .unwrap()
        .blocks
        .iter()
        .any(|b| b.text.contains("译文甲")));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn gateway_routes_every_service_and_encodes_nested_image_urls() {
    let g = gateway::Gateway::new("https://gateway.example/", "fixture-key-123456").unwrap();
    assert_eq!(g.route("https://n.novelia.cc/api/wenku/id/file/vol.epub?translations=gpt&translations=youdao","main").unwrap(),"https://gateway.example/main/api/wenku/id/file/vol.epub?translations=gpt&translations=youdao");
    assert_eq!(
        g.route("https://auth.novelia.cc/api/v1/auth/login", "auth")
            .unwrap(),
        "https://gateway.example/auth/api/v1/auth/login"
    );
    assert_eq!(
        g.route(
            "https://forum.novelia.cc/api/v1/external/comment/novel/id",
            "forum"
        )
        .unwrap(),
        "https://gateway.example/forum/api/v1/external/comment/novel/id"
    );
    let image = g
        .route("https://i.pximg.net/a.png?one=1&two=2", "image")
        .unwrap();
    let u = url::Url::parse(&image).unwrap();
    assert_eq!(
        u.query_pairs().collect::<Vec<_>>(),
        vec![("url".into(), "https://i.pximg.net/a.png?one=1&two=2".into())]
    );
    assert!(gateway::Gateway::new("http://public.example", "fixture-key-123456").is_err());
    assert!(gateway::Gateway::new("https://gateway.example/path", "fixture-key-123456").is_err());
    assert!(gateway::Gateway::new("https://gateway.example", "bad\r\nheader").is_err());
}

#[test]
fn epub_links_resolve_against_document_paths_even_in_tolerant_html() {
    let doc = kn_text::extract_document("<html><body><p>not well formed<img src='../images/a%23b.png'><img src='/OPS/root.png'></body>", "https://epub.invalid/OPS/text/c.xhtml", true);
    let urls: Vec<_> = doc
        .blocks
        .iter()
        .filter(|b| b.kind == kn_text::BlockKind::Image)
        .map(|b| b.source_url.as_str())
        .collect();
    assert_eq!(
        urls,
        vec![
            "https://epub.invalid/OPS/images/a%23b.png",
            "https://epub.invalid/OPS/root.png"
        ]
    );
}

#[test]
fn unified_directory_migration_preserves_active_settings_and_conflicts() {
    let temp = temporary();
    let old = temp.join("old");
    let app = temp.join("novelink");
    std::fs::create_dir_all(old.join("data/account")).unwrap();
    std::fs::create_dir_all(old.join("fonts")).unwrap();
    std::fs::create_dir_all(app.join("fonts")).unwrap();
    std::fs::write(old.join("config.toml"), b"reader_font='same.ttf'").unwrap();
    std::fs::write(app.join("config.toml"), b"default").unwrap();
    std::fs::write(
        old.join("data/account/session.json"),
        b"session-not-for-output",
    )
    .unwrap();
    std::fs::write(old.join("fonts/same.ttf"), b"old-font").unwrap();
    std::fs::write(app.join("fonts/same.ttf"), b"new-font").unwrap();
    assert!(migration::migrate(&old, &app).unwrap() > 0);
    assert!(!old.exists());
    assert_eq!(
        std::fs::read(app.join("config.toml")).unwrap(),
        b"reader_font='same.ttf'"
    );
    assert_eq!(
        std::fs::read(app.join("data/account/session.json")).unwrap(),
        b"session-not-for-output"
    );
    assert_eq!(
        std::fs::read(app.join("fonts/same.ttf")).unwrap(),
        b"new-font"
    );
    let record = std::fs::read_dir(app.join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        std::fs::read(record.join("conflicts/previous-source/fonts/same.ttf")).unwrap(),
        b"old-font"
    );
    assert_eq!(
        std::fs::read(record.join("conflicts/previous-target/config.toml")).unwrap(),
        b"default"
    );
    assert_eq!(migration::migrate(&old, &app).unwrap(), 0);
    assert!(migration::migrate(&app, &app).is_err());
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
#[cfg(windows)]
fn failed_migration_rolls_back_already_moved_files() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = temporary();
    let old = temp.join("old");
    let app = temp.join("app");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("a-first"), b"keep-first").unwrap();
    std::fs::write(old.join("z-busy"), b"keep-busy").unwrap();
    let busy = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(old.join("z-busy"))
        .unwrap();
    assert!(migration::migrate(&old, &app).is_err());
    assert_eq!(std::fs::read(old.join("a-first")).unwrap(), b"keep-first");
    assert!(!app.join("a-first").exists());
    drop(busy);
    assert!(migration::migrate(&old, &app).is_ok());
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn history_outbox_is_per_account_and_keeps_latest_chapter() {
    let temp = temporary();
    let store = store::Store::new(temp.clone(), "https://example.com");
    let key = model::NovelKey {
        provider_id: "syosetu".into(),
        novel_id: "book".into(),
    };
    history::enqueue(&store, "alice", &key, "chapter-1", 1).unwrap();
    history::enqueue(&store, "alice", &key, "chapter-2", 2).unwrap();
    history::enqueue(&store, "bob", &key, "chapter-9", 9).unwrap();
    for (user, chapter) in [("alice", "chapter-2"), ("bob", "chapter-9")] {
        let p = store.data_path(&format!("history-outbox-{}.json", model::digest(&user)));
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        assert_eq!(v.as_object().unwrap().len(), 1);
        assert_eq!(
            v.as_object().unwrap().values().next().unwrap()["chapter"],
            chapter
        );
    }
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn fallback_cover() {
    let image = covers::fallback((100, 150)).unwrap();
    assert!(image.width() > 0 && image.width() <= 100 && image.height() <= 150);
}

#[test]
fn queued_history_request_keeps_its_submitting_account() {
    let api=api::ApiClient::new("https://example.com",10).unwrap();
    {let mut s=api.session.lock().unwrap();s.username="alice".into();s.token="synthetic-alice".into();}
    let snapshot=api.account_snapshot();
    {let mut s=api.session.lock().unwrap();s.username="bob".into();s.token="synthetic-bob".into();}
    assert_eq!(snapshot.username(),"alice");assert_eq!(api.username(),"bob");
    assert!(snapshot.session_file.is_none());
}
#[test]
#[cfg(windows)]
fn inline_controls_render_as_spaces_and_fit_on_utf8_boundaries() {
    use kn_render::{Bitmap, FontStore, GlyphCache, TextStyle};
    let mut fonts = FontStore::new();
    let font = fonts.load_file(test_font()).unwrap();
    let chain = [font];
    let style = TextStyle { fonts: &chain, size_px: 24.0 };
    let mut glyphs = GlyphCache::new(1024 * 1024);
    let mut a = Bitmap::new(400, 50, 255);
    let mut b = a.clone();
    glyphs.draw_text(&fonts, &mut a, 4.0, 32.0, "ab\ncd\tEF\u{2028}gh", &style, 0);
    glyphs.draw_text(&fonts, &mut b, 4.0, 32.0, "ab cd EF gh", &style, 0);
    assert_eq!(a.data(), b.data());
    assert_eq!(fonts.measure("ab\ncd\tEF\u{2028}gh", &style), fonts.measure("ab cd EF gh", &style));
    for width in 0..200 { let _ = fonts.fit("ab\u{2028}中文ef", &style, width as f32); }
}

#[test]
#[cfg(windows)]
fn reader_font_is_reused_and_switch_drops_old_glyphs() {
    let root = temporary();
    std::fs::create_dir_all(root.join("fonts")).unwrap();
    for name in ["a.ttf", "b.ttf"] {
        std::fs::copy("C:/Windows/Fonts/arial.ttf", root.join("fonts").join(name)).unwrap();
    }
    let mut store = kn_render::FontStore::new();
    let mut glyphs = kn_render::GlyphCache::new(1024 * 1024);
    let mut cached = None;
    let (a, _) = fonts::select(&mut store, &root, "a.ttf", &[], &mut glyphs, &mut cached);
    let (b, _) = fonts::select(&mut store, &root, "a.ttf", &[], &mut glyphs, &mut cached);
    assert_eq!(a, b);
    let (c, _) = fonts::select(&mut store, &root, "b.ttf", &[], &mut glyphs, &mut cached);
    assert_ne!(a, c);
    assert_eq!(cached.unwrap().0, "b.ttf");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn epub_kobo_self_closing_script_does_not_escape_body_or_hide_cover() {
    let original=synthetic_epub();
    let mut input=zip::ZipArchive::new(std::io::Cursor::new(original)).unwrap();
    let mut output=zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..input.len() {
        let mut entry=input.by_index(i).unwrap();
        output.start_file(entry.name(),zip::write::FileOptions::default()).unwrap();
        if entry.name()=="OEBPS/text/first.xhtml" {
            output.write_all(br#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>INVISIBLE TITLE</title><script src="kobo.js"/><style>p {font-weight:bold}</style></head><body><script src="inline.js"/><p>VISIBLE BODY</p><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><image width="1443" height="2048" xlink:href="../images/cover.png"/></svg></body></html>"#).unwrap();
        } else {std::io::copy(&mut entry,&mut output).unwrap();}
    }
    let root=temporary();let store=store::Store::new(root.clone(),"https://example.com");
    let key=epub::import(&store,&"kobo-test",&output.finish().unwrap().into_inner(),"kobo.epub").unwrap();
    let doc=epub::document(&store,&key,"0").unwrap();
    let text=doc.blocks.iter().map(|b|b.text.as_str()).collect::<String>();
    assert_eq!(text,"VISIBLE BODY");
    assert!(doc.blocks.iter().any(|b|b.kind==kn_text::BlockKind::Image && b.source_url.starts_with("epub://")));
    let image=doc.blocks.iter().find(|b|b.kind==kn_text::BlockKind::Image).unwrap();
    assert_eq!((image.width,image.height),(1443,2048));
    assert!(doc.blocks.iter().flat_map(|b|&b.spans).any(|s|s.style.bold));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn reader_loads_custom_font_through_local_worker() {
    let root=temporary();std::fs::create_dir_all(root.join("fonts")).unwrap();
    std::fs::copy("C:/Windows/Fonts/arial.ttf",root.join("fonts/reader.ttf")).unwrap();
    let store=store::Store::new(root.clone(),"https://example.com");
    let key=epub::import(&store,&"async-font",&synthetic_epub(),"sample.epub").unwrap();
    let mut fonts=kn_render::FontStore::new();
    let ui=fonts.load_file(test_font()).unwrap();
    let config=store::Config{api_base_url:"https://example.com".into(),offline:true,operation_tips:false,welcome_skipped:true,reader_font:"reader.ttf".into(),..Default::default()};
    let app=Novelink::new(root.clone(),config,vec![ui],600,800,167).unwrap();
    let mut ui=kn_ui::Headless::new(app,fonts,600,800).unwrap();
    ui.push(Box::new(pages::reader::ReaderPage::new(key,"0".into())));
    ui.settle(std::time::Duration::from_secs(3));
    let _=ui.frame();
    assert_eq!(ui.app().reader_font_cache.as_ref().map(|p|p.0.as_str()),Some("reader.ttf"));
    let id=ui.app().reader_font_cache.as_ref().unwrap().1;
    ui.push(Box::new(pages::reader::ReaderPage::new(model::NovelKey{provider_id:"epub".into(),novel_id:"missing".into()},"0".into())));
    ui.settle(std::time::Duration::from_secs(1));
    assert_eq!(ui.app().reader_font_cache.as_ref().unwrap().1,id);
    drop(ui);std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn epub_navigation_preserves_fragments_and_old_spine_ids() {
    let original=synthetic_epub();
    let mut input=zip::ZipArchive::new(std::io::Cursor::new(original)).unwrap();
    let mut output=zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..input.len() {
        let mut entry=input.by_index(i).unwrap();
        output.start_file(entry.name(),zip::write::FileOptions::default()).unwrap();
        if entry.name()=="OEBPS/nav.xhtml" {
            output.write_all(br##"<html><body><nav xmlns:epub="http://www.idpf.org/2007/ops" epub:type="toc"><ol><li><a href="text/first.xhtml">First</a><ol><li><a href="text/first.xhtml#part-2">Second section</a></li></ol></li><li><a href="text/second.xhtml">Last</a></li></ol></nav></body></html>"##).unwrap();
        } else if entry.name()=="OEBPS/text/first.xhtml" {
            output.write_all(br#"<html><body><p>BEFORE</p><p id="part-2">TARGET</p><p>AFTER</p></body></html>"#).unwrap();
        } else {std::io::copy(&mut entry,&mut output).unwrap();}
    }
    let root=temporary();let store=store::Store::new(root.clone(),"https://example.com");
    let key=epub::import(&store,&"fragments",&output.finish().unwrap().into_inner(),"test.epub").unwrap();
    let mut book=epub::index(&store,&key).unwrap();
    assert_eq!(book.chapters.len(),2);assert_eq!(book.navigation.len(),3);
    assert_eq!(book.navigation[1].chapter_id,"0#part-2");assert_eq!(book.navigation[1].depth,1);
    let doc=epub::document(&store,&key,"0#part-2").unwrap();
    assert_eq!(doc.blocks.iter().find(|b|b.path=="/epub-anchor/part-2").unwrap().text,"TARGET");
    assert_eq!(doc.blocks[0].text,"BEFORE");
    assert_eq!(epub::chapter(&store,&key,"0#part-2").unwrap().title_jp,"Second section");
    // An index from a previous release upgrades without changing chapter IDs or progress paths.
    book.index_version=0;book.navigation.clear();store.write_cache("epub-index",&key,&book).unwrap();
    let migrated=epub::index(&store,&key).unwrap();assert_eq!(migrated.navigation.len(),3);
    assert_eq!(migrated.chapters[1].path,book.chapters[1].path);
    assert_eq!(epub::document(&store,&key,"0").unwrap().blocks[1].path,"/epub/1");
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(any(windows, target_os = "android"))]
fn modal_test_ui() -> (std::path::PathBuf,kn_ui::Headless<Novelink>) {
    offline_ui(600, 800)
}

#[cfg(any(windows, target_os = "android"))]
fn offline_ui(width: u32, height: u32) -> (std::path::PathBuf, kn_ui::Headless<Novelink>) {
    let root=temporary();let mut fonts=kn_render::FontStore::new();
    let font=fonts.load_file(test_font()).unwrap();
    let config=store::Config{api_base_url:"https://example.com".into(),offline:true,operation_tips:false,welcome_skipped:true,..Default::default()};
    let app=Novelink::new(root.clone(),config,vec![font],width,height,167).unwrap();
    let mut ui=kn_ui::Headless::new(app,fonts,width,height).unwrap();ui.settle(std::time::Duration::from_secs(1));
    (root,ui)
}
#[cfg(any(windows, target_os = "android"))]
fn tap_ui(ui:&mut kn_ui::Headless<Novelink>,x:i32,y:i32) {
    ui.input(&kn_platform::InputEvent::Gesture(kn_platform::Gesture{kind:kn_platform::GestureKind::Tap,start:(x,y),end:(x,y),duration_ms:60}));
}
#[test]
#[cfg(windows)]
fn comment_first_and_middle_lines_open_modal_over_thread() {
    let (root,mut ui)=modal_test_ui();
    ui.push(Box::new(pages::comments::Thread::new("test".into(),serde_json::json!({"id":1,"authorUsername":"someone","content":"line one\nline two\nline three\nline four","status":0}))));
    ui.settle(std::time::Duration::from_secs(1));
    let m=ui.app().metrics;let top=m.header_h()+m.margin;
    let before=ui.frame().0;
    for row in [0,1,3] {
        tap_ui(&mut ui,80,(top+(m.body*1.45*(row as f32+0.5)) as u32) as i32);
        let popup=ui.frame().0;
        assert_ne!(before.data(),popup.data(),"comment row {row} did not open actions");
        // The underlying header and the outside card region are preserved.
        assert_eq!(&before.data()[..600*m.header_h() as usize],&popup.data()[..600*m.header_h() as usize]);
        tap_ui(&mut ui,2,2);
        assert_eq!(before.data(),ui.frame().0.data());
    }
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[cfg(windows)]
fn navigation_does_not_wait_for_history_response() {
    use std::{io::{Read,Write},time::{Duration,Instant}};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base=format!("http://{}",listener.local_addr().unwrap());
    let (arrived_tx,arrived_rx)=std::sync::mpsc::channel();
    let (release_tx,release_rx)=std::sync::mpsc::channel();
    let server=std::thread::spawn(move || {
        let (mut stream,_)=listener.accept().unwrap();let mut buf=[0;4096];let _=stream.read(&mut buf);
        arrived_tx.send(()).unwrap();let _=release_rx.recv_timeout(Duration::from_secs(5));
        let body=r#"{"items":[],"total":0}"#;
        let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
    });
    let (root,mut ui)=modal_test_ui();
    ui.app().repo.api=api::ApiClient::new(&base,5).unwrap();
    {let mut s=ui.app().repo.api.session.lock().unwrap();s.username="test".into();s.token="synthetic-test".into();}
    ui.app().repo.offline = false;
    ui.push(Box::new(pages::cloud::CloudPage::root(
        pages::cloud::Mode::History,
    )));
    arrived_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let waiting = ui.frame().0;
    let at = Instant::now();
    tap_ui(&mut ui, 550, 775);
    let next = ui.frame().0;
    let elapsed = at.elapsed();
    let _ = release_tx.send(());
    server.join().unwrap();
    assert_ne!(
        waiting.data(),
        next.data(),
        "History swallowed intentional navigation"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "navigation waited for network: {elapsed:?}"
    );
    eprintln!("history blocked response: navigation {elapsed:?}");
    ui.settle(Duration::from_millis(200));
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn non_root_history_back_does_not_wait_for_response() {
    use std::{
        io::{Read, Write},
        sync::mpsc,
        time::{Duration, Instant},
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (arrived_tx, arrived_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = [0; 4096];
        let _ = stream.read(&mut bytes);
        arrived_tx.send(()).unwrap();
        let _ = release_rx.recv_timeout(Duration::from_secs(5));
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]"
        );
    });
    let (root, mut ui) = modal_test_ui();
    let base = format!("http://{addr}");
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    {
        let mut s = ui.app().repo.api.session.lock().unwrap();
        s.username = "tester".into();
        s.token = "synthetic".into();
    }
    ui.app().repo.offline = false;
    ui.push(Box::new(pages::cloud::CloudPage::new(
        pages::cloud::Mode::History,
    )));
    arrived_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let waiting = ui.frame().0;
    let at = Instant::now();
    tap_ui(&mut ui, 20, 20);
    let next = ui.frame().0;
    let elapsed = at.elapsed();
    let _ = release_tx.send(());
    server.join().unwrap();
    assert_ne!(
        waiting.data(),
        next.data(),
        "Non-root history swallowed back navigation"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "back navigation waited for network: {elapsed:?}"
    );
    ui.settle(Duration::from_millis(200));
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn press_feedback_does_not_request_full_page_render() {
    let (root,mut ui)=modal_test_ui();
    let pages:Vec<Box<dyn kn_ui::Page<Novelink>>>=vec![
        Box::new(pages::me::MePage::default()),
        Box::new(pages::settings::SettingsPage::new(ui.app())),
        Box::new(pages::library::LibraryPage::discover()),
        Box::new(pages::text::TextPage::new("Info","Body")),
    ];
    for page in pages {
        let id=page.id();ui.push(page);ui.settle(std::time::Duration::from_millis(50));let _=ui.frame();
        ui.input(&kn_platform::InputEvent::Gesture(kn_platform::Gesture{kind:kn_platform::GestureKind::Down,start:(250,400),end:(250,400),duration_ms:0}));
        assert!(!ui.frame().1,"{id:?} rendered the full page on press, before the actual tap");
    }
    drop(ui);std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[cfg(windows)]
fn cached_web_reader_bypasses_busy_network_workers() {
    use std::sync::{Arc,Mutex,Condvar};
    struct BlockNet(Arc<(Mutex<bool>,Condvar)>,std::sync::mpsc::Sender<()>);
    impl kn_ui::Page<Novelink> for BlockNet {
        fn id(&self)->kn_ui::PageId {kn_ui::PageId(998)}
        fn enter(&mut self,cx:&mut kn_ui::Cx<Novelink>,_:bool) {
            for _ in 0..3 {let gate=self.0.clone();let tx=self.1.clone();cx.spawn(move||{tx.send(()).unwrap();let (lock,cv)=&*gate;let ready=lock.lock().unwrap();let _guard=cv.wait_while(ready,|done| !*done).unwrap();});}
        }
        fn render(&mut self,_:&mut kn_ui::Cx<Novelink>,_:&mut kn_render::Bitmap) {}
        fn on_input(&mut self,_:&mut kn_ui::Cx<Novelink>,_:&kn_platform::InputEvent)->kn_ui::Transition<Novelink> {kn_ui::Transition::None}
    }
    let (root,mut ui)=modal_test_ui();std::fs::create_dir_all(root.join("fonts")).unwrap();std::fs::copy("C:/Windows/Fonts/arial.ttf",root.join("fonts/reader.ttf")).unwrap();ui.app().config.reader_font="reader.ttf".into();
    let key=model::NovelKey{provider_id:"syosetu".into(),novel_id:"perf-fixture".into()};
    let chapter:model::Chapter=serde_json::from_value(serde_json::json!({"titleJp":"Cached fixture","paragraphs":["Readable without network"]})).unwrap();
    ui.app().repo.store.write_cache("chapters",&(&key,"1"),&chapter).unwrap();
    let gate=Arc::new((Mutex::new(false),Condvar::new()));let(tx,rx)=std::sync::mpsc::channel();ui.push(Box::new(BlockNet(gate.clone(),tx)));
    for _ in 0..3 {rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();}
    ui.push(Box::new(pages::reader::ReaderPage::new(key,"1".into())));ui.settle(std::time::Duration::from_millis(300));
    let ready=ui.app().reader_font_cache.is_some();
    {let(lock,cv)=&*gate;*lock.lock().unwrap()=true;cv.notify_all();}
    ui.settle(std::time::Duration::from_secs(1));drop(ui);std::fs::remove_dir_all(root).unwrap();
    assert!(ready,"cached web chapter was queued behind unrelated stalled network requests");
}

#[test]
fn account_status_does_not_wait_for_login_network() {
    use std::{io::{Read, Write}, sync::mpsc, time::Duration};
    let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut api=api::ApiClient::new("https://example.com",3).unwrap();
    api.auth_base=format!("http://{}",listener.local_addr().unwrap());
    let (arrived_tx,arrived_rx)=mpsc::channel();
    let (release_tx,release_rx)=mpsc::channel();
    let server=std::thread::spawn(move || {
        let (mut stream,_)=listener.accept().unwrap();
        let mut bytes=[0;4096];let _=stream.read(&mut bytes);
        arrived_tx.send(()).unwrap();let _=release_rx.recv_timeout(Duration::from_secs(3));
        let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\nsynthetic");
    });
    let login_api=api.clone();
    let logout_api=api.clone();
    let login=std::thread::spawn(move || login_api.login("fixture", "fixture"));
    arrived_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let (read_tx,read_rx)=mpsc::channel();
    let status=std::thread::spawn(move || {read_tx.send((api.signed_in(),api.username())).unwrap();});
    let response=read_rx.recv_timeout(Duration::from_millis(200));
    // 新的退出必须立即完成，且随后返回的旧登录响应不能让账号复活。
    if response.is_ok() { logout_api.logout().unwrap(); }
    let _=release_tx.send(());server.join().unwrap();let login_result=login.join().unwrap();status.join().unwrap();
    assert!(response.is_ok(),"UI account status waited for an unrelated login HTTP response");
    assert!(login_result.is_err(),"old login overwrote a newer logout");
    assert!(!logout_api.signed_in());
}

#[test]
fn config_load_migrates_legacy_u64_tips_seen_and_preserves_string_keys() {
    let root=temporary();
    std::fs::write(root.join("config.toml"),"tips_seen = [30, 11, 58]\n").unwrap();
    let legacy=store::Config::load(&root).unwrap();
    assert_eq!(legacy.tips_seen,vec!["reader","search","comments"]);
    std::fs::write(root.join("config.toml"),"tips_seen = [\"shelf\", \"keyboard\"]\n").unwrap();
    let modern=store::Config::load(&root).unwrap();
    assert_eq!(modern.tips_seen,vec!["shelf","keyboard"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "android"))]
fn tips_modal_lifecycle_later_got_it_and_settings_reset() {
    let root=temporary();
    let mut fonts=kn_render::FontStore::new();
    let font=fonts.load_file(test_font()).unwrap();
    let config=store::Config{api_base_url:"https://example.com".into(),offline:true,operation_tips:true,welcome_skipped:true,..Default::default()};
    let app=Novelink::new(root.clone(),config.clone(),vec![font],1236,1648,300).unwrap();
    let mut ui=kn_ui::Headless::new(app,fonts,1236,1648).unwrap();
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(std::time::Duration::from_millis(200));
    let _=ui.frame();
    assert_eq!(ui.app().tip_open,Some("shelf"));

    let later=ui.hits().rect_of(kn_ui::HitId(u32::MAX-2)).unwrap();
    tap_ui(&mut ui,later.x+later.w as i32/2,later.y+later.h as i32/2);
    assert_eq!(ui.app().tip_open,None);
    assert!(ui.app().tips_later.contains("shelf"));
    assert!(!ui.app().config.tips_seen.iter().any(|k| k=="shelf"));
    drop(ui);

    // 模拟重启: tips_later 清空，「感觉会忘记」的提示再次弹出, 点「我知道了」持久化写入 config.toml。
    let reloaded=store::Config::load(&root).unwrap();
    let mut fonts2=kn_render::FontStore::new();
    let font2=fonts2.load_file(test_font()).unwrap();
    let app=Novelink::new(root.clone(),reloaded,vec![font2],1236,1648,300).unwrap();
    let mut ui=kn_ui::Headless::new(app,fonts2,1236,1648).unwrap();
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(std::time::Duration::from_millis(200));
    let _=ui.frame();
    assert_eq!(ui.app().tip_open,Some("shelf"));

    let ok=ui.hits().rect_of(kn_ui::HitId(u32::MAX-1)).unwrap();
    tap_ui(&mut ui,ok.x+ok.w as i32/2,ok.y+ok.h as i32/2);
    assert_eq!(ui.app().tip_open,None);
    assert!(ui.app().config.tips_seen.iter().any(|k| k=="shelf"));
    assert!(store::Config::load(&root).unwrap().tips_seen.iter().any(|k| k=="shelf"));

    // 设置里重开「操作提示」时同时清空 tips_seen 与 tips_later。
    // 保留旧版本的无效提示记录，确认重新开启后也不会出现旧弹窗。
    ui.app().tips_later.insert("keyboard");
    const TIPS_TOGGLE: kn_ui::HitId = kn_ui::HitId(100 + 4 + 2); // 显示组第 2 行
    let settings=Box::new(pages::settings::SettingsPage::new(ui.app()));
    ui.push(settings);
    let _=ui.frame();
    let disp=ui.hits().rect_of(kn_ui::HitId(11)).unwrap();
    tap_ui(&mut ui,disp.x+disp.w as i32/2,disp.y+disp.h as i32/2);
    let _=ui.frame();
    let toggle=ui.hits().rect_of(TIPS_TOGGLE).unwrap();
    tap_ui(&mut ui,toggle.x+toggle.w as i32/2,toggle.y+toggle.h as i32/2);
    assert!(!ui.app().config.operation_tips);
    let _=ui.frame();
    let toggle=ui.hits().rect_of(TIPS_TOGGLE).unwrap();
    tap_ui(&mut ui,toggle.x+toggle.w as i32/2,toggle.y+toggle.h as i32/2);
    assert!(ui.app().config.operation_tips);
    assert!(ui.app().config.tips_seen.is_empty());
    assert!(ui.app().tips_later.is_empty());
    ui.push(Box::new(pages::library::LibraryPage::discover()));
    ui.settle(std::time::Duration::from_millis(300));
    let _ = ui.frame();
    assert_eq!(ui.app().tip_open, None);
    let search = ui.hits().rect_of(kn_ui::HitId(20)).unwrap();
    tap_ui(&mut ui, search.x + 10, search.y + 10);
    let _ = ui.frame();
    assert_eq!(ui.app().tip_open, None);
    ui.push(Box::new(pages::cloud::CloudPage::root(pages::cloud::Mode::Wenku(String::new(), 0))));
    let _ = ui.frame();
    assert_eq!(ui.app().tip_open, None);
    drop(ui);std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn folder_long_press_opens_centered_choice_dialog() {
    let (root,mut ui)=modal_test_ui();
    {
        let mut s=ui.app().repo.api.session.lock().unwrap();
        s.username="u".into();
        s.token="tok".into();
    }
    ui.app().repo.store.write_cache("cloud",&("folders","u"),&serde_json::json!({"favoredWeb":[{"id":"f1","title":"默认收藏夹"}]})).unwrap();
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(std::time::Duration::from_millis(200));
    let _=ui.frame();
    let folder=ui.hits().rect_of(kn_ui::HitId(200)).unwrap();
    let (fx,fy)=(folder.x+folder.w as i32/2,folder.y+folder.h as i32/2);
    ui.input(&kn_platform::InputEvent::Gesture(kn_platform::Gesture{kind:kn_platform::GestureKind::Long,start:(fx,fy),end:(fx,fy),duration_ms:800}));
    let _=ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(710_000)).is_some(),"重命名收藏夹 option missing from centered Choice");
    assert!(ui.hits().rect_of(kn_ui::HitId(710_001)).is_some(),"删除收藏夹 option missing from centered Choice");
    assert!(ui.hits().rect_of(kn_ui::HitId(710_002)).is_some(),"取消 option missing from centered Choice");
    drop(ui);std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn web_discover_and_book_detail_render_default_cover() {
    use std::{
        io::{Read, Write},
        time::Duration,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("GET /api/novel/syosetu/n1234 ") {
                serde_json::json!({
                    "wenkuId": null,
                    "titleJp": "Test Web Novel",
                    "titleZh": "测试Web小说",
                    "authors": [{"name": "作者甲", "link": null}],
                    "type": "连载中",
                    "attentions": [],
                    "keywords": [],
                    "totalCharacters": 12000,
                    "introductionJp": "Intro",
                    "introductionZh": "简介内容",
                    "glossary": {},
                    "toc": [],
                    "visited": 1,
                    "syncAt": 0,
                    "favored": null,
                    "lastReadChapterId": null,
                    "jp": 0,
                    "baidu": 0,
                    "youdao": 0,
                    "gpt": 0,
                    "sakura": 0
                })
                .to_string()
            } else {
                serde_json::json!({
                    "items": [{
                        "providerId": "syosetu",
                        "novelId": "n1234",
                        "titleJp": "Test Web Novel",
                        "titleZh": "测试Web小说",
                        "authors": ["作者甲"],
                        "type": "连载中",
                        "attentions": [],
                        "keywords": [],
                        "total": 10,
                        "jp": 10,
                        "baidu": 0,
                        "youdao": 10,
                        "gpt": 0,
                        "sakura": 0
                    }],
                    "pageNumber": 1
                })
                .to_string()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });

    let matches_fallback = |frame: &kn_render::Bitmap, slot: kn_render::Rect| {
        let img = covers::fallback((slot.w, slot.h)).unwrap();
        let ox = slot.x + (slot.w as i32 - img.width() as i32) / 2;
        let oy = slot.y + (slot.h as i32 - img.height() as i32) / 2;
        let fw = frame.width() as usize;
        (0..img.height() as usize).all(|y| {
            let fy = (oy + y as i32) as usize;
            let row = y * img.width() as usize;
            (0..img.width() as usize).all(|x| {
                let fx = (ox + x as i32) as usize;
                frame.data()[fy * fw + fx] == img.data()[row + x]
            })
        })
    };

    let (root, mut ui) = modal_test_ui();
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    ui.app().repo.offline = false;

    ui.push(Box::new(pages::library::LibraryPage::discover()));
    ui.settle(Duration::from_millis(400));
    let _ = ui.frame();
    ui.settle(Duration::from_millis(400));
    let m = ui.app().metrics;
    let discover_frame = ui.frame().0;
    let row0 = ui.hits().rect_of(kn_ui::HitId(200)).unwrap();
    let slot0 = kn_ui::widgets::cover_slot(&m, row0);
    assert!(
        matches_fallback(&discover_frame, slot0),
        "web discover row did not render fallback default cover"
    );

    let key = model::NovelKey {
        provider_id: "syosetu".into(),
        novel_id: "n1234".into(),
    };
    ui.push(Box::new(pages::book::BookPage::new(key)));
    ui.settle(Duration::from_millis(400));
    ui.settle(Duration::from_millis(400));
    let w = (600_f32 * 0.26) as u32;
    let detail_slot = kn_render::Rect::new(
        m.margin as i32,
        m.header_h() as i32 + m.margin as i32 / 2,
        w,
        (w as f32 * 1.42) as u32,
    );
    let detail_frame = ui.frame().0;
    assert!(
        matches_fallback(&detail_frame, detail_slot),
        "web book detail page did not render fallback default cover"
    );

    drop(ui);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn shelf_removes_local_and_manage_tabs() {
    let (root, mut ui) = modal_test_ui();
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(60)).is_some(), "Web收藏 tab missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(61)).is_some(), "文库收藏 tab missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(23)).is_none(), "本地 tab should be removed");
    assert!(ui.hits().rect_of(kn_ui::HitId(62)).is_none(), "管理收藏 tab should be removed");
    assert!(ui.hits().rect_of(kn_ui::HitId(64)).is_some(), "signed-out shelf should offer login action");

    {
        let mut s = ui.app().repo.api.session.lock().unwrap();
        s.username = "u".into();
        s.token = "tok".into();
    }
    ui.app()
        .repo
        .store
        .write_cache(
            "cloud",
            &("folders", "u"),
            &serde_json::json!({
                "favoredWeb": [{"id": "w1", "title": "Web默认"}],
                "favoredWenku": [{"id": "k1", "title": "文库默认"}]
            }),
        )
        .unwrap();
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(23)).is_none());
    assert!(ui.hits().rect_of(kn_ui::HitId(62)).is_none());
    assert!(ui.hits().rect_of(kn_ui::HitId(64)).is_none());
    assert!(ui.hits().rect_of(kn_ui::HitId(200)).is_some(), "Web收藏 folder row missing");
    let wenku_tab = ui.hits().rect_of(kn_ui::HitId(61)).unwrap();
    tap_ui(
        &mut ui,
        wenku_tab.x + wenku_tab.w as i32 / 2,
        wenku_tab.y + wenku_tab.h as i32 / 2,
    );
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(200)).is_some(), "文库收藏 folder row missing");
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn gateway_image_failures_isolate_circuit_breaker_by_origin() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway_url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let response = if first_line.contains("dead%2Eexample") {
                "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            } else {
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            };
            stream.write_all(response.as_bytes()).unwrap();
        }
    });

    let mut client = api::ApiClient::new("https://n.novelia.cc", 5).unwrap();
    client
        .configure_gateway(true, &gateway_url, "fixture-key-123456")
        .unwrap();

    assert!(client.image("https://dead.example/1.png").is_err());
    assert!(client.image("https://dead.example/2.png").is_err());
    let blocked = client.image("https://dead.example/3.png").unwrap_err();
    assert!(
        blocked.contains("图片连接连续失败"),
        "expected per-origin image circuit breaker, got: {blocked}"
    );
    assert_eq!(client.image("https://ok.example/cover.png").unwrap(), b"ok");

    server.join().unwrap();
}

#[test]
#[cfg(windows)]
fn discover_shows_cache_then_refreshes_from_network() {
    use std::{
        io::{Read, Write},
        sync::mpsc,
        time::Duration,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (arrived2_tx, arrived2_rx) = mpsc::channel();
    let (release2_tx, release2_rx) = mpsc::channel();
    let make_page = |title: &str| {
        serde_json::json!({
            "items": [{
                "providerId": "syosetu",
                "novelId": "n1",
                "titleJp": title,
                "titleZh": title,
                "authors": ["作者甲"],
                "type": "连载中",
                "attentions": [],
                "keywords": [],
                "total": 10,
                "jp": 10,
                "baidu": 0,
                "youdao": 10,
                "gpt": 0,
                "sakura": 0
            }],
            "pageNumber": 1
        })
        .to_string()
    };
    let server = std::thread::spawn(move || {
        for idx in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            if idx == 1 {
                arrived2_tx.send(()).unwrap();
                let _ = release2_rx.recv_timeout(Duration::from_secs(5));
            }
            let body = make_page(if idx == 0 { "旧缓存书名" } else { "最新线上书名" });
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });

    let (root, mut ui) = modal_test_ui();
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    ui.app().repo.offline = false;

    // 首次进入发现页：写入列表缓存。
    ui.push(Box::new(pages::library::LibraryPage::discover()));
    ui.settle(Duration::from_millis(400));
    let _ = ui.frame();

    // 模拟重启或超过 2 秒请求合并窗口后再次进入发现页：应先显示磁盘缓存，并在后台主动请求刷新。
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    ui.push(Box::new(pages::library::LibraryPage::discover()));
    arrived2_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("Discover tab stayed on cache without refreshing from network");
    ui.settle(Duration::from_millis(100));
    let _ = ui.frame();
    let _ = release2_tx.send(());
    ui.settle(Duration::from_millis(400));
    let _ = ui.frame();

    let lists_dir = ui
        .app()
        .repo
        .store
        .cache_path("lists", &"probe")
        .parent()
        .unwrap()
        .to_path_buf();
    let cached_contents: String = std::fs::read_dir(&lists_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .collect();
    assert!(
        cached_contents.contains("最新线上书名"),
        "expected Discover cache to be updated, got: {cached_contents}"
    );

    drop(ui);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn book_detail_refreshes_cached_web_novel_from_network() {
    use std::{
        io::{Read, Write},
        time::Duration,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        let body = serde_json::json!({
            "wenkuId": null,
            "titleJp": "Novel",
            "titleZh": "小说",
            "authors": [{"name": "作者甲", "link": null}],
            "type": "连载中",
            "attentions": [],
            "keywords": [],
            "totalCharacters": 2000,
            "introductionJp": "Intro",
            "introductionZh": "简介",
            "glossary": {},
            "toc": [
                {"titleJp": "旧章节", "titleZh": "旧章节", "chapterId": "1", "createAt": 1},
                {"titleJp": "新章节", "titleZh": "新章节", "chapterId": "2", "createAt": 2}
            ],
            "visited": 1,
            "syncAt": 0,
            "favored": null,
            "lastReadChapterId": null,
            "jp": 2,
            "baidu": 0,
            "youdao": 2,
            "gpt": 0,
            "sakura": 0
        })
        .to_string();
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
    });

    let (root, mut ui) = modal_test_ui();
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    ui.app().repo.offline = false;

    let key = model::NovelKey {
        provider_id: "syosetu".into(),
        novel_id: "n9999".into(),
    };
    let stale: model::Novel = serde_json::from_value(serde_json::json!({
        "wenkuId": null,
        "titleJp": "Novel",
        "titleZh": "小说",
        "authors": [{"name": "作者甲", "link": null}],
        "type": "连载中",
        "attentions": [],
        "keywords": [],
        "totalCharacters": 1000,
        "introductionJp": "Intro",
        "introductionZh": "简介",
        "glossary": {},
        "toc": [{"titleJp": "旧章节", "titleZh": "旧章节", "chapterId": "1", "createAt": 1}],
        "visited": 1,
        "syncAt": 0,
        "favored": null,
        "lastReadChapterId": null,
        "jp": 1,
        "baidu": 0,
        "youdao": 1,
        "gpt": 0,
        "sakura": 0
    }))
    .unwrap();
    ui.app()
        .repo
        .store
        .write_cache("novels", &key, &stale)
        .unwrap();

    ui.push(Box::new(pages::book::BookPage::new(key.clone())));
    ui.settle(Duration::from_millis(500));
    let _ = ui.frame();

    let updated: model::Novel = ui
        .app()
        .repo
        .store
        .read_cache("novels", &key)
        .expect("cached novel missing");
    assert_eq!(updated.toc.len(), 2);
    assert_eq!(updated.toc[1].chapter_id.as_deref(), Some("2"));

    drop(ui);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn shelf_defaults_to_all_books_and_supports_folder_switcher_and_creation() {
    use std::{
        io::{Read, Write},
        time::Duration,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("GET /api/user/favored ") {
                serde_json::json!({
                    "favoredWeb": [{"id": "default", "title": "默认收藏夹"}],
                    "favoredWenku": []
                })
                .to_string()
            } else {
                serde_json::json!({
                    "pageNumber": 1,
                    "items": [{
                        "providerId": "syosetu",
                        "novelId": "n777",
                        "titleJp": "Test Shelf Book",
                        "titleZh": "书架直达测试小说",
                        "type": "连载中",
                        "total": 10,
                        "jp": 10,
                        "baidu": 0,
                        "youdao": 0,
                        "gpt": 0,
                        "sakura": 10
                    }]
                })
                .to_string()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });

    let (root, mut ui) = modal_test_ui();
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    {
        let mut s = ui.app().repo.api.session.lock().unwrap();
        s.username = "u".into();
        s.token = "tok".into();
    }
    ui.app().repo.offline = false;
    ui.push(Box::new(pages::library::LibraryPage::shelf()));
    ui.settle(Duration::from_millis(500));
    let _ = ui.frame();

    assert!(ui.hits().rect_of(kn_ui::HitId(65)).is_some(), "folder switcher missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(66)).is_some(), "sort switcher missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(67)).is_some(), "folder manage button missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(200)).is_some(), "direct book row missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(23)).is_none(), "removed local tab appeared");
    assert!(ui.hits().rect_of(kn_ui::HitId(62)).is_none(), "removed manage tab appeared");

    let manage = ui.hits().rect_of(kn_ui::HitId(67)).unwrap();
    tap_ui(&mut ui, manage.x + manage.w as i32 / 2, manage.y + manage.h as i32 / 2);
    let _ = ui.frame();
    let create_opt = ui.hits().rect_of(kn_ui::HitId(710_000)).unwrap();
    tap_ui(&mut ui, create_opt.x + create_opt.w as i32 / 2, create_opt.y + create_opt.h as i32 / 2);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(1000)).is_some(), "folder create editor did not open");

    drop(ui);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "android"))]
fn search_page_shows_persistent_bar_history_and_tap_outside_dismisses_keyboard() {
    let (root, mut ui) = modal_test_ui();
    ui.app().repo.store.push_search_history("异世界");
    ui.push(Box::new(pages::library::LibraryPage::search(String::new())));
    let _ = ui.frame();
    let bar = ui.hits().rect_of(kn_ui::HitId(20)).expect("persistent search bar missing");
    // Open editor + search history by tapping search bar.
    tap_ui(&mut ui, bar.x + bar.w as i32 / 2, bar.y + bar.h as i32 / 2);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(400)).is_some(), "search history chip missing");
    // Tapping empty space above the keyboard dismisses editing while restoring the persistent search bar.
    tap_ui(&mut ui, 550, 280);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(20)).is_some(), "persistent search bar missing after dismiss");

    ui.push(Box::new(pages::library::LibraryPage::search("史莱姆".into())));
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(20)).is_some(), "search bar missing with query");
    let clear = ui.hits().rect_of(kn_ui::HitId(29)).expect("search clear button missing");
    tap_ui(&mut ui, clear.x + clear.w as i32 / 2, clear.y + clear.h as i32 / 2);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(29)).is_none(), "clear button remained after clearing");

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "android"))]
fn reader_menu_exposes_quick_translation_and_bilingual_controls() {
    let (root, mut ui) = modal_test_ui();
    let key = model::NovelKey {
        provider_id: "syosetu".into(),
        novel_id: "n888".into(),
    };
    let novel: model::Novel = serde_json::from_value(serde_json::json!({
        "wenkuId": null,
        "titleJp": "Reader Test",
        "titleZh": "阅读菜单测试",
        "authors": [{"name": "作者", "link": null}],
        "type": "连载中",
        "attentions": [],
        "keywords": [],
        "totalCharacters": 100,
        "introductionJp": "Intro",
        "introductionZh": "简介",
        "glossary": {},
        "toc": [{"titleJp": "一", "titleZh": "第一章", "chapterId": "1", "createAt": 1}],
        "visited": 1,
        "syncAt": 0,
        "favored": null,
        "lastReadChapterId": null,
        "jp": 1,
        "baidu": 0,
        "youdao": 0,
        "gpt": 0,
        "sakura": 1
    }))
    .unwrap();
    let chapter: model::Chapter = serde_json::from_value(serde_json::json!({
        "titleJp": "一",
        "titleZh": "第一章",
        "novelTitleJp": "Reader Test",
        "novelTitleZh": "阅读菜单测试",
        "prevId": null,
        "nextId": null,
        "paragraphs": ["テスト本文"],
        "sakuraParagraphs": ["测试正文"]
    }))
    .unwrap();
    ui.app().repo.store.write_cache("novels", &key, &novel).unwrap();
    ui.app().repo.store.write_cache("chapters", &(&key, &"1".to_owned()), &chapter).unwrap();

    ui.push(Box::new(pages::reader::ReaderPage::new(key, "1".into())));
    ui.settle(std::time::Duration::from_millis(500));
    let _ = ui.frame();
    // Open reader chrome menu via center tap.
    tap_ui(&mut ui, 300, 400);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(30)).is_some(), "quick translation source button missing");
    let bilingual = ui.hits().rect_of(kn_ui::HitId(31)).expect("quick display mode button missing");
    tap_ui(&mut ui, bilingual.x + bilingual.w as i32 / 2, bilingual.y + bilingual.h as i32 / 2);
    let _ = ui.frame();
    let both = ui.hits().rect_of(kn_ui::HitId(710_001)).expect("bilingual choice option missing");
    tap_ui(&mut ui, both.x + both.w as i32 / 2, both.y + both.h as i32 / 2);
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();
    assert!(ui.app().config.show_original && ui.app().config.show_translation);

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn text_modal_uses_clean_frame_and_dismisses_on_outside_tap() {
    let (root, mut ui) = modal_test_ui();
    ui.push(Box::new(pages::me::MePage::default()));
    let before = ui.frame().0;

    let page = Box::new(pages::text::TextPage::new("注释", "测试注释正文内容"));
    assert_eq!(kn_ui::Page::wants_backdrop(page.as_ref()), kn_ui::Backdrop::CleanFrame);
    ui.push(page);
    let modal = ui.frame().0;
    assert_ne!(before.data(), modal.data());
    assert_eq!(before.data()[..600 * 10], modal.data()[..600 * 10], "clean backdrop top margin altered");

    // Tap inside card interior keeps modal open.
    tap_ui(&mut ui, 300, 400);
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(1)).is_some(), "inside tap closed TextPage unexpectedly");

    // Tap outside card closes modal and restores underlying page.
    tap_ui(&mut ui, 20, 20);
    let after = ui.frame().0;
    assert_eq!(before.data(), after.data(), "outside tap did not close TextPage");

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn favored_export_writes_sanitized_txt_and_json_files() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for expected in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(
                req.contains("GET /api/user/favored/export"),
                "unexpected request #{expected}: {req}"
            );
            let body = serde_json::json!({
                "version": 1,
                "exportedAt": "2026-12-05T12:00:00Z",
                "folders": [
                    {
                        "type": "web",
                        "id": "default",
                        "title": "轻文库/测试",
                        "novels": [
                            {
                                "providerId": "syosetu",
                                "novelId": "n100",
                                "title": "原名",
                                "titleZh": "导出测试Web"
                            }
                        ]
                    },
                    {
                        "type": "wenku",
                        "id": "empty-folder",
                        "title": "空收藏夹",
                        "novels": []
                    }
                ]
            })
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });

    let root = temporary();
    let client = api::ApiClient::new(&base, 5).unwrap();
    {
        let mut s = client.session.lock().unwrap();
        s.username = "u".into();
        s.token = "tok".into();
    }

    let json_name = crate::favored_export::export(&client, &root, Some("web"), Some("default"), true)
        .expect("json export failed");
    assert_eq!(json_name, "网络-轻文库_测试-2026-12-05.json");
    let json_text = std::fs::read_to_string(root.join("exports").join(&json_name)).unwrap();
    assert!(json_text.contains("导出测试Web"));
    assert!(json_text.contains("/novel/syosetu/n100"));

    let txt_name = crate::favored_export::export(&client, &root, None, None, false)
        .expect("txt export failed");
    assert_eq!(txt_name, "收藏夹备份-2026-12-05.txt");
    let txt_text = std::fs::read_to_string(root.join("exports").join(&txt_name)).unwrap();
    assert!(txt_text.contains("（空）"));
    assert!(txt_text.contains("导出测试Web"));
    assert!(txt_text.contains("/novel/syosetu/n100"));

    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn cloud_history_marks_updates_and_formats_read_time() {
    use std::{
        io::{Read, Write},
        time::Duration,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("GET /api/user/read-history/paused") {
                "false".to_string()
            } else {
                assert!(
                    req.contains("GET /api/user/read-history?"),
                    "unexpected history request: {req}"
                );
                serde_json::json!({
                    "pageNumber": 1,
                    "items": [{
                        "providerId": "syosetu",
                        "novelId": "n888",
                        "titleJp": "Updated Novel JP",
                        "titleZh": "已更新历史测试小说",
                        "type": "连载中",
                        "total": 20,
                        "jp": 20,
                        "baidu": 0,
                        "youdao": 0,
                        "gpt": 0,
                        "sakura": 20,
                        "lastReadAt": 1_700_000_000_i64,
                        "updateAt": 1_700_050_000_i64
                    }]
                })
                .to_string()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    });

    let (root, mut ui) = modal_test_ui();
    ui.app().repo.api = api::ApiClient::new(&base, 5).unwrap();
    {
        let mut s = ui.app().repo.api.session.lock().unwrap();
        s.username = "u".into();
        s.token = "tok".into();
    }
    ui.app().repo.offline = false;
    ui.push(Box::new(pages::cloud::CloudPage::root(
        pages::cloud::Mode::History,
    )));
    ui.settle(Duration::from_millis(500));
    let _ = ui.frame();

    assert!(ui.hits().rect_of(kn_ui::HitId(200)).is_some(), "history row missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(10)).is_some(), "pause toggle hit missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(11)).is_some(), "clear history hit missing");

    drop(ui);
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn history_tab_opens_cloud_history_directly_without_local_switcher() {
    let (root, mut ui) = modal_test_ui();
    let _ = ui.frame();
    let hist_tab = ui
        .hits()
        .rect_of(kn_ui::HitId(pages::TAB_BASE + 1))
        .expect("history tab hit missing");
    tap_ui(
        &mut ui,
        hist_tab.x + hist_tab.w as i32 / 2,
        hist_tab.y + hist_tab.h as i32 / 2,
    );
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();

    assert!(
        ui.hits().rect_of(kn_ui::HitId(68)).is_none(),
        "cloud/local history switcher HitId(68) should be removed"
    );
    assert!(
        ui.hits().rect_of(kn_ui::HitId(99)).is_some(),
        "signed-out cloud history should offer login HitId(99)"
    );
    assert!(ui.hits().rect_of(kn_ui::HitId(10)).is_none());

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(windows)]
fn discover_ranks_and_catalog_preserve_consistent_header_gap() {
    let (root, mut ui) = modal_test_ui();
    let expected_y = (ui.app().metrics.header_h() + ui.app().metrics.section_gap()) as i32;

    ui.push(Box::new(pages::library::LibraryPage::discover()));
    ui.settle(std::time::Duration::from_millis(200));
    let _ = ui.frame();
    let web_seg = ui.hits().rect_of(kn_ui::HitId(50)).expect("web segmented missing");
    assert_eq!(web_seg.y, expected_y, "discover segmented top gap mismatch");
    assert!(ui.hits().rect_of(kn_ui::HitId(20)).is_some(), "web search bar missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(22)).is_some(), "web sort select missing");
    assert!(ui.hits().rect_of(kn_ui::HitId(21)).is_some(), "web filter button missing");

    ui.push(Box::new(pages::ranks::RankCategories));
    let _ = ui.frame();
    let rank_seg = ui.hits().rect_of(kn_ui::HitId(50)).expect("rank segmented missing");
    assert_eq!(rank_seg.y, expected_y, "ranks segmented top gap mismatch");

    let key = model::NovelKey {
        provider_id: "syosetu".into(),
        novel_id: "cat1".into(),
    };
    let novel: model::Novel = serde_json::from_value(serde_json::json!({
        "titleJp": "目录间距测试",
        "authors": [],
        "type": "连载中",
        "attentions": [],
        "keywords": [],
        "totalCharacters": 100,
        "introductionJp": "",
        "introductionZh": "",
        "glossary": {},
        "toc": [{"titleJp": "第一章", "chapterId": "1"}],
        "visited": 0,
        "syncAt": 0,
        "jp": 1,
        "baidu": 0,
        "youdao": 0,
        "gpt": 0,
        "sakura": 0
    }))
    .unwrap();
    ui.push(Box::new(pages::book::BookPage::catalog(key, Some(novel))));
    let _ = ui.frame();
    let cat_seg = ui.hits().rect_of(kn_ui::HitId(70)).expect("catalog segmented missing");
    let sort_btn = ui.hits().rect_of(kn_ui::HitId(72)).expect("catalog sort button missing");
    assert_eq!(cat_seg.y, expected_y, "catalog segmented top gap mismatch");
    assert!(sort_btn.y >= expected_y, "catalog sort button flush against header");

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn epub_groups_untitled_color_pages_and_reads_image_dimensions() {
    let mut dark_png = Vec::new();
    kn_render::Bitmap::new(800, 1200, 0x40)
        .write_png(&mut dark_png)
        .unwrap();
    let mut white_png = Vec::new();
    kn_render::Bitmap::new(800, 1200, 0xff)
        .write_png(&mut white_png)
        .unwrap();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let entries: Vec<(&str, &[u8])> = vec![
        (
            "META-INF/container.xml",
            br#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#,
        ),
        (
            "OEBPS/book.opf",
            "<package><metadata><title>彩页分组测试</title></metadata><manifest><item id=\"c0\" href=\"text/cover.xhtml\"/><item id=\"c1\" href=\"text/color1.xhtml\"/><item id=\"c2\" href=\"text/blank.xhtml\"/><item id=\"ch1\" href=\"text/ch1.xhtml\"/><item id=\"il\" href=\"text/illust.xhtml\"/><item id=\"nav\" properties=\"nav\" href=\"nav.xhtml\"/><item id=\"i_dark\" href=\"images/dark.png\"/><item id=\"i_white\" href=\"images/white.png\"/></manifest><spine><itemref idref=\"c0\"/><itemref idref=\"c1\"/><itemref idref=\"c2\"/><itemref idref=\"ch1\"/><itemref idref=\"il\"/></spine></package>".as_bytes(),
        ),
        (
            "OEBPS/nav.xhtml",
            "<html><body><nav><ol><li><a href=\"text/cover.xhtml\">封面</a></li><li><a href=\"text/ch1.xhtml\">第一章</a></li></ol></nav></body></html>".as_bytes(),
        ),
        (
            "OEBPS/text/cover.xhtml",
            br#"<html><body><div><img src="../images/dark.png"/></div></body></html>"#,
        ),
        (
            "OEBPS/text/color1.xhtml",
            br#"<html><body><div><img src="../images/dark.png"/></div></body></html>"#,
        ),
        (
            "OEBPS/text/blank.xhtml",
            br#"<html><body><div><img src="../images/white.png"/></div></body></html>"#,
        ),
        (
            "OEBPS/text/ch1.xhtml",
            "<html><body><p>第一章正文段落</p></body></html>".as_bytes(),
        ),
        (
            "OEBPS/text/illust.xhtml",
            br#"<html><body><div><img src="../images/dark.png"/></div></body></html>"#,
        ),
        ("OEBPS/images/dark.png", dark_png.as_slice()),
        ("OEBPS/images/white.png", white_png.as_slice()),
    ];
    for (name, bytes) in entries {
        zip.start_file(name, zip::write::FileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    let epub_bytes = zip.finish().unwrap().into_inner();
    let key = epub::import(&store, &"color-pages", &epub_bytes, "test.epub").unwrap();
    let book = epub::index(&store, &key).unwrap();
    assert_eq!(book.chapters.len(), 2);
    assert_eq!(book.spine_map, vec![0, 0, 0, 1, 1]);
    assert_eq!(book.chapters[0].extra_paths.len(), 2);
    assert_eq!(book.chapters[1].extra_paths, vec!["OEBPS/text/illust.xhtml"]);

    let front = epub::document(&store, &key, "0").unwrap();
    assert_eq!(front.blocks.len(), 2, "blank white spacer should be omitted");
    assert!(front.blocks.iter().all(|b| b.full_page && b.width == 800 && b.height == 1200));

    let ch1 = epub::document(&store, &key, "1").unwrap();
    assert_eq!(ch1.blocks[0].text, "第一章正文段落");
    assert_eq!(ch1.blocks[1].kind, kn_text::BlockKind::Image);
    assert!(ch1.blocks[1].full_page);
    assert_eq!((ch1.blocks[1].width, ch1.blocks[1].height), (800, 1200));
    assert_eq!(epub::chapter(&store, &key, "4").unwrap().title_jp, "第一章");

    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "android"))]
fn local_books_lists_cached_epubs_only_and_deletes_single_book() {
    let (root, mut ui) = modal_test_ui();
    let store = ui.app().repo.store.clone();
    let epub_key = epub::import(&store, &"cached-book", &synthetic_epub(), "cached.epub").unwrap();
    let _txt_key = epub::import(&store, &"plain-txt", b"hello txt", "note.txt").unwrap();

    let listed = epub::list_cached(&store);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].key, epub_key);
    assert_eq!(listed[0].title, "合成测试书");

    ui.push(Box::new(pages::library::LibraryPage::local_books()));
    ui.settle(std::time::Duration::from_millis(300));
    let _ = ui.frame();
    assert!(ui.hits().rect_of(kn_ui::HitId(30)).is_none(), "import button should be removed");
    assert!(ui.hits().rect_of(kn_ui::HitId(200)).is_some(), "cached epub row missing");

    epub::delete_cached(&store, &epub_key).unwrap();
    assert!(epub::list_cached(&store).is_empty());
    assert!(!epub::file(&store, &epub_key).exists());

    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn android_upgrade_keeps_reading_settings_and_retires_device_options() {
    let root = temporary();
    let path = root.join("config.toml");
    std::fs::write(&path, r#"
font_size = 46
night = true
show_original = true
lock_pin="obsolete"
sleep_cover = true
ui_refresh_mode = "classic"
landscape = true
future_preference = 42
"#).unwrap();
    let config = store::Config::load(&root).unwrap();
    assert!(config.night && config.show_original);
    assert_eq!(config.font_size, 46);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("future_preference"));
    for name in ["lock_pin", "sleep_cover", "ui_refresh_mode", "landscape"] {
        assert!(!text.contains(name));
    }
    assert_eq!(store::Config::load(&root).unwrap().font_size, 46);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn downloaded_volume_matches_reader_preferences_and_real_files() {
    let root = temporary();
    let store = store::Store::new(root.clone(), "http://localhost");
    let mut config = store::Config::default();
    let identity = ("book", "v1", false, &config.translation, config.show_original, config.show_translation);
    let key = epub::import(&store, &identity, &synthetic_epub(), "v1.epub").unwrap();
    store.write_cache("epub-source", &key, &serde_json::json!({"novel":"book","volume":"v1"})).unwrap();
    let cached = |config: &store::Config| pages::cloud::has_local_volume(&store, config, "book", "v1", false);
    assert!(cached(&config));
    config.show_original = !config.show_original;
    assert!(!cached(&config));
    config.show_original = !config.show_original;
    std::fs::remove_file(epub::file(&store, &key)).unwrap();
    assert!(!cached(&config));
    assert!(store.read_cache::<serde_json::Value>("epub-source", &key).is_some());
    epub::delete_cached(&store, &key).unwrap();
    assert!(store.read_cache::<serde_json::Value>("epub-source", &key).is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(any(windows, target_os = "android"))]
fn offline_color_epub_uses_normal_reader_gestures() {
    use std::time::Duration;
    let (root, mut ui) = modal_test_ui();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let jpg = include_bytes!("../../kn-render/tests/data/color.jpg");
    let webp = include_bytes!("../../kn-render/tests/data/color.webp");
    let as_page = |bytes: &[u8]| {
        let image = kn_render::decode_color(bytes, None).unwrap().resize(700, 1100);
        let mut png = Vec::new();
        image.write_png(&mut png).unwrap();
        png
    };
    let first_png = as_page(jpg);
    let second_png = as_page(webp);
    let entries: [(&str, &[u8]); 5] = [
        ("META-INF/container.xml", br#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#),
        ("book.opf", br#"<package><metadata><title>Color</title></metadata><manifest><item id="p" href="p.xhtml"/><item id="a" href="a.png"/><item id="b" href="b.png"/></manifest><spine><itemref idref="p"/></spine></package>"#),
        ("p.xhtml", br#"<html><body><img src="a.png"/><img src="b.png"/><p>Normal text</p></body></html>"#),
        ("a.png", &first_png),
        ("b.png", &second_png),
    ];
    for (name, bytes) in entries {
        zip.start_file(name, zip::write::FileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let data = zip.finish().unwrap().into_inner();
    let store = ui.app().repo.store.clone();
    let key = epub::import(&store, &"gesture-fixture", &data, "test.epub").unwrap();
    let doc = epub::document(&store, &key, "0").unwrap();
    let mut count = 0;
    for block in doc.blocks.iter().filter(|b| b.kind == kn_text::BlockKind::Image) {
        let bitmap = ui.app().repo.image(&block.source_url, (400, 500)).unwrap();
        assert!(bitmap.is_color());
        count += 1;
    }
    assert_eq!(count, 2);
    ui.push(Box::new(pages::reader::ReaderPage::new(key, "0".into())));
    let draw = |ui: &mut kn_ui::Headless<Novelink>| {
        ui.settle(Duration::from_secs(2));
        ui.frame().0
    };
    let first = draw(&mut ui);
    assert!(first.is_color());
    assert!(ui.hits().rect_of(kn_ui::HitId(800_000)).is_none());
    tap_ui(&mut ui, 300, 400);
    let _ = draw(&mut ui);
    assert!(ui.hits().rect_of(kn_ui::HitId(11)).is_some());
    tap_ui(&mut ui, 300, 400);
    let _ = draw(&mut ui);
    tap_ui(&mut ui, 510, 400);
    let second = draw(&mut ui);
    assert!(second.is_color());
    assert_ne!(first.rgb_row(400), second.rgb_row(400));
    tap_ui(&mut ui, 90, 400);
    let back = draw(&mut ui);
    assert_eq!(first.rgb_row(400), back.rgb_row(400));
    ui.input(&kn_platform::InputEvent::Gesture(kn_platform::Gesture {
        kind: kn_platform::GestureKind::SwipeLeft, start: (520, 400), end: (100, 400), duration_ms: 150,
    }));
    let swiped = draw(&mut ui);
    assert_eq!(second.rgb_row(400), swiped.rgb_row(400));
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

// Android 单独运行每个用例可用 VmHWM 对比峰值。固定窗口使不同设备可比。
#[cfg(target_os = "android")]
fn report_peak_rss() {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|s| s.starts_with("VmHWM:")) {
            println!("{line}");
        }
    }
}

#[test]
#[cfg(target_os = "android")]
fn text_page_cache_stays_grayscale() {
    let (root, mut ui) = offline_ui(1072, 1364);
    let store = ui.app().repo.store.clone();
    let text = (0..600).map(|i| format!("Paragraph {i}. An offline book for testing line breaks and paging.\n")).collect::<String>();
    let book = epub::import(&store, &"plain-book", text.as_bytes(), "read.txt").unwrap();
    ui.push(Box::new(pages::reader::ReaderPage::new(book, "0".into())));
    let mut previous = None;
    for _ in 0..10 {
        ui.settle(std::time::Duration::from_secs(2));
        let frame = ui.frame().0;
        assert!(!frame.is_color());
        if let Some(old) = previous {
            assert!(frame.diff_bbox(&old).is_some(), "text page did not advance");
        }
        previous = Some(frame);
        tap_ui(&mut ui, 960, 700);
    }
    report_peak_rss();
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(target_os = "android")]
fn grid_pages_load_only_visible_cached_covers() {
    let (root, mut ui) = offline_ui(1072, 1364);
    let store = ui.app().repo.store.clone();
    let username = ui.app().repo.api.username();
    let mut png = Vec::new();
    kn_render::decode_color(include_bytes!("../../kn-render/tests/data/color.jpg"), None)
        .unwrap().resize(400, 600).write_png(&mut png).unwrap();
    for page in 0..10 {
        let mut items = Vec::new();
        for column in 0..6 {
            let id = format!("book-{page}-{column}");
            let url = format!("https://example.invalid/{id}.png");
            let path = store.cache_path("images", &url).with_extension("img");
            crate::store::atomic_write(&path, &png, false).unwrap();
            items.push(serde_json::json!({"id":id, "titleZh":id, "cover":url}));
        }
        if page == 9 {
            items.truncate(2);
            items[1]["cover"] = serde_json::Value::Null;
        }
        for size in [5, 6] {
            let path = format!("wenku?page={page}&pageSize={size}&level=0&query=");
            store.write_cache("cloud", &(&path, &username), &serde_json::json!({"items":items, "pageNumber":10})).unwrap();
        }
    }
    ui.push(Box::new(pages::cloud::CloudPage::root(pages::cloud::Mode::Wenku(String::new(), 0))));
    let click = |ui: &mut kn_ui::Headless<Novelink>, id| {
        let r = ui.hits().rect_of(kn_ui::HitId(id)).unwrap();
        tap_ui(ui, r.x + r.w as i32 / 2, r.y + r.h as i32 / 2);
    };
    let wait = std::time::Duration::from_secs(2);
    ui.settle(wait);
    let _ = ui.frame();
    click(&mut ui, 13);
    for page in 0..10 {
        ui.settle(wait);
        let _ = ui.frame();
        ui.settle(wait);
        assert!(ui.frame().0.is_color());
        let count = if page == 9 { 2 } else { 6 };
        for i in 0..count {
            assert!(ui.hits().rect_of(kn_ui::HitId(200 + i)).is_some());
        }
        assert!(ui.hits().rect_of(kn_ui::HitId(200 + count)).is_none());
        if page < 9 {
            click(&mut ui, 3);
        }
    }
    report_peak_rss();
    drop(ui);
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(any(windows, target_os = "android"))]
mod ui_regressions {
    use super::*;
    use kn_platform::{InputEvent, Gesture, GestureKind};
    use kn_ui::{Headless, HitId};
    use serde_json::json;

    fn render(ui: &mut Headless<Novelink>) {
        ui.settle(std::time::Duration::from_millis(600));
        let _ = ui.frame();
    }

    fn press(ui: &mut Headless<Novelink>, id: u32, long: bool) {
        render(ui);
        let rect = ui.hits().rect_of(HitId(id)).unwrap_or_else(|| panic!("missing control {id}"));
        let pos = (rect.x + rect.w as i32 / 2, rect.y + rect.h as i32 / 2);
        ui.input(&InputEvent::Gesture(Gesture {
            kind: if long { GestureKind::Long } else { GestureKind::Tap },
            start: pos, end: pos, duration_ms: if long { 800 } else { 60 },
        }));
        render(ui);
    }

    #[test]
    fn network_ime_hide_and_direct_switch_persist_fields() {
        let (root, mut ui) = offline_ui(1072,1364);
        let page = pages::settings::SettingsPage::new(ui.app());
        ui.push(Box::new(page));
        press(&mut ui,13,false);
        press(&mut ui,106,false);
        let url = "https://proxy.example.com";
        ui.input(&InputEvent::Editor(kn_platform::EditorText::new(url,url.len())));
        press(&mut ui,110,false);
        assert_eq!(ui.app().config.gateway_url,url);
        let key = "example-test-key-only";
        ui.input(&InputEvent::Editor(kn_platform::EditorText::new(key,key.len())));
        ui.input(&InputEvent::ImeHidden);
        render(&mut ui);
        assert_eq!(ui.app().config.gateway_key,key);
        press(&mut ui,106,false);
        press(&mut ui,10,false);
        assert!(ui.hits().rect_of(HitId(101)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn volume(store:&store::Store, id:&str, name:&str) -> model::NovelKey {
        let key=epub::import(store,&(id,name),&synthetic_epub(),name).unwrap();
        store.write_cache("epub-source",&key,&json!({"novel":id,"volume":name,"human":true})).unwrap();
        key
    }

    #[test]
    fn uncollected_volumes_group_delete_cancel_and_disappear() {
        let (root,mut ui)=offline_ui(1072,1364);
        let store=ui.app().repo.store.clone();
        let a=volume(&store,"a","1.epub");
        let b=volume(&store,"a","2.epub");
        store.write_cache("cloud",&("wenku/a",""),&json!({"titleZh":"A","volumeZh":["1.epub","2.epub","3.epub"]})).unwrap();
        ui.push(Box::new(pages::library::LibraryPage::shelf()));
        press(&mut ui,61,false);
        assert!(ui.hits().rect_of(HitId(201)).is_none());
        press(&mut ui,200,true);
        press(&mut ui,710000,false);
        assert!(ui.hits().rect_of(HitId(202)).is_some());
        press(&mut ui,200,false);
        press(&mut ui,710001,false);
        press(&mut ui,710001,false);
        assert!(!epub::file(&store,&a).exists());
        assert!(epub::file(&store,&b).exists());
        for confirm in [0,1] {
            press(&mut ui,201,false);
            press(&mut ui,710001,false);
            press(&mut ui,710000+confirm,false);
            assert_eq!(epub::file(&store,&b).exists(),confirm==0);
        }
        press(&mut ui,1,false);
        assert!(ui.hits().rect_of(HitId(200)).is_none());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn collected_wenku_offers_management_without_local_files() {
        let (root,mut ui)=offline_ui(1072,1364);
        let store=ui.app().repo.store.clone();
        {
            let mut session=ui.app().repo.api.session.lock().unwrap();
            session.token="fake".into();
            session.username="tester".into();
        }
        let _b=volume(&store,"b","1.epub");
        store.write_cache("cloud",&("wenku-all-v1","tester","update"),
            &json!({"items":[{"id":"a","title":"Cloud A"},{"id":"b","title":"Cloud B"}]})).unwrap();
        store.write_cache("cloud",&("wenku/a","tester"),&json!({"volumeZh":["1.epub"]})).unwrap();
        ui.push(Box::new(pages::library::LibraryPage::shelf()));
        press(&mut ui,61,false);
        assert!(ui.hits().rect_of(HitId(201)).is_some());
        assert!(ui.hits().rect_of(HitId(202)).is_none());
        press(&mut ui,200,true);
        press(&mut ui,710002,false);
        assert!(ui.hits().rect_of(HitId(200)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn volume_catalog_pages_through_loaded_rows_in_both_directions() {
        let (root, mut ui) = offline_ui(600, 800);
        let m = ui.app().metrics;
        let rows = (800 - m.header_h() - m.section_gap() - m.pager_h()) / m.row_h();
        let volumes: Vec<_> = (1..=2 * rows).map(|i| format!("Vol-{i}.epub")).collect();
        let store = ui.app().repo.store.clone();
        let key = ("wenku/many", ui.app().repo.api.username());
        store.write_cache("cloud", &key, &json!({
            "titleZh": "多卷测试", "volumeZh": volumes,
            "volumeJp": [{"volumeId": "last.epub"}]
        })).unwrap();
        ui.push(Box::new(pages::cloud::CloudPage::new(
            pages::cloud::Mode::WenkuBook("many".into()),
        )));
        press(&mut ui, 40, false);
        // A page turn must use the loaded list, even if the cache changes.
        store.write_cache("cloud", &key, &json!({"volumeZh": []})).unwrap();
        let check = |ui: &Headless<Novelink>, count, prev, next| {
            let enabled = |id| {
                let r = ui.hits().rect_of(HitId(id)).unwrap();
                ui.hits().at(kn_render::Point {
                    x: r.x + r.w as i32 / 2,
                    y: r.y + r.h as i32 / 2,
                }) == Some(HitId(id))
            };
            assert_eq!((enabled(2), enabled(3)), (prev, next));
            assert!(ui.hits().rect_of(HitId(200 + count - 1)).is_some());
            assert!(ui.hits().rect_of(HitId(200 + count)).is_none());
        };
        check(&ui, rows, false, true);
        press(&mut ui, 3, false);
        check(&ui, rows, true, true);
        press(&mut ui, 3, false);
        check(&ui, 1, true, false);
        press(&mut ui, 3, false);
        check(&ui, 1, true, false);
        press(&mut ui, 2, false);
        check(&ui, rows, true, true);
        press(&mut ui, 2, false);
        check(&ui, rows, false, true);
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reader_catalog_controls_share_size_and_sort_chapters() {
        for (provider, width, height) in [("syosetu", 600, 800), ("epub", 1072, 1364)] {
            let (root, mut ui) = offline_ui(width, height);
            let key = model::NovelKey { provider_id: provider.into(), novel_id: "test".into() };
            let novel = serde_json::from_value(json!({
                "titleJp": "Test", "authors": [], "attentions": [], "keywords": [],
                "introductionJp": "", "glossary": {}, "visited": 0, "syncAt": 0,
                "jp": 2, "youdao": 0, "gpt": 0, "sakura": 0,
                "toc": [{"titleJp":"A","chapterId":"1"}, {"titleJp":"B","chapterId":"2"}]
            })).unwrap();
            ui.push(Box::new(pages::book::BookPage::catalog(key, Some(novel))));
            render(&mut ui);
            for reversed in [false, true] {
                if reversed {
                    press(&mut ui, 72, false);
                }
                let [toc, marks, sort] = [70, 71, 72].map(|id| ui.hits().rect_of(HitId(id)).unwrap());
                for r in [marks, sort] {
                    assert_eq!((r.y, r.w, r.h), (toc.y, toc.w, toc.h));
                }
                assert_eq!(marks.x - toc.right(), sort.x - marks.right());
            }
            press(&mut ui, 200, false);
            assert_eq!(ui.app().reader_jump.as_deref(), Some("2"));
            drop(ui);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn last_volume_opens_from_its_page_and_back_keeps_that_page() {
        use kn_platform::KeyCode;
        let (root, mut ui) = offline_ui(600, 800);
        let m = ui.app().metrics;
        let rows = (800 - m.header_h() - m.section_gap() - m.pager_h()) / m.row_h();
        let mut volumes: Vec<_> = (1..=2 * rows).map(|i| format!("Vol-{i}.epub")).collect();
        volumes.push("last.epub".into());
        let store = ui.app().repo.store.clone();
        let config = &ui.app().config;
        let identity = ("many", "last.epub", true, &config.translation,
                        config.show_original, config.show_translation);
        epub::import(&store, &identity, &synthetic_epub(), "last.epub").unwrap();
        store.write_cache("cloud", &("wenku/many", ui.app().repo.api.username()),
                          &json!({"titleZh": "多卷测试", "volumeZh": volumes})).unwrap();
        ui.push(Box::new(pages::cloud::CloudPage::new(
            pages::cloud::Mode::WenkuBook("many".into()),
        )));
        press(&mut ui, 40, false);
        ui.input(&InputEvent::Key { code: KeyCode::PageForward, pressed: true });
        render(&mut ui);
        ui.input(&InputEvent::Gesture(Gesture {
            kind: GestureKind::SwipeLeft, start: (500, 380), end: (100, 380), duration_ms: 200,
        }));
        render(&mut ui);
        assert!(ui.hits().rect_of(HitId(201)).is_none());
        press(&mut ui, 200, false);
        ui.input(&InputEvent::Key { code: KeyCode::Menu, pressed: true });
        render(&mut ui);
        press(&mut ui, 11, false);
        assert!(ui.hits().rect_of(HitId(72)).is_some());
        press(&mut ui, 1, false);
        // Close the reader menu if it is still open, then leave the reader.
        if ui.hits().rect_of(HitId(11)).is_some() {
            ui.input(&InputEvent::Key { code: KeyCode::Back, pressed: true });
        }
        ui.input(&InputEvent::Key { code: KeyCode::Back, pressed: true });
        let _ = ui.frame();
        render(&mut ui);
        assert!(ui.hits().rect_of(HitId(200)).is_some());
        assert!(ui.hits().rect_of(HitId(201)).is_none());
        press(&mut ui, 2, false);
        assert!(ui.hits().rect_of(HitId(201)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn open_wenku_shelf_detail(ui: &mut Headless<Novelink>) {
        ui.push(Box::new(pages::library::LibraryPage::shelf()));
        press(ui, 61, false);
        press(ui, 200, false);
        let buttons = [42, 40, 10, 11].map(|id| {
            ui.hits().rect_of(HitId(id)).unwrap_or_else(|| panic!("missing detail action {id}"))
        });
        for pair in buttons.windows(2) {
            assert_eq!(pair[0].y, pair[1].y);
            assert_eq!(pair[0].w, pair[1].w);
            assert!(pair[0].right() < pair[1].x);
        }
    }

    #[test]
    fn wenku_shelf_local_opens_detail_and_lists_undownloaded_volumes() {
        let (root, mut ui) = offline_ui(600, 800);
        let store = ui.app().repo.store.clone();
        volume(&store, "a", "1.epub");
        store.write_cache("cloud", &("wenku/a", ""), &json!({
            "titleZh":"A", "volumeZh":["1.epub", "2.epub"]
        })).unwrap();
        open_wenku_shelf_detail(&mut ui);
        press(&mut ui, 40, false);
        assert!(ui.hits().rect_of(HitId(201)).is_some());
        press(&mut ui, 1, false);
        press(&mut ui, 42, false);
        ui.input(&InputEvent::Key { code: kn_platform::KeyCode::Menu, pressed: true });
        render(&mut ui);
        press(&mut ui, 11, false);
        assert!(ui.hits().rect_of(HitId(72)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wenku_shelf_offline_without_detail_keeps_downloads_accessible() {
        let (root, mut ui) = offline_ui(1072, 1364);
        let store = ui.app().repo.store.clone();
        volume(&store, "a", "1.epub");
        volume(&store, "a", "2.epub");
        open_wenku_shelf_detail(&mut ui);
        press(&mut ui, 40, false);
        assert!(ui.hits().rect_of(HitId(201)).is_some());
        press(&mut ui, 201, false);
        ui.input(&InputEvent::Key { code: kn_platform::KeyCode::Menu, pressed: true });
        render(&mut ui);
        press(&mut ui, 11, false);
        assert!(ui.hits().rect_of(HitId(72)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wenku_shelf_favorite_keeps_remove_confirmation_and_resume() {
        let (root, mut ui) = offline_ui(1072, 1364);
        let store = ui.app().repo.store.clone();
        {
            let mut session = ui.app().repo.api.session.lock().unwrap();
            session.token = "fake".into();
            session.username = "tester".into();
        }
        volume(&store, "a", "1.epub");
        store.write_cache("cloud", &("wenku-all-v1", "tester", "update"),
            &json!({"items":[{"id":"a","title":"A","favored":"default"}]})).unwrap();
        store.write_cache("cloud", &("wenku/a", "tester"),
            &json!({"volumeZh":["1.epub"],"favored":"default"})).unwrap();
        open_wenku_shelf_detail(&mut ui);
        press(&mut ui, 10, false);
        assert!(ui.hits().rect_of(HitId(710001)).is_some());
        press(&mut ui, 710000, false);
        assert!(ui.hits().rect_of(HitId(42)).is_some());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wenku_shelf_downloads_another_volume_without_favoriting() {
        use std::io::{BufRead, BufReader};
        let (root, mut ui) = offline_ui(600, 800);
        let store = ui.app().repo.store.clone();
        volume(&store, "a", "1.epub");
        store.write_cache("cloud", &("wenku/a", ""), &json!({
            "titleZh":"A", "volumeZh":["1.epub", "2.epub"]
        })).unwrap();
        open_wenku_shelf_detail(&mut ui);
        press(&mut ui, 40, false);

        // Serve only the requested download, with no account or external network.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        ui.app().repo.api.base = format!("http://{}", listener.local_addr().unwrap());
        ui.app().repo.offline = false;
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            let mut input = BufReader::new(&stream);
            input.read_line(&mut request).unwrap();
            for line in input.lines() {
                if line.unwrap().is_empty() { break; }
            }
            let data = synthetic_epub();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/epub+zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                   data.len()).unwrap();
            stream.write_all(&data).unwrap();
            request
        });
        press(&mut ui, 201, false);
        ui.settle(std::time::Duration::from_secs(3));
        assert!(pages::cloud::has_local_volume(&store, &ui.app().config, "a", "2.epub", true));
        let request = server.join().unwrap();
        assert!(request.starts_with("GET /files-wenku/a/2%2Eepub "), "{request}");
        assert!(!ui.app().repo.api.signed_in());
        ui.app().repo.offline = true;
        ui.input(&InputEvent::Key { code: kn_platform::KeyCode::Back, pressed: true });
        render(&mut ui);
        assert!(ui.hits().rect_of(HitId(201)).is_some());
        press(&mut ui, 1, false);
        press(&mut ui, 11, false);
        assert!(ui.hits().rect_of(HitId(10)).is_some());
        assert!(ui.hits().rect_of(HitId(42)).is_none());
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wenku_shelf_resumes_latest_chapter_and_offers_folders_for_local_book() {
        let (root, mut ui) = offline_ui(1072, 1364);
        let store = ui.app().repo.store.clone();
        {
            let mut session = ui.app().repo.api.session.lock().unwrap();
            session.token = "fake".into();
            session.username = "tester".into();
        }
        for (name, chapter, time) in [("1.epub", "1", 20), ("2.epub", "0", 10)] {
            let key = volume(&store, "a", name);
            store.update_entry(&key, "A", |entry| {
                entry.progress = Some(store::Progress {
                    chapter_id: chapter.into(), path: String::new(), offset: 0,
                    updated_at: time, chapter_title: String::new(), page: 1, pages: 1,
                });
            }).unwrap();
        }
        store.write_cache("cloud", &("wenku/a", "tester"),
            &json!({"titleZh":"A","volumeZh":["1.epub","2.epub"]})).unwrap();
        store.write_cache("cloud", &("user/favored", "tester"),
            &json!({"favoredWenku":[{"id":"default","title":"默认收藏夹"}]})).unwrap();
        open_wenku_shelf_detail(&mut ui);
        press(&mut ui, 10, false);
        assert!(ui.hits().rect_of(HitId(200)).is_some());
        press(&mut ui, 1, false);
        press(&mut ui, 42, false);
        ui.input(&InputEvent::Key { code: kn_platform::KeyCode::Menu, pressed: true });
        render(&mut ui);
        // Only the last chapter of the more recently read volume has a previous
        // chapter and no next chapter.
        for (id, enabled) in [(10, true), (12, false)] {
            let r = ui.hits().rect_of(HitId(id)).unwrap();
            let center = kn_render::Point { x: r.x + r.w as i32 / 2, y: r.y + r.h as i32 / 2 };
            assert_eq!(ui.hits().at(center) == Some(HitId(id)), enabled);
        }
        drop(ui);
        std::fs::remove_dir_all(root).unwrap();
    }
}
