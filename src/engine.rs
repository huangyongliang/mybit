use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use eframe::egui;
use librqbit::{
    DhtSessionConfig, ListenerMode, ListenerOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState, dht::DhtPersistenceConfig,
};
use tokio::{
    sync::{mpsc as async_mpsc, watch},
    time::{self, MissedTickBehavior},
};

use crate::{
    import::{self, Prepared, Preview, Source, Started},
    settings::{self, Settings},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Checking,
    Waiting,
    Downloading,
    Seeding,
    Paused,
    Error,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Checking => "校验中",
            Self::Waiting => "寻找节点",
            Self::Downloading => "下载中",
            Self::Seeding => "做种中",
            Self::Paused => "已暂停",
            Self::Error => "任务异常",
        }
    }
}

pub struct Task {
    pub id: usize,
    pub name: String,
    pub hash: String,
    pub folder: PathBuf,
    pub status: Status,
    pub finished: bool,
    pub total: u64,
    pub done: u64,
    pub uploaded: u64,
    pub down: u64,
    pub up: u64,
    pub peers: u32,
    pub seeders: u32,
    pub error: Option<String>,
}

impl Task {
    pub fn fraction(&self) -> f32 {
        if self.finished {
            1.0
        } else {
            (self.done as f64 / self.total.max(1) as f64).min(1.0) as f32
        }
    }
}

pub struct FileProgress {
    pub path: String,
    pub size: u64,
    pub done: u64,
    pub selected: bool,
}

#[derive(Default)]
pub struct Snapshot {
    pub tasks: Vec<Task>,
    pub files: Option<(usize, Vec<FileProgress>)>,
}

pub enum Command {
    Prepare(u64, Source),
    CancelPreview,
    Start {
        prepared: Arc<Prepared>,
        directory: PathBuf,
        selected: Vec<usize>,
    },
    SetPaused {
        id: usize,
        paused: bool,
    },
    Remove(usize),
    Select(Option<usize>),
    SaveSettings(Settings),
    Shutdown,
}

pub enum Event {
    Ready {
        settings: Settings,
        port: Option<u16>,
    },
    Preview(u64, std::result::Result<Preview, String>),
    Started(std::result::Result<Started, String>),
    SettingsSaved(std::result::Result<Settings, String>),
    Removed(usize),
    Error(String),
    Fatal(String),
}

pub struct Engine {
    commands: async_mpsc::UnboundedSender<Command>,
    pub events: mpsc::Receiver<Event>,
    pub snapshots: watch::Receiver<Arc<Snapshot>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Engine {
    pub fn launch(ctx: &egui::Context) -> Result<Self> {
        let (commands, rx) = async_mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::channel();
        let (snapshots, snapshot_rx) = watch::channel(Arc::new(Snapshot::default()));
        let ctx = ctx.clone();
        let thread = thread::Builder::new()
            .name("mybit-session".into())
            .spawn(move || {
                let send = |event| {
                    let _ = events.send(event);
                    ctx.request_repaint();
                };
                if let Err(err) = run(rx, &events, snapshots, &ctx) {
                    send(Event::Fatal(format!("{err:#}")));
                }
            })
            .context("无法启动下载线程")?;
        Ok(Self {
            commands,
            events: event_rx,
            snapshots: snapshot_rx,
            thread: Some(thread),
        })
    }

    pub fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.send(Command::Shutdown);
            let _ = thread.join();
        }
    }
}

fn run(
    rx: async_mpsc::UnboundedReceiver<Command>,
    events: &mpsc::Sender<Event>,
    snapshots: watch::Sender<Arc<Snapshot>>,
    ctx: &egui::Context,
) -> Result<()> {
    let state_dir = settings::state_dir()?;
    let _lock = settings::lock_session(&state_dir)?;
    let settings = Settings::load(&state_dir)?;
    let workers = thread::available_parallelism().map_or(4, |count| count.get().clamp(2, 8));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .context("无法初始化异步下载引擎")?;
    runtime.block_on(run_session(
        rx, events, snapshots, ctx, &state_dir, settings,
    ))
}

pub(crate) fn session_options(state_dir: &Path, settings: &Settings) -> SessionOptions {
    SessionOptions {
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpAndUtp,
            ..Default::default()
        }),
        dht: Some(DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig {
                config_filename: Some(state_dir.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        }),
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(state_dir.join("session")),
        }),
        fastresume: true,
        ratelimits: settings.limits(),
        ..Default::default()
    }
}

