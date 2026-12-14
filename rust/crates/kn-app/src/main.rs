//! Novelink Android 入口。
//! Android 通过 JNI 启动。命令行仅供开发机预览。
mod profile;

use novelink_app::{
    pages,
    store::{self, Config},
    Novelink,
};
use kn_render::{FontId, FontStore};
use std::{path::Path, time::Duration};

fn load_fonts(fonts: &mut FontStore, config: &Config, root: &Path) -> Result<Vec<FontId>, String> {
    let started = std::time::Instant::now();
    let mut paths: Vec<std::path::PathBuf> = config
        .font_paths
        .iter()
        .map(|p| {
            let p = Path::new(p);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                root.join(p)
            }
        })
        .collect();
    // Android 的系统中文字体（只列常见路径；不存在就跳过，由应用内字体兜底）。
    paths.extend(
        [
            "/system/fonts/NotoSansCJK-Regular.ttc",
            "/system/fonts/NotoSansSC-Regular.otf",
            "/system/fonts/NotoSansHans-Regular.otf",
            "/system/fonts/DroidSansFallback.ttf",
            "/system/fonts/SourceHanSans-Regular.ttc",
            // 开发机预览
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/simhei.ttf",
        ]
        .iter()
        .map(std::path::PathBuf::from),
    );
    let mut chain = vec![];
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if !path.exists() {
            continue;
        }
        if !seen.insert(path.canonicalize().unwrap_or_else(|_| path.clone())) {
            continue;
        }
        match fonts.load_file(&path) {
            Ok(font) => chain.push(font),
            Err(e) => log::warn!("[font] {}: {e}", path.display()),
        }
    }
    let primary_available = !chain.is_empty();
    // 内置的符号/emoji 兜底字体永远接在链尾。
    for bytes in [
        include_bytes!("../data/KinNovelSymbols.ttf").as_slice(),
        include_bytes!("../data/NotoEmoji-subset.ttf").as_slice(),
    ] {
        chain.push(
            fonts
                .load_static(bytes)
                .map_err(|e| format!("内置字体加载失败: {e}"))?,
        );
    }
    if !primary_available {
        return Err("找不到字体，请在 config.toml 的 font_paths 中配置中文字体".into());
    }
    for ch in ['あ', 'ア', '漢'] {
        let supported = chain.iter().any(|font| fonts.has_char(*font, ch));
        if !supported {
            log::warn!("[font] 缺少基础字形: {ch}");
        } else {
            log::debug!("[font] {ch}: supported=true");
        }
    }
    let (heap, backed) = fonts.backing_bytes();
    log::info!(
        "[font] loaded={} heap_bytes={heap} file_or_static_bytes={backed} elapsed_ms={:.1}",
        chain.len(),
        started.elapsed().as_secs_f64() * 1000.
    );
    Ok(chain)
}

fn start_page(args: &[String]) -> Option<Box<dyn kn_ui::Page<Novelink>>> {
    let key = |i: usize| novelink_app::model::NovelKey {
        provider_id: args[i + 1].clone(),
        novel_id: args[i + 2].clone(),
    };
    if let Some(i) = args
        .iter()
        .position(|s| s == "--read")
        .filter(|i| args.len() > i + 3)
    {
        Some(Box::new(pages::reader::ReaderPage::new(
            key(i),
            args[i + 3].clone(),
        )))
    } else if let Some(i) = args
        .iter()
        .position(|s| s == "--book")
        .filter(|i| args.len() > i + 2)
    {
        Some(Box::new(pages::book::BookPage::new(key(i))))
    } else if let Some(i) = args
        .iter()
        .position(|s| s == "--wenku")
        .filter(|i| args.len() > i + 1)
    {
        Some(Box::new(pages::cloud::CloudPage::new(
            pages::cloud::Mode::WenkuBook(args[i + 1].clone()),
        )))
    } else if args.iter().any(|s| s == "--discover") {
        Some(Box::new(pages::library::LibraryPage::discover()))
    } else {
        None
    }
}

