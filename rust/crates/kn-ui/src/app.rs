//! 页面栈与主循环。
//!
//! 页面 (`Page`) 只关心: 进入/离开、渲染、处理输入、接收自己发起的后台任务结果、空闲工作。
//! 导航通过返回 `Transition` 表达, 由运行时统一维护页面栈 (最多 20 层, 与 Python 版一致)。
//!
//! 后台任务结果按"页面实例"路由: 每个入栈的页面分配唯一实例号, `cx.spawn` 记住发起者,
//! 结果只投递给仍在栈中的那个实例 (`Page::on_message`); 页面已关闭则丢弃 ——
//! 页面状态因此可以完全放在页面自身, 不需要 Python 版那样的模块级全局 STATE。

use std::any::Any;
use std::time::Duration;

use kn_platform::{GestureKind, InputEvent, InputReader, LifecycleEvent};

use kn_render::{Bitmap, FontStore, GlyphCache, Point};

use crate::hits::Hits;
use crate::frame_cache::FrameCache;
use crate::tasks::{Lane, Poster, Submitter, Tasks, Waker};

/// 网络队列的线程数 (本地队列另有 1 个线程, 见 `tasks::Lane`)。
const NET_WORKERS: usize = 3;
use crate::theme::Theme;

/// 页面标识 (应用层定义的枚举序号)。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageId(pub u16);

/// 页面处理事件后的导航意图。
pub enum Transition<A> {
    None,
    /// 压栈进入新页面
    Push(Box<dyn Page<A>>),
    /// 替换当前页面 (章节切换)
    Replace(Box<dyn Page<A>>),
    /// 返回上一页 (栈空则回首页)
    Back,
    /// 清栈回首页
    Home,
    /// 清栈并以该页面为根 (标签页切换)
    Root(Box<dyn Page<A>>),
    /// 退出应用
    Exit,
}

/// 弹窗式页面 (不重画背景, 只刷新弹窗) 的背景来源。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    None,
    /// 当前提交给 Android View 的画面。
    Screen,
    /// 应用内弹窗使用干净的上一帧，避免将按钮按下反相留在背景中。
    CleanFrame,
    /// 栈里下面那一页重新画一遍 (不带按下反馈的反相)
    Below,
}

/// 应用状态需要实现的最小接口。
pub trait App: Sized + 'static {
    fn home_page(&mut self) -> Box<dyn Page<Self>>;
    fn theme(&self) -> Theme;
    fn draw_toast(
        &self,
        _frame: &mut Bitmap,
        _fonts: &FontStore,
        _glyphs: &mut GlyphCache,
        _text: &str,
    ) {
    }

    /// Activity 进入后台前保存进度。
    fn on_suspend(&mut self) {}
    fn on_resume(&mut self) {}
    /// 启动画面 (应用在 `run` 之前自己画到屏幕上) 最多保留多久: 首页 [`Page::ready`] 之前不画第一帧,
    /// 省掉一屏「加载中」。ZERO = 不等。
    fn startup_hold(&self) -> Duration {
        Duration::ZERO
    }
    /// 启动后、首页进入之后调用一次 (例如用 `cx.spawn_app` 开始后台登录, 结果经任务池送回)。
    fn on_start(_cx: &mut Cx<Self>) {}
    /// 每个后台结果处理完后、休眠唤醒后调用: 应用全局想做的导航 (例如保存的账号失效 → 登录页)。不支持 `Exit`。
    /// `top` = 当前栈顶页面 (例如只在首页类页面上弹提示)。
    fn take_transition(&mut self, _top: PageId) -> Transition<Self> {
        Transition::None
    }
}

/// 后台结果的投递目标。
pub enum Delivery<A> {
    /// 交给应用全局状态
    App(Box<dyn FnOnce(&mut A) + Send>),
    /// 交给某个页面实例
    Page {
        instance: u64,
        msg: Box<dyn Any + Send>,
    },
}

/// 渲染/事件处理时可用的上下文。
pub struct Cx<'a, A: App> {
    pub app: &'a mut A,
    pub fonts: &'a mut FontStore,
    pub glyphs: &'a mut GlyphCache,
    pub hits: &'a mut Hits,
    pub theme: Theme,
    pub width: u32,
    pub height: u32,
    instance: u64,
    tasks: &'a Tasks<Delivery<A>>,
    alive: &'a Alive,
    redraw: &'a mut bool,
    timers: &'a mut Timers,
    toast: &'a mut Option<(String, std::time::Instant)>,
}

/// 还在页面栈里的实例号 (工作线程开工前查, 见 `Cx::spawn_droppable`)。栈最多 20 层, 用 Vec 即可。
#[derive(Clone, Default)]
pub(crate) struct Alive(std::sync::Arc<std::sync::Mutex<Vec<u64>>>);

impl Alive {
    fn set(&self, instances: impl Iterator<Item = u64>) {
        if let Ok(mut v) = self.0.lock() {
            v.clear();
            v.extend(instances);
        }
    }

    fn contains(&self, instance: u64) -> bool {
        self.0.lock().map(|v| v.contains(&instance)).unwrap_or(true)
    }
}

/// 把页面任务包成投递; `alive` 为 Some 时 (可丢弃的任务) 开工前页面已出栈就跳过。
fn page_job<A, F, M>(
    instance: u64,
    alive: Option<Alive>,
    work: F,
) -> impl FnOnce() -> Option<Delivery<A>> + Send + 'static
where
    A: 'static,
    F: FnOnce() -> M + Send + 'static,
    M: Any + Send + 'static,
{
    move || {
        if alive.is_some_and(|a| !a.contains(instance)) {
            return None;
        }
        Some(Delivery::Page {
            instance,
            msg: Box::new(work()),
        })
    }
}

