//! 后台任务: 固定大小线程池, 结果 (任意 Send 消息 `T`) 回投 UI 线程。
//!
//! `Tasks::spawn(work)`: work 在工作线程执行并返回 `T`; UI 线程用 `drain()` 取回。
//! 四条队列 (`Lane`): 前台网络、本地解析、图片网络、后台预加载；图片与后台网络
//! 不占用前台队列。投递后通过 `Waker` 打断主循环的等待。
//!
//! 与 Kindle 版的区别: `Waker` 不再写 eventfd（没有 fd 可 poll），
//! Android 上直接唤醒事件总线的条件变量（`kn_platform::wake`）。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

type Job<T> = Box<dyn FnOnce() -> Option<T> + Send + 'static>;

/// 跨线程唤醒主循环。
#[derive(Clone, Copy, Default)]
pub struct Waker;

impl Waker {
    pub fn new() -> std::io::Result<Self> {
        Ok(Waker)
    }

    pub fn wake(&self) {
        kn_platform::wake();
    }

    /// 兼容旧调用点: 事件总线不需要"排空"计数。
    pub fn drain(&self) {}
}

/// 任务走哪条队列。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// 可能卡在网络上的任务 (默认)
    Net,
    /// 纯本地的解析 / 解码 / 排版 / 读写缓存: 单独线程, 不被网络任务卡住
    Local,
    /// 图片下载, 避免占满前台 API 线程
    Media,
    /// 章节预加载、更新检查等非交互任务
    Background,
}

/// 工作线程栈大小。章节 HTML 嵌套很深时解析是递归的，512 KB 会被撑爆。
const WORKER_STACK: usize = 4 * 1024 * 1024;

/// 可克隆、可跨线程的任务提交端。
pub struct Submitter<T> {
    net: mpsc::Sender<Job<T>>,
    local: mpsc::Sender<Job<T>>,
    media: mpsc::Sender<Job<T>>,
    background: mpsc::Sender<Job<T>>,
    pending: Arc<AtomicUsize>,
}

impl<T> Clone for Submitter<T> {
    fn clone(&self) -> Self {
        Submitter {
            net: self.net.clone(),
            local: self.local.clone(),
            media: self.media.clone(),
            background: self.background.clone(),
            pending: Arc::clone(&self.pending),
        }
    }
}