async fn run_session(
    mut commands: async_mpsc::UnboundedReceiver<Command>,
    events: &mpsc::Sender<Event>,
    snapshots: watch::Sender<Arc<Snapshot>>,
    ctx: &egui::Context,
    state_dir: &Path,
    settings: Settings,
) -> Result<()> {
    let session = Session::new_with_opts(
        settings.download_dir.clone(),
        session_options(state_dir, &settings),
    )
    .await
    .context("无法初始化 BT 会话")?;
    let send = |event| {
        let _ = events.send(event);
        ctx.request_repaint();
    };
    send(Event::Ready {
        settings,
        port: session.listen_addr().map(|addr| addr.port()),
    });
    let mut selected = None;
    let mut resolver: Option<tokio::task::JoinHandle<()>> = None;
    let mut tick = time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = tick.tick() => {
                if snapshots.borrow().tasks.is_empty() && session.with_torrents(|items| items.count()) == 0 {
                    continue;
                }
            }
            command = commands.recv() => match command {
                None | Some(Command::Shutdown) => break,
                Some(Command::Prepare(request, source)) => {
                    if let Some(previous) = resolver.take() {
                        previous.abort();
                    }
                    let (session, events, ctx) = (session.clone(), events.clone(), ctx.clone());
                    resolver = Some(tokio::spawn(async move {
                        let result = import::prepare(&session, source).await.map_err(|err| format!("{err:#}"));
                        let _ = events.send(Event::Preview(request, result));
                        ctx.request_repaint();
                    }));
                    continue;
                }
                Some(Command::CancelPreview) => {
                    if let Some(previous) = resolver.take() {
                        previous.abort();
                    }
                    continue;
                }
                Some(Command::Start { prepared, directory, selected: files }) => {
                    let result = import::start(&session, &prepared, &directory, files).await.map_err(|err| format!("{err:#}"));
                    if let Ok(started) = &result {
                        selected = Some(started.id);
                    }
                    send(Event::Started(result));
                }
                Some(Command::SetPaused { id, paused }) => {
                    if let Err(err) = set_paused(&session, id, paused).await {
                        send(Event::Error(format!("{err:#}")));
                    }
                }
                Some(Command::Remove(id)) => {
                    match session.delete(id.into(), false).await {
                        Ok(()) => {
                            if selected == Some(id) {
                                selected = None;
                            }
                            send(Event::Removed(id));
                        }
                        Err(err) => send(Event::Error(format!("无法移除任务：{err:#}"))),
                    }
                }
                Some(Command::Select(id)) => selected = id,
                Some(Command::SaveSettings(settings)) => {
                    let result = settings.save(state_dir).map(|()| {
                        let limits = settings.limits();
                        session.ratelimits.set_download_bps(limits.download_bps);
                        session.ratelimits.set_upload_bps(limits.upload_bps);
                        settings
                    }).map_err(|err| format!("{err:#}"));
                    send(Event::SettingsSaved(result));
                }
            },
        }
        snapshots.send_replace(Arc::new(snapshot(&session, selected)));
        ctx.request_repaint();
    }
    if let Some(resolver) = resolver {
        resolver.abort();
        let _ = resolver.await;
    }
    session.stop().await;
    Ok(())
}

async fn set_paused(session: &Arc<Session>, id: usize, paused: bool) -> Result<()> {
    let handle = session.get(id.into()).context("任务已从列表中移除")?;
    if paused {
        if !handle.is_paused() {
            session.pause(&handle).await.context("无法暂停任务")?;
        }
    } else if handle.live().is_none() {
        session.unpause(&handle).await.context("无法启动任务")?;
    }
    Ok(())
}

fn snapshot(session: &Session, selected: Option<usize>) -> Snapshot {
    let mut handles =
        session.with_torrents(|items| items.map(|(_, handle)| handle.clone()).collect::<Vec<_>>());
    handles.sort_unstable_by_key(|handle| std::cmp::Reverse(handle.id()));
    let mut files = None;
    let tasks = handles
        .into_iter()
        .map(|handle| {
            let stats = handle.stats();
            let (down, up, peers, seeders) = stats.live.as_ref().map_or((0, 0, 0, 0), |live| {
                (
                    live.download_speed.as_bytes(),
                    live.upload_speed.as_bytes(),
                    live.snapshot.peer_stats.live,
                    live.snapshot.peer_stats.live_seeders,
                )
            });
            let status = match stats.state {
                TorrentStatsState::Initializing { paused: false } => Status::Checking,
                TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true } => {
                    Status::Paused
                }
                TorrentStatsState::Live if stats.finished => Status::Seeding,
                TorrentStatsState::Live if peers == 0 => Status::Waiting,
                TorrentStatsState::Live => Status::Downloading,
                TorrentStatsState::Error => Status::Error,
            };
            if selected == Some(handle.id()) {
                let only_files = handle
                    .only_files()
                    .map(|ids| ids.into_iter().collect::<std::collections::HashSet<_>>());
                if let Some(metadata) = handle.metadata.load().as_ref() {
                    files = Some((
                        handle.id(),
                        metadata
                            .file_infos
                            .iter()
                            .enumerate()
                            .filter(|(_, file)| !file.attrs.padding)
                            .map(|(index, file)| FileProgress {
                                path: file.relative_filename.to_string_lossy().into_owned(),
                                size: file.len,
                                done: stats.file_progress.get(index).copied().unwrap_or(0),
                                selected: only_files
                                    .as_ref()
                                    .is_none_or(|ids| ids.contains(&index)),
                            })
                            .collect(),
                    ));
                }
            }
            let hash = handle.info_hash().as_string();
            Task {
                id: handle.id(),
                name: handle.name().unwrap_or_else(|| hash.clone()),
                hash,
                folder: handle.output_folder().to_owned(),
                status,
                finished: stats.finished,
                total: stats.total_bytes,
                done: stats.progress_bytes,
                uploaded: stats.uploaded_bytes,
                down,
                up,
                peers,
                seeders,
                error: stats.error,
            }
        })
        .collect();
    Snapshot { tasks, files }
}