/// 定时器: (到期时刻, 页面实例, 页面自定义 token)。数量很少 (提示条、轮询), 用 Vec 即可。
#[derive(Default)]
pub(crate) struct Timers {
    items: Vec<(std::time::Instant, u64, u32)>,
}

impl Timers {
    fn add(&mut self, at: std::time::Instant, instance: u64, token: u32) {
        // 同一实例的同一 token 只保留最新的一个 (例如提示条重复出现时重新计时)
        self.items
            .retain(|(_, i, t)| !(*i == instance && *t == token));
        self.items.push((at, instance, token));
    }

    /// 距最近一个到期还有多少毫秒。
    fn next_ms(&self) -> Option<u64> {
        let now = std::time::Instant::now();
        self.items
            .iter()
            .map(|(at, _, _)| at.saturating_duration_since(now).as_millis() as u64)
            .min()
    }

    fn take_due(&mut self) -> Vec<(u64, u32)> {
        let now = std::time::Instant::now();
        let mut due = Vec::new();
        self.items.retain(|(at, i, t)| {
            if *at <= now {
                due.push((*i, *t));
                false
            } else {
                true
            }
        });
        due
    }
}

impl<'a, A: App> Cx<'a, A> {
    pub fn request_redraw(&mut self) {
        *self.redraw = true;
    }

    /// `delay` 之后调用当前页面实例的 `on_timer(token)` (页面已关闭则丢弃)。同一 token 重设会覆盖旧的。
    pub fn after(&mut self, delay: Duration, token: u32) {
        self.timers
            .add(std::time::Instant::now() + delay, self.instance, token);
    }

    /// 后台执行 `work` (网络队列), 其返回值作为消息交给当前页面实例的 `on_message`。
    /// 页面关掉之后任务照样执行 (进度上传、书架写入等副作用不能丢), 只是结果被丢弃。
    pub fn spawn<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.tasks
            .submit(Lane::Net, page_job(self.instance, None, work));
    }

    /// 同 `spawn`, 但走本地队列: 纯本地的读缓存 / 解析 / 解码 / 排版, 不会被卡在网络上的任务挡住。
    /// 不要在这里做网络请求 (本地队列只有一个线程)。
    pub fn spawn_local<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.tasks
            .submit(Lane::Local, page_job(self.instance, None, work));
    }

    /// 可丢弃的 `spawn`: 开工前本页面实例已经出栈就不执行。只用于没有副作用、结果只拿来显示的任务
    /// (封面 / 插图 / 列表的获取与解码); 已经开始的照样跑完 (结果丢弃)。
    pub fn spawn_droppable<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.tasks.submit(
            Lane::Net,
            page_job(self.instance, Some(self.alive.clone()), work),
        );
    }

    /// 可丢弃的 `spawn_local` (规则同 `spawn_droppable`)。
    pub fn spawn_local_droppable<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.tasks.submit(
            Lane::Local,
            page_job(self.instance, Some(self.alive.clone()), work),
        );
    }

    /// 可跨线程的提交端, 结果同样交给当前页面实例: 任务里可以接着提交下一步
    /// (例如本地队列读缓存, 未命中再交给网络队列下载)。线程池已关闭时为 None。
    pub fn spawner(&self) -> Option<Spawner<A>> {
        Some(Spawner {
            instance: self.instance,
            alive: self.alive.clone(),
            submitter: self.tasks.submitter()?,
        })
    }

    /// 后台执行, 结果回调作用于应用全局状态。
    pub fn spawn_app<F>(&self, work: F)
    where
        F: FnOnce() -> Box<dyn FnOnce(&mut A) + Send> + Send + 'static,
    {
        self.tasks.spawn(move || Delivery::App(work()));
    }

    /// 给其它线程 (如网络线程) 用的投递器, 消息发往当前页面实例。
    pub fn page_poster(&self) -> PagePoster<A> {
        PagePoster {
            instance: self.instance,
            poster: self.tasks.poster(),
        }
    }

    /// 投递到应用全局状态的投递器。
    pub fn app_poster(&self) -> Poster<Delivery<A>> {
        self.tasks.poster()
    }
}

/// 绑定到某个页面实例的跨线程投递器。
pub struct PagePoster<A> {
    instance: u64,
    poster: Poster<Delivery<A>>,
}

impl<A> Clone for PagePoster<A> {
    fn clone(&self) -> Self {
        PagePoster {
            instance: self.instance,
            poster: self.poster.clone(),
        }
    }
}

impl<A: 'static> PagePoster<A> {
    pub fn post<M: Any + Send + 'static>(&self, msg: M) {
        self.poster.post(Delivery::Page {
            instance: self.instance,
            msg: Box::new(msg),
        });
    }
}

/// 绑定到某个页面实例的跨线程任务提交端 (`Cx::spawner`), 方法与 `Cx` 上的同名方法一致。
pub struct Spawner<A> {
    instance: u64,
    alive: Alive,
    submitter: Submitter<Delivery<A>>,
}

impl<A> Clone for Spawner<A> {
    fn clone(&self) -> Self {
        Spawner {
            instance: self.instance,
            alive: self.alive.clone(),
            submitter: self.submitter.clone(),
        }
    }
}

