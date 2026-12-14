pub mod account;
pub mod api;
pub mod comment_format;
mod cover_cache;
pub mod covers;
pub mod crash;
pub mod epub;
pub mod favored_export;
pub mod fonts;
pub mod formatting;
pub mod gateway;
pub mod history;
pub mod images;
pub mod logging;
pub mod migration;
pub mod model;
mod net_cache;
pub mod pages;
pub mod paragraphs;
pub mod progress;
pub mod repository;
pub mod stats;
pub mod store;
#[cfg(test)]
mod tests;
pub mod tz;
pub mod update;

use kn_render::FontId;
use kn_ui::{widgets::Metrics, App, Page, Theme};
use repository::Repository;
use store::{Config, Store};

pub struct Novelink {
    pub startup_notice: Option<String>,
    pub progress_writer: progress::Writer,
    pub config: Config,
    pub repo: Repository,
    pub ui_fonts: Vec<FontId>,
    pub reader_font_cache: Option<(String, FontId)>,
    pub metrics: Metrics,
    pub dpi: u32,
    pub reader_jump: Option<String>,
    pub discover_query: Option<api::ListQuery>,
    pub reader_anchor: Option<(String, usize)>,
    pub history_syncing: bool,
    pub history_status: String,
    pub tips_later: std::collections::HashSet<&'static str>,
    pub tip_open: Option<&'static str>,
    /// 启动时的自动更新检查是否已发起（每个进程只查一次）。
    pub update_checked: bool,
    /// 后台检查回来、还没提示给用户的新版本。
    pub update_ready: Option<update::Release>,
}
impl Novelink {
    pub fn new(
        root: std::path::PathBuf,
        config: Config,
        ui_fonts: Vec<FontId>,
        width: u32,
        height: u32,
        dpi: u32,
    ) -> Result<Self, String> {
        let mut api =
            api::ApiClient::new(&config.api_base_url, config.timeout_secs)?;
        let store = Store::new(root, &api::normalize_base(&config.api_base_url)?);
        api.configure_session(
            &config.auth_base_url,
            &config.forum_base_url,
            store.data_path("session.json"),
        )?;
        api.configure_gateway(
            config.gateway_enabled,
            &config.gateway_url,
            &config.gateway_key,
        )?;
        let repo = Repository {
            api,
            store,
            offline: config.offline,
        };
        Ok(Self {
            startup_notice: None,
            progress_writer: progress::Writer::new()?,
            config,
            repo,
            ui_fonts,
            reader_font_cache: None,
            metrics: Metrics::for_screen(width, height),
            dpi,
            reader_jump: None,
            discover_query: None,
            reader_anchor: None,
            history_syncing: false,
            history_status: String::new(),
            tips_later: Default::default(),
            tip_open: None,
            update_checked: false,
            update_ready: None,
        })
    }
    pub fn save_config(&self) -> Result<(), String> {
        self.config.save(&self.repo.store.root)
    }
    /// 设置页替换仓储，已排队任务仍使用原快照；新请求和缓存切换到新端点。
    pub fn apply_config(&mut self, config: Config) -> Result<(), String> {
        let mut api =
            api::ApiClient::new(&config.api_base_url, config.timeout_secs)?;
        api.configure_gateway(
            config.gateway_enabled,
            &config.gateway_url,
            &config.gateway_key,
        )?;
        config.save(&self.repo.store.root)?;
        let store = if api.base == self.repo.api.base {
            self.repo.store.clone()
        } else {
            Store::new(
                self.repo.store.root.clone(),
                &api::normalize_base(&config.api_base_url)?,
            )
        };
        api.configure_session(
            &config.auth_base_url,
            &config.forum_base_url,
            store.data_path("session.json"),
        )?;
        if api.base == self.repo.api.base && api.auth_base == self.repo.api.auth_base {
            api.session = self.repo.api.session.clone();
            api.session_file = self.repo.api.session_file.clone();
        }
        self.repo = Repository {
            api,
            store,
            offline: config.offline,
        };
        self.config = config;
        Ok(())
    }
}
impl App for Novelink {
    fn draw_toast(
        &self,
        frame: &mut kn_render::Bitmap,
        fonts: &kn_render::FontStore,
        glyphs: &mut kn_render::GlyphCache,
        text: &str,
    ) {
        let bottom =
            frame.height() as i32 - self.metrics.tab_bar_h() as i32 - self.metrics.margin as i32 / 2;
        let mut ink = kn_ui::widgets::Ink {
            fonts,
            glyphs,
            chain: &self.ui_fonts,
        };
        kn_ui::widgets::toast(&mut ink, frame, &self.theme(), &self.metrics, text, bottom);
    }

    fn on_suspend(&mut self) {
        self.progress_writer.flush();
    }
    fn on_start(cx: &mut kn_ui::Cx<Self>) {
        history::start(cx);
        let root = cx.app.repo.store.root.clone();
        let limit = cx.app.config.cache_limit_mb;
        // 与 KN 一样独立执行维护，不能占住唯一的本地章节/字体读取队列。
        if let Err(error) = std::thread::Builder::new()
            .name("cache-prune".into())
            .spawn(move || store::prune(&root, limit))
        {
            log::warn!("[cache-prune] {error}");
        }
        // 更新检查走 GitHub；离线模式或用户关掉时不查（不打扰、也不产生无谓请求）。
        if cx.app.config.update_auto && !cx.app.config.offline && !cx.app.update_checked {
            cx.app.update_checked = true;
            let timeout = std::time::Duration::from_secs(cx.app.config.timeout_secs.clamp(5, 30));
            cx.spawn_app(move || {
                let result = update::check(timeout);
                Box::new(move |app: &mut Novelink| {
                    if let Ok(release) = result {
                        // 已经提示过的版本不再重复弹。
                        if app.config.update_auto && !app.config.offline
                            && update::is_newer(release.display_version(), update::APP_VERSION)
                            && app.config.update_skipped != release.tag
                        {
                            app.update_ready = Some(release);
                        }
                    }
                })
            });
        }
    }
    fn on_resume(&mut self) {
        self.repo.api.resume_network();
    }
    fn take_transition(&mut self, top: kn_ui::PageId) -> kn_ui::Transition<Self> {
        if pages::is_root_page(top) {
            if let Some(text) = self.startup_notice.take() {
                return kn_ui::Transition::Push(Box::new(pages::text::TextPage::new(
                    "恢复提示",
                    &text,
                )));
            }
            if !self.config.update_auto || self.config.offline {
                self.update_ready = None;
            }
            if let Some(release) = self.update_ready.take() {
                // 同一个版本只提示一次；用户关掉后记进 config，下次不再弹。
                self.config.update_skipped = release.tag.clone();
                let _ = self.save_config();
                return kn_ui::Transition::Push(Box::new(pages::update::UpdatePage::with_release(
                    release,
                )));
            }
        }
        kn_ui::Transition::None
    }
    fn home_page(&mut self) -> Box<dyn Page<Self>> {
        if !self.config.welcome_skipped && !self.repo.api.signed_in() && !self.repo.offline {
            return Box::new(pages::login::LoginPage::welcome());
        }
        Box::new(pages::library::LibraryPage::shelf())
    }
    fn theme(&self) -> Theme {
        Theme::new(self.config.night)
    }
}