impl<T: Send + 'static> Submitter<T> {
    /// 提交到 `lane`; `work` 返回 None 表示跳过（没有结果要回投）。
    pub fn submit<F>(&self, lane: Lane, work: F)
    where
        F: FnOnce() -> Option<T> + Send + 'static,
    {
        let jobs = match lane {
            Lane::Net => &self.net,
            Lane::Local => &self.local,
            Lane::Media => &self.media,
            Lane::Background => &self.background,
        };
        self.pending.fetch_add(1, Ordering::SeqCst);
        if jobs.send(Box::new(work)).is_err() {
            self.pending.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

pub struct Tasks<T> {
    submitter: Option<Submitter<T>>,
    results_tx: mpsc::Sender<T>,
    results_rx: mpsc::Receiver<T>,
    waker: Waker,
    workers: Vec<thread::JoinHandle<()>>,
    /// 已提交但结果尚未送达（或已跳过）的任务数
    pending: Arc<AtomicUsize>,
}

impl<T: Send + 'static> Tasks<T> {
    /// `workers` 个网络线程 + 1 个本地线程。
    pub fn new(workers: usize, waker: Waker) -> Self {
        Self::with_lanes(workers, 1, waker)
    }

    /// 网络队列 `net` 个线程, 本地队列 `local` 个线程（各至少 1 个）。
    pub fn with_lanes(net: usize, local: usize, waker: Waker) -> Self {
        let (results_tx, results_rx) = mpsc::channel::<T>();
        let pending = Arc::new(AtomicUsize::new(0));
        let mut workers = Vec::new();
        let mut lane = |name: &str, count: usize| {
            let (jobs_tx, jobs_rx) = mpsc::channel::<Job<T>>();
            let jobs_rx = Arc::new(Mutex::new(jobs_rx));
            for index in 0..count.max(1) {
                let jobs_rx = Arc::clone(&jobs_rx);
                let results_tx = results_tx.clone();
                let pending = Arc::clone(&pending);
                let handle = thread::Builder::new()
                    .name(format!("kn-{name}-{index}"))
                    .stack_size(WORKER_STACK)
                    .spawn(move || worker_loop(&jobs_rx, &results_tx, &waker, &pending))
                    .expect("spawn worker");
                workers.push(handle);
            }
            jobs_tx
        };
        let net = lane("net", net);
        let local = lane("local", local);
        let media = lane("media", 2);
        let background = lane("background", 1);
        let submitter = Submitter { net, local, media, background, pending: Arc::clone(&pending) };
        Tasks { submitter: Some(submitter), results_tx, results_rx, waker, workers, pending }
    }

    /// 提交后台工作（网络队列）；返回值会经 `drain()` 交回 UI 线程。
    pub fn spawn<F>(&self, work: F)
    where
        F: FnOnce() -> T + Send + 'static,
    {
        self.submit(Lane::Net, move || Some(work()));
    }

    /// 提交到指定队列; `work` 返回 None 表示跳过。
    pub fn submit<F>(&self, lane: Lane, work: F)
    where
        F: FnOnce() -> Option<T> + Send + 'static,
    {
        if let Some(s) = &self.submitter {
            s.submit(lane, work);
        }
    }

    /// 提交端（给任务里继续提交用）。线程池已关闭时是 None。
    pub fn submitter(&self) -> Option<Submitter<T>> {
        self.submitter.clone()
    }

    /// 没有在途任务（测试/预览用）。
    pub fn idle(&self) -> bool {
        self.pending.load(Ordering::SeqCst) == 0
    }

    /// 可从任意线程直接投递消息（例如网络线程）。
    pub fn poster(&self) -> Poster<T> {
        Poster { tx: self.results_tx.clone(), waker: self.waker }
    }

    /// 取出所有已完成的结果（UI 线程调用）。
    pub fn drain(&self) -> Vec<T> {
        self.results_rx.try_iter().collect()
    }
}

fn worker_loop<T>(jobs_rx: &Mutex<mpsc::Receiver<Job<T>>>, results_tx: &mpsc::Sender<T>, waker: &Waker, pending: &AtomicUsize) {
    loop {
        let job = {
            let guard = match jobs_rx.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            match guard.recv() {
                Ok(job) => job,
                Err(_) => return,
            }
        };
        // 单个任务 panic 不应拖垮线程池
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        let sent = match result {
            Ok(Some(result)) => Some(results_tx.send(result).is_ok()),
            Ok(None) | Err(_) => None,
        };
        pending.fetch_sub(1, Ordering::SeqCst);
        match sent {
            Some(false) => return,
            Some(true) => waker.wake(),
            None => {}
        }
    }
}

impl<T> Drop for Tasks<T> {
    fn drop(&mut self) {
        // 关闭任务通道, 空闲工作线程在 recv 失败后退出。
        // 不 join: 正在跑的任务可能卡在网络读上（每次读最多 30 s）。
        self.submitter.take();
        self.workers.clear();
    }
}

/// 可克隆、可跨线程的消息投递器。
pub struct Poster<T> {
    tx: mpsc::Sender<T>,
    waker: Waker,
}

impl<T> Clone for Poster<T> {
    fn clone(&self) -> Self {
        Poster { tx: self.tx.clone(), waker: self.waker }
    }
}

impl<T: Send + 'static> Poster<T> {
    pub fn post(&self, msg: T) {
        let _ = self.tx.send(msg);
        self.waker.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    type Cb<S> = Box<dyn FnOnce(&mut S) + Send>;

    fn wait_for<T: Send + 'static>(tasks: &Tasks<T>, n: usize) -> Vec<T> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got = Vec::new();
        while got.len() < n && Instant::now() < deadline {
            got.extend(tasks.drain());
            thread::sleep(Duration::from_millis(5));
        }
        got
    }

    #[test]
    fn results_run_on_caller_with_state() {
        let tasks: Tasks<Cb<Vec<u32>>> = Tasks::new(2, Waker::new().unwrap());
        for i in 0..10u32 {
            tasks.spawn(move || Box::new(move |state: &mut Vec<u32>| state.push(i * 2)) as Cb<Vec<u32>>);
        }
        let mut state = Vec::new();
        for cb in wait_for(&tasks, 10) {
            cb(&mut state);
        }
        state.sort();
        assert_eq!(state, (0..10).map(|i| i * 2).collect::<Vec<_>>());
    }

    #[test]
    fn poster_delivers_from_other_thread() {
        let tasks: Tasks<Cb<u32>> = Tasks::new(1, Waker::new().unwrap());
        let poster = tasks.poster();
        thread::spawn(move || poster.post(Box::new(|v: &mut u32| *v += 5))).join().unwrap();
        let mut v = 1;
        for cb in wait_for(&tasks, 1) {
            cb(&mut v);
        }
        assert_eq!(v, 6);
    }

    #[test]
    fn stuck_net_jobs_do_not_block_local_jobs() {
        let tasks: Tasks<u32> = Tasks::with_lanes(2, 1, Waker::new().unwrap());
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        for i in 0..3u32 {
            let rx = Arc::clone(&release_rx);
            tasks.spawn(move || {
                let _ = rx.lock().unwrap().recv_timeout(Duration::from_secs(10));
                i
            });
        }
        tasks.submit(Lane::Local, || Some(99));
        assert_eq!(wait_for(&tasks, 1), vec![99]);
        assert!(!tasks.idle());
        for _ in 0..3 {
            release_tx.send(()).unwrap();
        }
        let mut rest = wait_for(&tasks, 3);
        rest.sort();
        assert_eq!(rest, vec![0, 1, 2]);
    }

    #[test]
    fn skipped_job_delivers_nothing_and_counts_as_done() {
        let tasks: Tasks<u32> = Tasks::new(1, Waker::new().unwrap());
        tasks.submit(Lane::Net, || None);
        tasks.submit(Lane::Local, || None);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !tasks.idle() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(tasks.idle());
        assert!(tasks.drain().is_empty());
    }

    #[test]
    fn submitter_can_chain_from_a_job() {
        let tasks: Tasks<u32> = Tasks::new(1, Waker::new().unwrap());
        let next = tasks.submitter().unwrap();
        tasks.submit(Lane::Local, move || {
            next.submit(Lane::Net, || Some(2));
            Some(1)
        });
        let mut got = wait_for(&tasks, 2);
        got.sort();
        assert_eq!(got, vec![1, 2]);
    }

    #[test]
    fn panicking_job_does_not_kill_pool() {
        let tasks: Tasks<Cb<u32>> = Tasks::new(1, Waker::new().unwrap());
        tasks.spawn(|| panic!("boom"));
        tasks.spawn(|| Box::new(|v: &mut u32| *v = 7) as Cb<u32>);
        let mut v = 0;
        for cb in wait_for(&tasks, 1) {
            cb(&mut v);
        }
        assert_eq!(v, 7);
    }
}