impl<A: 'static> Spawner<A> {
    /// 提交到 `lane`; `droppable` 见 `Cx::spawn_droppable`。
    pub fn spawn_on<F, M>(&self, lane: Lane, droppable: bool, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        let alive = droppable.then(|| self.alive.clone());
        self.submitter
            .submit(lane, page_job(self.instance, alive, work));
    }

    pub fn spawn<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.spawn_on(Lane::Net, false, work);
    }

    pub fn spawn_local<F, M>(&self, work: F)
    where
        F: FnOnce() -> M + Send + 'static,
        M: Any + Send + 'static,
    {
        self.spawn_on(Lane::Local, false, work);
    }
}

pub trait Page<A: App> {
    /// 用于调试与"同类页面"判断。
    fn id(&self) -> PageId;

    /// 首页的首批数据到了 (启动时运行时在启动画面上等它, 见 [`App::startup_hold`])。
    fn ready(&self) -> bool {
        true
    }

    /// 进入页面 (首次进入 returning = false; 从上层返回 returning = true)。
    fn enter(&mut self, _cx: &mut Cx<A>, _returning: bool) {}

    /// 离开页面 (被压栈或弹出前)。
    fn leave(&mut self, _cx: &mut Cx<A>) {}

    /// 整帧渲染到 `frame` (已用主题背景色清空) 并登记命中区域 (`cx.hits` 已清空)。
    fn render(&mut self, cx: &mut Cx<A>, frame: &mut Bitmap);

    /// 处理手势/按键。`Down` 手势也会送达 (多数页面忽略即可)。
    fn on_input(&mut self, cx: &mut Cx<A>, event: &InputEvent) -> Transition<A>;

    /// 接收本页面实例发起的后台任务结果。
    fn on_message(&mut self, _cx: &mut Cx<A>, _msg: Box<dyn Any + Send>) {}

    /// `cx.after` 设的定时器到期。
    fn on_timer(&mut self, _cx: &mut Cx<A>, _token: u32) {}

    /// 即将休眠 (落盘阅读进度等)。在 `App::on_suspend` 之前调用。
    fn on_suspend(&mut self, _cx: &mut Cx<A>) {}

    /// Android 窗口尺寸已更新（包括系统输入法弹出和收起）。
    fn on_resize(&mut self, _cx: &mut Cx<A>) {}

    /// 系统唤醒后恢复页面自身的计时等状态, 不把休眠时间计入。
    fn on_resume(&mut self, _cx: &mut Cx<A>) {}
    /// 弹窗式页面要的背景 (见 [`Backdrop`]); 运行时在下一次绘制前用 [`Page::set_backdrop`] 交给页面一次。
    fn wants_backdrop(&self) -> Backdrop {
        Backdrop::None
    }
    /// 运行时取到的背景 (`None` = 取不到, 页面自己画个背景)。
    fn set_backdrop(&mut self, _backdrop: Option<Bitmap>) {}

    /// 页面自己画满整帧 (例如阅读页直接拷贝缓存好的正文位图): 运行时跳过渲染前的背景清空 (整屏 ~4 ms)。
    fn opaque(&self) -> bool {
        false
    }

    /// 后台结果 (`on_message`) 处理完后, 页面想做的导航 (例如保存成功后返回)。
    /// 只在本页面位于栈顶时取; 不支持 `Transition::Exit`。
    fn take_transition(&mut self) -> Transition<A> {
        Transition::None
    }

    /// 空闲时调用 (无输入、无手指按下); 返回 true 表示还有空闲工作要做。
    /// 每次调用应在 ~50 ms 内返回 (例如只预渲染一页)。
    fn on_idle(&mut self, _cx: &mut Cx<A>) -> bool {
        false
    }
}

const MAX_STACK: usize = 20;

struct Entry<A> {
    instance: u64,
    page: Box<dyn Page<A>>,
}

/// 运行时状态 (除页面栈外的部分), 拆开是为了能同时借用页面与上下文资源。
struct Runtime<A: App> {
    app: A,
    fonts: FontStore,
    glyphs: GlyphCache,
    hits: Hits,
    tasks: Tasks<Delivery<A>>,
    /// 栈里的页面实例 (每次进入栈顶页面前同步)
    alive: Alive,
    redraw: bool,
    width: u32,
    height: u32,
    next_instance: u64,
    timers: Timers,
    toast: Option<(String, std::time::Instant)>,
}

impl<A: App> Cx<'_, A> {
    /// KN-style transient feedback. Persistent loading/errors remain in page state.
    pub fn toast(&mut self, text: impl Into<String>) {
        *self.toast = Some((
            text.into(),
            std::time::Instant::now() + Duration::from_secs(2),
        ));
        self.request_redraw();
    }
}