/// 开发机上的无设备渲染快照（`--preview`），不依赖任何 Kindle 硬件。
fn preview(
    args: &[String],
    root: std::path::PathBuf,
    config: Config,
    output: &str,
) -> Result<(), String> {
    let mut fonts = FontStore::new();
    let chain = load_fonts(&mut fonts, &config, &root)?;
    let app = Novelink::new(
        root,
        config,
        chain,
        1236,
        1648,
        300,
    )?;
    let settings = args
        .iter()
        .any(|s| s == "--settings")
        .then(|| pages::settings::SettingsPage::new(&app));
    let mut headless = kn_ui::Headless::new(app, fonts, 1236, 1648).map_err(|e| e.to_string())?;
    if let Some(page) = settings {
        headless.push(Box::new(page));
    }
    if let Some(page) = start_page(args) {
        headless.push(page);
    }
    headless.settle(Duration::from_secs(5));
    for i in 0..args.len() {
        let kind = match args[i].as_str() {
            "--tap" | "--tap-hit" => Some(kn_platform::GestureKind::Tap),
            "--swipe-left" => Some(kn_platform::GestureKind::SwipeLeft),
            "--swipe-right" => Some(kn_platform::GestureKind::SwipeRight),
            "--swipe-down" => Some(kn_platform::GestureKind::SwipeDown),
            _ => None,
        };
        if let Some(kind) = kind {
            let (x, y) = if args[i] == "--tap-hit" {
                let id = args
                    .get(i + 1)
                    .ok_or("--tap-hit 需要命中 ID")?
                    .parse::<u32>()
                    .map_err(|_| "无效命中 ID")?;
                let _ = headless.frame();
                let r = headless
                    .hits()
                    .rect_of(kn_ui::HitId(id))
                    .ok_or_else(|| format!("页面上不存在命中 {id}"))?;
                (r.x + r.w as i32 / 2, r.y + r.h as i32 / 2)
            } else if kind == kn_platform::GestureKind::Tap {
                let value = args.get(i + 1).ok_or("--tap 需要 X,Y")?;
                let (x, y) = value.split_once(',').ok_or("--tap 需要 X,Y")?;
                (
                    x.parse().map_err(|_| "无效 X")?,
                    y.parse().map_err(|_| "无效 Y")?,
                )
            } else {
                (800, 800)
            };
            headless.input(&kn_platform::InputEvent::Gesture(kn_platform::Gesture {
                kind,
                start: (x, y),
                end: (x, y),
                duration_ms: 100,
            }));
            headless.settle(Duration::from_secs(3));
        }
    }
    let _ = headless.frame();
    headless.settle(Duration::from_secs(3));
    let (frame, _) = headless.frame();
    if output.to_ascii_lowercase().ends_with(".png") {
        let mut file = std::io::BufWriter::new(std::fs::File::create(output).map_err(|e| e.to_string())?);
        frame.write_png(&mut file).map_err(|e| e.to_string())?;
        use std::io::Write;
        file.flush().map_err(|e| e.to_string())?;
    } else {
        use std::io::Write;
        let mut file = std::fs::File::create(output).map_err(|e| e.to_string())?;
        write!(file, "P5\n{} {}\n255\n", frame.width(), frame.height())
            .map_err(|e| e.to_string())?;
        for y in 0..frame.height() {
            file.write_all(frame.row(y)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|s| s == "--help") {
        println!(
            "Novelink (Android)\n  \
             设备入口：由 Android 的 MainActivity 通过 JNI 启动，无需命令行。\n  \
             开发机预览：--preview OUT.png [--discover | --book PROVIDER NOVEL | \
             --read PROVIDER NOVEL CHAPTER | --wenku NOVEL] [--settings] [--offline] \
             [--tap X,Y | --tap-hit ID | --swipe-left | --swipe-right | --swipe-down]\n  \
             数据目录：NOVELINK_HOME（Android 上由 Activity 的 filesDir 注入）"
        );
        return Ok(());
    }
    let root = store::root_dir();
    let mut config = Config::load(&root)?;
    if args.iter().any(|s| s == "--offline") {
        config.offline = true;
    }
    if let Some(i) = args.iter().position(|s| s == "--profile-epub") {
        return profile::run(
            args.get(i + 1).ok_or("--profile-epub 需要本地 EPUB 路径")?,
            root,
            config,
        );
    }
    if let Some(i) = args.iter().position(|s| s == "--preview") {
        return preview(
            &args,
            root,
            config,
            args.get(i + 1).ok_or("--preview 需要输出文件名")?,
        );
    }
    // Android 上没有命令行启动路径。
    Err("Novelink 是 Android 应用：请通过 Android 启动器打开，或用 --preview 在开发机上预览。".into())
}

fn main() {
    novelink_app::logging::init();
    if let Err(e) = run() {
        log::error!("[novelink] {e}");
        std::process::exit(1);
    }
}