impl<A: App> Runtime<A> {
    fn expire_toast(&mut self) {
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, end)| std::time::Instant::now() >= *end)
        {
            self.toast = None;
            self.redraw_ui();
        }
    }
    fn draw_toast(&mut self, frame: &mut Bitmap) {
        if let Some((text, _)) = &self.toast {
            self.app
                .draw_toast(frame, &self.fonts, &mut self.glyphs, text);
        }
    }

    fn new(app: A, fonts: FontStore, panel: (u32, u32), waker: &Waker) -> Self {
        Runtime {
            app,
            fonts,
            glyphs: GlyphCache::new(4 * 1024 * 1024),
            hits: Hits::default(),
            tasks: Tasks::with_lanes(NET_WORKERS, 1, waker.clone()),
            alive: Alive::default(),
            redraw: false,
            width: panel.0,
            height: panel.1,
            next_instance: 0,
            timers: Timers::default(),
            toast: None,
        }
    }

    fn cx(&mut self, instance: u64) -> Cx<'_, A> {
        let theme = self.app.theme();
        Cx {
            app: &mut self.app,
            fonts: &mut self.fonts,
            glyphs: &mut self.glyphs,
            hits: &mut self.hits,
            theme,
            width: self.width,
            height: self.height,
            instance,
            tasks: &self.tasks,
            alive: &self.alive,
            redraw: &mut self.redraw,
            timers: &mut self.timers,
            toast: &mut self.toast,
        }
    }

    fn new_entry(&mut self, page: Box<dyn Page<A>>) -> Entry<A> {
        self.next_instance += 1;
        Entry {
            instance: self.next_instance,
            page,
        }
    }
}

/// 页面栈操作 (纯逻辑, 便于测试)。
struct Stack<A> {
    entries: Vec<Entry<A>>,
}

impl<A: App> Stack<A> {
    fn top(&mut self) -> &mut Entry<A> {
        self.entries.last_mut().expect("page stack never empty")
    }

    fn enter_top(&mut self, rt: &mut Runtime<A>, returning: bool) {
        // 所有改动栈的导航最后都走到这里: 先同步在栈实例, 页面在 enter 里提交的可丢弃任务才不会被误跳过
        rt.alive.set(self.entries.iter().map(|e| e.instance));
        let top = self.top();
        let instance = top.instance;
        top.page.enter(&mut rt.cx(instance), returning);
        rt.redraw_ui();
    }

    fn leave_top(&mut self, rt: &mut Runtime<A>) {
        let top = self.top();
        let instance = top.instance;
        top.page.leave(&mut rt.cx(instance));
    }

    /// 执行导航; 返回 false 表示应退出。
    fn apply(&mut self, rt: &mut Runtime<A>, transition: Transition<A>) -> bool {
        match transition {
            Transition::None => {}
            Transition::Push(page) => {
                self.leave_top(rt);
                let entry = rt.new_entry(page);
                self.entries.push(entry);
                if self.entries.len() > MAX_STACK {
                    // 最底层永远是首页, 丢弃次底层
                    self.entries.remove(1);
                }
                self.enter_top(rt, false);
            }
            Transition::Replace(page) => {
                self.leave_top(rt);
                self.entries.pop();
                let entry = rt.new_entry(page);
                self.entries.push(entry);
                self.enter_top(rt, false);
            }
            Transition::Back => {
                self.leave_top(rt);
                self.entries.pop();
                if self.entries.is_empty() {
                    let home = rt.app.home_page();
                    let entry = rt.new_entry(home);
                    self.entries.push(entry);
                    self.enter_top(rt, false);
                } else {
                    self.enter_top(rt, true);
                }
            }
            Transition::Home => {
                self.leave_top(rt);
                self.entries.clear();
                let home = rt.app.home_page();
                let entry = rt.new_entry(home);
                self.entries.push(entry);
                self.enter_top(rt, false);
            }
            Transition::Root(page) => {
                self.leave_top(rt);
                self.entries.clear();
                let entry = rt.new_entry(page);
                self.entries.push(entry);
                self.enter_top(rt, false);
            }
            Transition::Exit => {
                self.leave_top(rt);
                return false;
            }
        }
        true
    }

    /// Entering a parent can request another transition (bookmark -> catalog -> reader).
    /// Drain without waiting for an unrelated worker result; bound chained navigation.
    fn settle_navigation(&mut self, rt: &mut Runtime<A>) {
        for _ in 0..MAX_STACK {
            match self.top().page.take_transition() {
                Transition::None | Transition::Exit => break,
                next => {
                    self.apply(rt, next);
                }
            }
        }
    }

    fn fire_timers(&mut self, rt: &mut Runtime<A>) -> bool {
        let due = rt.timers.take_due();
        let any = !due.is_empty();
        for (instance, token) in due {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.instance == instance) {
                entry.page.on_timer(&mut rt.cx(instance), token);
            }
        }
        any
    }

    fn deliver(&mut self, rt: &mut Runtime<A>, delivery: Delivery<A>) {
        match delivery {
            Delivery::App(callback) => callback(&mut rt.app),
            Delivery::Page { instance, msg } => {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.instance == instance) {
                    entry.page.on_message(&mut rt.cx(instance), msg);
                }
                if self.top().instance == instance {
                    match self.top().page.take_transition() {
                        Transition::None | Transition::Exit => {}
                        transition => {
                            self.apply(rt, transition);
                        }
                    }
                }
            }
        }
        let top = self.top().page.id();
        match rt.app.take_transition(top) {
            Transition::None | Transition::Exit => {}
            transition => {
                self.apply(rt, transition);
            }
        }
    }
}

impl<A: App> Runtime<A> {
    fn redraw_ui(&mut self) {
        self.redraw = true;
    }
}

/// 只渲染一帧 (不进入主循环), 用于主机预览与快照测试。`frame` 会先用主题背景清空。
pub fn render_once<A: App>(
    app: &mut A,
    fonts: &mut FontStore,
    glyphs: &mut GlyphCache,
    hits: &mut Hits,
    page: &mut dyn Page<A>,
    frame: &mut Bitmap,
) {
    let tasks: Tasks<Delivery<A>> = Tasks::new(1, Waker::new().expect("waker"));
    let mut redraw = false;
    let mut timers = Timers::default();
    let mut toast = None;
    let alive = Alive::default();
    let theme = app.theme();
    frame.fill_rect(frame.bounds(), theme.background);
    hits.clear();
    let (width, height) = (frame.width(), frame.height());
    let mut cx = Cx {
        app,
        fonts,
        glyphs,
        hits,
        theme,
        width,
        height,
        instance: 0,
        tasks: &tasks,
        alive: &alive,
        redraw: &mut redraw,
        timers: &mut timers,
        toast: &mut toast,
    };
    page.render(&mut cx, frame);
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 请求主循环退出（`nativeStop` / Activity 销毁时由平台层调用）。
pub fn request_stop() {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    kn_platform::wake();
}

/// 是否已请求退出。
pub fn stop_requested() -> bool {
    STOP.load(std::sync::atomic::Ordering::SeqCst)
}

/// 清掉退出请求（新一次 `run` 前）。
pub fn clear_stop() {
    STOP.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// 启动画面还在屏幕上: 只收后台结果, 等首页 `ready` 或 `App::startup_hold` 到时 (输入留给主循环)。
fn hold_startup<A: App>(rt: &mut Runtime<A>, stack: &mut Stack<A>, waker: &Waker) {
    let hold = rt.app.startup_hold();
    if hold.is_zero() {
        return;
    }
    let started = std::time::Instant::now();
    while !stack.top().page.ready() {
        let left = hold.saturating_sub(started.elapsed());
        if left.is_zero() {
            break;
        }
        if wait_waker(waker, left.as_millis() as u64 + 1) {
            waker.drain();
        }
        let _ = stack.fire_timers(rt);
        for delivery in rt.tasks.drain() {
            stack.deliver(rt, delivery);
        }
    }
    log::info!(
        "[startup] 启动画面上等首页 {} ms (ready={})",
        started.elapsed().as_millis(),
        stack.top().page.ready()
    );
}

fn wait_waker(waker: &Waker, timeout_ms: u64) -> bool {
    let _ = waker;
    kn_platform::wait_for_events(Duration::from_millis(timeout_ms.max(1)))
}

/// 主机上驱动页面的最小运行时 (预览与测试用): 处理导航、投递后台结果、跑空闲工作,
/// 每次 `frame()` 渲染当前页。不涉及显示与输入设备。
pub struct Headless<A: App> {
    rt: Runtime<A>,
    stack: Stack<A>,
    waker: Waker,
    last_frame: Option<Bitmap>,
}

impl<A: App> Headless<A> {
    pub fn new(app: A, fonts: FontStore, width: u32, height: u32) -> std::io::Result<Self> {
        let waker = Waker::new()?;
        let mut rt = Runtime::new(app, fonts, (width, height), &waker);
        let home = rt.app.home_page();
        let entry = rt.new_entry(home);
        let mut stack = Stack {
            entries: vec![entry],
        };
        stack.enter_top(&mut rt, false);
        let top = stack.top().instance;
        A::on_start(&mut rt.cx(top));
        Ok(Headless {
            rt,
            stack,
            waker,
            last_frame: None,
        })
    }

    /// 导航到新页面 (等同当前页返回 Transition::Push)。
    pub fn push(&mut self, page: Box<dyn Page<A>>) {
        self.stack.apply(&mut self.rt, Transition::Push(page));
        self.stack.settle_navigation(&mut self.rt);
    }

    /// 把输入事件交给当前页; 返回 false 表示应用请求退出。
    /// 先渲染一次当前页 (与设备上一致: 用户点的是屏幕上最新的画面, 命中区域随渲染登记)。
    pub fn input(&mut self, event: &InputEvent) -> bool {
        let top = self.stack.top();
        let instance = top.instance;
        let transition = top.page.on_input(&mut self.rt.cx(instance), event);
        let keep = self.stack.apply(&mut self.rt, transition);
        if keep {
            self.stack.settle_navigation(&mut self.rt);
        }
        keep
    }

    /// 等待后台任务并处理结果、空闲工作, 直到没有任何待办或超时。
    pub fn settle(&mut self, timeout: Duration) {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let mut busy = self.stack.fire_timers(&mut self.rt);
            for delivery in self.rt.tasks.drain() {
                self.stack.deliver(&mut self.rt, delivery);
                busy = true;
            }
            self.stack.settle_navigation(&mut self.rt);
            let top = self.stack.top();
            let instance = top.instance;
            if top.page.on_idle(&mut self.rt.cx(instance)) {
                busy = true;
            }
            if std::time::Instant::now() >= deadline || (!busy && self.rt.tasks.idle()) {
                break;
            }
            if !busy {
                std::thread::sleep(Duration::from_millis(5));
                self.waker.drain();
            }
        }
    }

    /// 渲染当前页到新帧, 返回 (帧, 待处理的重绘提示)。
    pub fn frame(&mut self) -> (Bitmap, bool) {
        self.rt.expire_toast();
        let want = self.stack.top().page.wants_backdrop();
        if want != Backdrop::None {
            let bg = if want == Backdrop::CleanFrame {
                self.last_frame.clone()
            } else if want == Backdrop::Screen {
                // Use the last rendered frame in headless tests.
                None
            } else {
                let n = self.stack.entries.len();
                if n >= 2 {
                    let mut bg = Bitmap::new(
                        self.rt.width,
                        self.rt.height,
                        self.rt.app.theme().background,
                    );
                    let below = &mut self.stack.entries[n - 2];
                    below.page.render(&mut self.rt.cx(below.instance), &mut bg);
                    Some(bg)
                } else {
                    None
                }
            };
            self.stack.top().page.set_backdrop(bg);
        }
        let top = self.stack.top();
        let mut frame = self.last_frame.take().unwrap_or_else(|| {
            Bitmap::new(
                self.rt.width,
                self.rt.height,
                self.rt.app.theme().background,
            )
        });
        if (frame.width(), frame.height()) != (self.rt.width, self.rt.height) {
            frame = Bitmap::new(
                self.rt.width,
                self.rt.height,
                self.rt.app.theme().background,
            );
        }
        if !top.page.opaque() {
            frame.fill_rect(frame.bounds(), self.rt.app.theme().background);
        }
        self.rt.hits.clear();
        let instance = top.instance;
        top.page.render(&mut self.rt.cx(instance), &mut frame);
        let requested = std::mem::take(&mut self.rt.redraw);
        self.last_frame = Some(frame.clone());
        self.rt.draw_toast(&mut frame);
        (frame, requested)
    }

    pub fn app(&mut self) -> &mut A {
        &mut self.rt.app
    }

    pub fn hits(&self) -> &Hits {
        &self.rt.hits
    }
}

/// 运行主循环直到 `Transition::Exit`、`request_stop()` 或 `LifecycleEvent::Background` 后的
/// `nativeStop`。
///
/// 每轮：
/// 1. 计算超时（定时器、提示条），在平台事件总线上阻塞等待（Android：
///    触摸 / 生命周期 / 输入法事件共用一个条件变量），不 poll 任何 fd。
/// 2. 生命周期：`Background` → `page.on_suspend` + `app.on_suspend`（落盘进度）并暂停重绘；
///    回到前台或窗口尺寸变化时，重建 View 的画面。
/// 3. 触摸：原始 `Touch` 经 [`InputReader`] 转成手势（含按下反馈），再交给当前页；
///    输入法事件（文本/回车/退格）直接转交当前页。
/// 4. 投递后台结果。
/// 5. 在应用内完成布局，提交变化的像素到 Android Bitmap。
/// 6. 无事件且无手指按下时，让当前页面做一次空闲工作。
pub fn run<A: App>(
    app: A,
    size: (u32, u32),
    fonts: FontStore,
    mut input: InputReader,
) -> std::io::Result<()> {
    clear_stop();
    let waker = Waker::new()?;
    let mut rt = Runtime::new(app, fonts, size, &waker);
    let home = rt.app.home_page();
    let entry = rt.new_entry(home);
    let mut stack = Stack { entries: vec![entry] };
    stack.enter_top(&mut rt, false);
    let top = stack.top().instance;
    A::on_start(&mut rt.cx(top));
    hold_startup(&mut rt, &mut stack, &waker);

    let mut frame = Bitmap::new(rt.width, rt.height, rt.app.theme().background);
    let mut events: Vec<InputEvent> = Vec::new();
    let mut gestures: Vec<InputEvent> = Vec::new();
    let mut lifecycle: Vec<LifecycleEvent> = Vec::new();
    let mut paused = false;
    // 按下反馈是否已经画在屏幕上 (需要随后的正常重绘把它还原)
    let mut feedback_shown = false;
    let mut frame_valid = false;
    let mut cache = FrameCache::new(rt.width, rt.height);
    rt.redraw = true;
    let mut wants_idle = true;

    loop {
        if stop_requested() {
            stack.leave_top(&mut rt);
            break;
        }

        // 1. 等待
        rt.expire_toast();
        let mut timeout = 3_600_000u64;
        if let Some((_, until)) = &rt.toast {
            timeout = timeout.min(until.saturating_duration_since(std::time::Instant::now()).as_millis() as u64);
        }
        if let Some(ms) = rt.timers.next_ms() {
            timeout = timeout.min(ms);
        }
        if paused {
            // 后台不触发计时器。到期的阅读进度任务不能令 wait 不断零超时。
            timeout = 3_600_000;
        } else if rt.redraw || (wants_idle && !input.touch_active()) {
            timeout = 0;
        }
        kn_platform::wait_for_events(Duration::from_millis(timeout));

        // 2. 生命周期
        lifecycle.clear();
        kn_platform::drain_lifecycle(&mut lifecycle);
        for event in lifecycle.drain(..) {
            match event {
                LifecycleEvent::Background if !paused => {
                    paused = true;
                    frame_valid = false;
                    rt.toast = None;
                    let top = stack.top();
                    let instance = top.instance;
                    top.page.on_suspend(&mut rt.cx(instance));
                    rt.app.on_suspend();
                    input.reset();
                }
                LifecycleEvent::Foreground if paused => {
                    paused = false;
                    frame_valid = false;
                    input.reset();
                    cache.invalidate();
                    rt.app.on_resume();
                    let entry = stack.top();
                    entry.page.on_resume(&mut rt.cx(entry.instance));
                    let top = stack.top().page.id();
                    match rt.app.take_transition(top) {
                        Transition::None | Transition::Exit => {}
                        transition => {
                            stack.apply(&mut rt, transition);
                        }
                    }
                    rt.redraw = true;
                }
                LifecycleEvent::Resize { width, height } => {
                    if (width, height) != (rt.width, rt.height) {
                        rt.width = width;
                        rt.height = height;
                        input.reset();
                        frame = Bitmap::new(rt.width, rt.height, rt.app.theme().background);
                        cache = FrameCache::new(width, height);
                        let entry = stack.top();
                        entry.page.on_resize(&mut rt.cx(entry.instance));
                    }
                    // Activity 重建时，同尺寸也可能是全新的空位图。
                    cache.invalidate();
                    frame_valid = false;
                    feedback_shown = false;
                    rt.redraw = true;
                }
                _ => {}
            }
        }

        // 3. 输入
        events.clear();
        kn_platform::drain_input(&mut events);
        for event in events.drain(..) {
            if paused {
                continue;
            }
            wants_idle = true;
            // 原始触摸 → 手势（放下反馈与普通事件在同一条路径上）
            if let InputEvent::Touch { action, x, y, time_ms } = event {
                gestures.clear();
                input.feed(action, x, y, time_ms, &mut gestures);
                for g in gestures.drain(..) {
                    dispatch(&mut rt, &mut stack, &mut cache, &mut feedback_shown, &g);
                }
                continue;
            }
            dispatch(&mut rt, &mut stack, &mut cache, &mut feedback_shown, &event);
        }

        // 4. 定时器与后台结果
        if !paused && stack.fire_timers(&mut rt) {
            wants_idle = true;
        }
        for delivery in rt.tasks.drain() {
            stack.deliver(&mut rt, delivery);
            wants_idle = true;
        }

        if !paused {
            stack.settle_navigation(&mut rt);
        }

        // 5. 重绘
        if std::mem::take(&mut rt.redraw) {
            if !paused {
                let want = stack.top().page.wants_backdrop();
                if want != Backdrop::None {
                    let mut bg = Bitmap::new(rt.width, rt.height, rt.app.theme().background);
                    let got = match want {
                        Backdrop::Screen | Backdrop::CleanFrame => {
                            if frame_valid {
                                let source = if want == Backdrop::CleanFrame { &frame } else { cache.screen() };
                                bg.blit(source, source.bounds(), 0, 0);
                            }
                            frame_valid
                        }
                        _ => {
                            let n = stack.entries.len();
                            if n >= 2 {
                                let below = &mut stack.entries[n - 2];
                                let instance = below.instance;
                                below.page.render(&mut rt.cx(instance), &mut bg);
                                rt.hits.clear();
                            }
                            n >= 2
                        }
                    };
                    stack.top().page.set_backdrop(got.then_some(bg));
                }
                let top = stack.top();
                if !top.page.opaque() {
                    frame.fill_rect(frame.bounds(), rt.app.theme().background);
                }
                rt.hits.clear();
                let instance = top.instance;
                top.page.render(&mut rt.cx(instance), &mut frame);
                frame_valid = true;
                // Keep the logical parent frame free of transient overlays (modal backdrop).
                let mut overlay = rt.toast.as_ref().map(|_| frame.clone());
                if let Some(image) = &mut overlay {
                    rt.draw_toast(image);
                }
                let displayed = overlay.as_ref().unwrap_or(&frame);
                cache.submit(displayed);
                wants_idle = true;
            }
            continue;
        }

        // 6. 空闲工作
        if wants_idle && !paused && !input.touch_active() {
            let top = stack.top();
            let instance = top.instance;
            wants_idle = top.page.on_idle(&mut rt.cx(instance));
        }
    }
    Ok(())
}

/// 把一个输入事件交给当前页；`Down` 先画按下反馈。
fn dispatch<A: App>(
    rt: &mut Runtime<A>,
    stack: &mut Stack<A>,
    cache: &mut FrameCache,
    feedback_shown: &mut bool,
    event: &InputEvent,
) {
    if let InputEvent::Gesture(g) = event {
        if g.kind == GestureKind::Down {
            let p = Point { x: g.start.0, y: g.start.1 };
            if let Some((rect, radius)) = rt.hits.feedback_shape_at(p) {
                if let Some(req) = cache.press(rect, radius) {
                    if !kn_platform::present(cache.screen(), &[req]) {
                        // 副本已经画了, 屏幕上不一定: 下一次整屏重画
                        cache.invalidate();
                    }
                    *feedback_shown = true;
                }
            }
        }
    }
    let top = stack.top();
    let instance = top.instance;
    let transition = top.page.on_input(&mut rt.cx(instance), event);
    if !stack.apply(rt, transition) {
        request_stop();
    }
    if let InputEvent::Gesture(g) = event {
        if g.kind != GestureKind::Down && *feedback_shown {
            // 抬起后无论页面是否变化都要重绘一次, 把按下态还原
            rt.redraw_ui();
            *feedback_shown = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use kn_render::Rect;
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};

    #[derive(Default)]
    struct TestApp {
        /// 页面收到的消息 ("页面名:消息")
        log: Vec<String>,
        night: bool,
    }

    impl App for TestApp {
        fn home_page(&mut self) -> Box<dyn Page<Self>> {
            Box::new(TestPage::new("home", |_| {}))
        }
        fn theme(&self) -> Theme {
            Theme::new(self.night)
        }
        fn draw_toast(&self, frame: &mut Bitmap, _: &FontStore, _: &mut GlyphCache, _: &str) {
            frame.fill_rect(Rect::new(10, 10, 5, 5), 222);
        }
    }

    type Setup = Box<dyn FnOnce(&Cx<TestApp>)>;

    struct TestPage {
        name: &'static str,
        setup: Option<Setup>,
    }

    impl TestPage {
        fn new(name: &'static str, setup: impl FnOnce(&Cx<TestApp>) + 'static) -> Self {
            TestPage {
                name,
                setup: Some(Box::new(setup)),
            }
        }
    }

    impl Page<TestApp> for TestPage {
        fn id(&self) -> PageId {
            PageId(0)
        }
        fn enter(&mut self, cx: &mut Cx<TestApp>, _returning: bool) {
            if let Some(setup) = self.setup.take() {
                setup(cx);
            }
        }
        fn render(&mut self, _cx: &mut Cx<TestApp>, _frame: &mut Bitmap) {}
        fn on_input(&mut self, _cx: &mut Cx<TestApp>, _event: &InputEvent) -> Transition<TestApp> {
            Transition::None
        }
        fn on_message(&mut self, cx: &mut Cx<TestApp>, msg: Box<dyn Any + Send>) {
            if let Ok(s) = msg.downcast::<&'static str>() {
                cx.app.log.push(format!("{}:{}", self.name, s));
            }
        }
    }

    /// 卡住的任务 (模拟卡在网络读上): 每 `release` 一次放走一个。
    fn gate() -> (mpsc::Sender<()>, Arc<Mutex<mpsc::Receiver<()>>>) {
        let (tx, rx) = mpsc::channel();
        (tx, Arc::new(Mutex::new(rx)))
    }

    fn block(
        rx: &Arc<Mutex<mpsc::Receiver<()>>>,
    ) -> impl FnOnce() -> &'static str + Send + 'static {
        let rx = Arc::clone(rx);
        move || {
            let _ = rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
            "stuck"
        }
    }

    fn headless() -> Headless<TestApp> {
        Headless::new(TestApp::default(), FontStore::new(), 100, 100).unwrap()
    }

    #[test]
    fn stuck_net_jobs_do_not_block_local_work() {
        let mut h = headless();
        let (release, rx) = gate();
        h.push(Box::new(TestPage::new("p", move |cx| {
            for _ in 0..NET_WORKERS + 1 {
                cx.spawn(block(&rx));
            }
            cx.spawn_local(|| "local");
        })));
        h.settle(Duration::from_millis(300));
        assert_eq!(h.app().log, vec!["p:local".to_string()]);
        for _ in 0..NET_WORKERS + 1 {
            release.send(()).unwrap();
        }
        h.settle(Duration::from_secs(5));
        assert_eq!(
            h.app().log.iter().filter(|s| *s == "p:stuck").count(),
            NET_WORKERS + 1
        );
    }

    #[test]
    fn droppable_jobs_of_gone_pages_are_skipped() {
        let mut h = headless();
        let (release, rx) = gate();
        let ran_keep = Arc::new(AtomicBool::new(false));
        let ran_drop = Arc::new(AtomicBool::new(false));
        let ran_local_drop = Arc::new(AtomicBool::new(false));
        let (keep, drop_, local_drop) = (
            Arc::clone(&ran_keep),
            Arc::clone(&ran_drop),
            Arc::clone(&ran_local_drop),
        );
        h.push(Box::new(TestPage::new("p", move |cx| {
            // 两条队列都占满, 下面的任务只能排队
            for _ in 0..NET_WORKERS {
                cx.spawn(block(&rx));
            }
            cx.spawn_local(block(&rx));
            cx.spawn_droppable(move || {
                drop_.store(true, Ordering::SeqCst);
                "drop"
            });
            cx.spawn_local_droppable(move || {
                local_drop.store(true, Ordering::SeqCst);
                "local-drop"
            });
            // 有副作用的任务 (进度上传之类): 页面走了也要执行
            cx.spawn(move || {
                keep.store(true, Ordering::SeqCst);
                "keep"
            });
        })));
        // 离开页面 (实例出栈), 再放行
        h.stack.apply(&mut h.rt, Transition::Back);
        for _ in 0..NET_WORKERS + 1 {
            release.send(()).unwrap();
        }
        h.settle(Duration::from_secs(5));
        assert!(h.rt.tasks.idle());
        assert!(ran_keep.load(Ordering::SeqCst));
        assert!(!ran_drop.load(Ordering::SeqCst));
        assert!(!ran_local_drop.load(Ordering::SeqCst));
        // 出栈页面的结果照旧丢弃
        assert!(h.app().log.is_empty(), "{:?}", h.app().log);
    }

    #[test]
    fn droppable_jobs_run_while_page_is_below_top() {
        let mut h = headless();
        let (release, rx) = gate();
        h.push(Box::new(TestPage::new("p", move |cx| {
            for _ in 0..NET_WORKERS {
                cx.spawn(block(&rx));
            }
            cx.spawn_droppable(|| "drop");
        })));
        // 压一层新页面: p 还在栈里, 任务照常执行并送回 p
        h.push(Box::new(TestPage::new("q", |_| {})));
        for _ in 0..NET_WORKERS {
            release.send(()).unwrap();
        }
        h.settle(Duration::from_secs(5));
        assert!(
            h.app().log.contains(&"p:drop".to_string()),
            "{:?}",
            h.app().log
        );
    }

    #[test]
    fn spawner_routes_follow_up_jobs_to_the_page() {
        let mut h = headless();
        h.push(Box::new(TestPage::new("p", |cx| {
            let next = cx.spawner().unwrap();
            // 本地读缓存未命中 → 交给网络队列
            cx.spawn_local(move || {
                next.spawn(|| "downloaded");
                "miss"
            });
        })));
        h.settle(Duration::from_secs(5));
        let mut log = h.app().log.clone();
        log.sort();
        assert_eq!(log, vec!["p:downloaded".to_string(), "p:miss".to_string()]);
    }
}
