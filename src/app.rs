use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

use crate::{
    dashboard::{self, History},
    dialogs::{self, Dialog, ImportDialog, Preferences},
    engine::{Command, Engine, Event, Snapshot, Status, Task},
    import::{Preview, Source},
    settings::Settings,
    style::{self, Button, Icon},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Active,
    Completed,
    Paused,
    Failed,
}

impl Filter {
    const ITEMS: [(Self, &str, Icon); 5] = [
        (Self::All, "全部任务", Icon::List),
        (Self::Active, "下载中", Icon::Download),
        (Self::Completed, "已完成", Icon::Check),
        (Self::Paused, "已暂停", Icon::Pause),
        (Self::Failed, "任务异常", Icon::Alert),
    ];

    fn label(self) -> &'static str {
        Self::ITEMS
            .iter()
            .find(|(filter, _, _)| *filter == self)
            .unwrap()
            .1
    }

    fn includes(self, task: &Task) -> bool {
        match self {
            Self::All => true,
            Self::Active => matches!(
                task.status,
                Status::Checking | Status::Waiting | Status::Downloading
            ),
            Self::Completed => task.finished,
            Self::Paused => task.status == Status::Paused,
            Self::Failed => task.status == Status::Error,
        }
    }
}

struct Notice {
    message: String,
    expires: Option<Instant>,
}

pub struct App {
    engine: Engine,
    settings: Option<Settings>,
    port: Option<u16>,
    startup_source: Option<Source>,
    fatal: Option<String>,
    dialog: Option<Dialog>,
    snapshot: Arc<Snapshot>,
    history: History,
    last_sample: Option<Instant>,
    filter: Filter,
    search: String,
    selected: Option<usize>,
    show_files: bool,
    notice: Option<Notice>,
}

impl App {
    pub fn new(ctx: &egui::Context, startup_source: Option<Source>) -> Result<Self> {
        style::setup(ctx);
        Ok(Self {
            engine: Engine::launch(ctx)?,
            settings: None,
            port: None,
            startup_source,
            fatal: None,
            dialog: None,
            snapshot: Arc::new(Snapshot::default()),
            history: History::default(),
            last_sample: None,
            filter: Filter::default(),
            search: String::new(),
            selected: None,
            show_files: false,
            notice: None,
        })
    }

    fn receive_updates(&mut self) {
        while let Ok(event) = self.engine.events.try_recv() {
            match event {
                Event::Ready { settings, port } => {
                    self.settings = Some(settings);
                    self.port = port;
                    if let Some(source) = self.startup_source.take() {
                        self.open_import(source, true);
                    }
                }
                Event::Preview(request, result) => {
                    if let Some(Dialog::Import(dialog)) = &mut self.dialog
                        && dialog.waiting == Some(request)
                    {
                        match result {
                            Ok(Preview::Files(prepared)) => dialog.show_preview(prepared),
                            Ok(Preview::Existing(id)) => self.reveal_task(id, "该任务已在列表中"),
                            Err(error) => {
                                dialog.waiting = None;
                                dialog.error = Some(error);
                            }
                        }
                    }
                }
                Event::Started(Ok(result)) => {
                    let message = if result.existing {
                        "该任务已在列表中"
                    } else {
                        "已添加下载任务"
                    };
                    self.reveal_task(result.id, message);
                }
                Event::Started(Err(error)) => {
                    if let Some(Dialog::Import(dialog)) = &mut self.dialog {
                        dialog.sending = false;
                        dialog.error = Some(error);
                    }
                }
                Event::SettingsSaved(Ok(settings)) => {
                    self.settings = Some(settings);
                    self.dialog = None;
                    self.notify("已保存设置");
                }
                Event::SettingsSaved(Err(error)) => {
                    if let Some(Dialog::Preferences(dialog)) = &mut self.dialog {
                        dialog.sending = false;
                        dialog.error = Some(error);
                    }
                }
                Event::Removed(id) => {
                    if self.selected == Some(id) {
                        self.selected = None;
                    }
                    self.notify("已移除任务");
                }
                Event::Error(error) => self.show_error(error),
                Event::Fatal(error) => self.fatal = Some(error),
            }
        }
        if self.engine.snapshots.has_changed().unwrap_or(false) {
            self.snapshot = self.engine.snapshots.borrow_and_update().clone();
            if self.snapshot.tasks.is_empty() {
                self.history = History::default();
                self.last_sample = None;
            } else if self
                .last_sample
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(900))
            {
                let down = self.snapshot.tasks.iter().map(|task| task.down).sum();
                let up = self.snapshot.tasks.iter().map(|task| task.up).sum();
                self.history.push(down, up);
                self.last_sample = Some(Instant::now());
            }
        }
    }

    fn reveal_task(&mut self, id: usize, notice: &str) {
        self.dialog = None;
        self.search.clear();
        self.filter = Filter::All;
        self.select(Some(id));
        self.notify(notice);
    }

    fn select(&mut self, id: Option<usize>) {
        self.selected = id;
        self.engine.send(Command::Select(id));
    }

    fn ready(&self) -> bool {
        self.settings.is_some() && self.fatal.is_none()
    }

    fn open_import(&mut self, source: Source, preview: bool) {
        if let Some(settings) = &self.settings {
            let mut dialog = ImportDialog::new(settings.download_dir.clone(), source);
            if preview {
                dialog.begin_preview(&self.engine);
            }
            self.dialog = Some(Dialog::Import(dialog));
        }
    }

    fn browse_torrent(&mut self, frame: &eframe::Frame) {
        if let Some(path) = dialogs::pick_torrent(frame) {
            self.open_import(Source::Torrent(path), true);
        }
    }

    fn open_preferences(&mut self) {
        if let Some(settings) = &self.settings {
            self.dialog = Some(Dialog::Preferences(Preferences {
                settings: settings.clone(),
                sending: false,
                error: None,
            }));
        }
    }

    fn notify(&mut self, message: &str) {
        self.notice = Some(Notice {
            message: message.into(),
            expires: Some(Instant::now() + Duration::from_secs(4)),
        });
    }

    fn show_error(&mut self, message: String) {
        self.notice = Some(Notice {
            message,
            expires: None,
        });
    }

    fn open_folder(&mut self, path: &Path, create: bool) {
        if let Err(err) = open_folder(path, create) {
            self.show_error(format!("{err:#}"));
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !self.ready() || self.dialog.is_some() {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::O)) {
            self.browse_torrent(frame);
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::L)) {
            self.open_import(Source::Magnet(String::new()), false);
            return;
        }
        let (hovered, dropped) = ctx.input(|input| {
            (
                !input.raw.hovered_files.is_empty(),
                input.raw.dropped_files.clone(),
            )
        });
        if let [file] = dropped.as_slice() {
            if let Some(path) = file.path.as_ref().filter(|path| is_torrent(path)) {
                self.open_import(Source::Torrent(path.clone()), true);
            } else {
                self.show_error("请拖入 .torrent 种子文件".into());
            }
        } else if !dropped.is_empty() {
            self.show_error("请一次拖入一个 .torrent 种子文件".into());
        }
        if hovered {
            let layer =
                egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop-highlight"));
            ctx.layer_painter(layer).rect_stroke(
                ctx.content_rect().shrink(7.0),
                12,
                egui::Stroke::new(2.0_f32, style::BLUE),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context, tasks: &[Task]) {
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(202.0)
            .frame(
                egui::Frame::new()
                    .fill(style::WHITE)
                    .inner_margin(egui::Margin::symmetric(14, 18)),
            )
            .show(ctx, |ui| {
                ui.set_width(174.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    ui.painter().rect_filled(rect, 11, style::BLUE);
                    style::icon(ui.painter(), rect.shrink(8.0), Icon::Download, style::WHITE);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(style::title("MyBit", 22.0));
                        ui.label(style::muted("BT 下载管理器"));
                    });
                });
                ui.add_space(31.0);
                ui.label(style::muted("任务分类"));
                ui.add_space(3.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for (filter, label, icon) in Filter::ITEMS {
                    let count = tasks.iter().filter(|task| filter.includes(task)).count();
                    if style::nav(ui, label, icon, Some(count), self.filter == filter) {
                        self.filter = filter;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(9.0, 14.0), Sense::hover());
                        let (label, color) = if self.fatal.is_some() {
                            ("引擎启动失败", style::RED)
                        } else if self.ready() {
                            ("引擎已就绪", style::GREEN)
                        } else {
                            ("引擎启动中", style::AMBER)
                        };
                        ui.painter().circle_filled(rect.center(), 3.4, color);
                        ui.label(style::muted(label));
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_enabled_ui(self.ready(), |ui| {
                        if style::nav(ui, "偏好设置", Icon::Settings, None, false) {
                            self.open_preferences();
                        }
                    });
                    ui.add_enabled_ui(self.ready(), |ui| {
                        if style::nav(ui, "下载目录", Icon::Folder, None, false)
                            && let Some(path) = self
                                .settings
                                .as_ref()
                                .map(|settings| settings.download_dir.clone())
                        {
                            self.open_folder(&path, true);
                        }
                    });
                });
            });
    }

    fn footer(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(style::BG)
                    .inner_margin(egui::Margin::symmetric(24, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(settings) = &self.settings {
                        let path = settings.download_dir.display().to_string();
                        ui.label(style::muted("默认目录"));
                        let width = (ui.available_width() - 190.0).max(0.0);
                        ui.allocate_ui_with_layout(
                            vec2(width, 17.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add(egui::Label::new(style::muted(&path)).truncate())
                                    .on_hover_text(path);
                            },
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(port) = self.port {
                            ui.label(style::muted(format!("TCP / uTP   ·   监听 {port}")));
                        }
                    });
                });
            });
    }

    fn show_notice(&mut self, ui: &mut egui::Ui) {
        let Some(notice) = &self.notice else { return };
        if let Some(expiry) = notice.expires {
            let remaining = expiry.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.notice = None;
                return;
            }
            ui.ctx().request_repaint_after(remaining);
        }
        let (ink, fill, icon) = if notice.expires.is_some() {
            (style::BLUE, style::BLUE_BG, Icon::Check)
        } else {
            (style::RED, style::RED_BG, Icon::Alert)
        };
        let close = egui::Frame::new()
            .fill(fill)
            .inner_margin(7.0)
            .corner_radius(8)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                    style::icon(ui.painter(), rect, icon, ink);
                    let width = (ui.available_width() - 34.0).max(0.0);
                    ui.add_sized(
                        [width, 21.0],
                        egui::Label::new(RichText::new(&notice.message).color(ink)).truncate(),
                    )
                    .on_hover_text(&notice.message);
                    let (rect, click) = ui.allocate_exact_size(vec2(21.0, 21.0), Sense::click());
                    style::icon(ui.painter(), rect.shrink(3.0), Icon::Close, ink);
                    click.on_hover_text("关闭提示").clicked()
                })
                .inner
            })
            .inner;
        if close {
            self.notice = None;
        }
    }

    fn content(&mut self, ctx: &egui::Context, frame: &eframe::Frame, snapshot: &Snapshot) {
        let tasks = &snapshot.tasks;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(style::BG)
                    .inner_margin(egui::Margin::symmetric(24, 18)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(style::title("下载管理", 32.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if style::button(
                            ui,
                            "添加种子",
                            Some(Icon::Plus),
                            Button::Primary,
                            self.ready(),
                        )
                        .on_hover_text("选择 .torrent 文件（Ctrl+O）")
                        .clicked()
                        {
                            self.browse_torrent(frame);
                        }
                        if style::button(
                            ui,
                            "磁力链接",
                            Some(Icon::Link),
                            Button::Secondary,
                            self.ready(),
                        )
                        .on_hover_text("粘贴磁力链接（Ctrl+L）")
                        .clicked()
                        {
                            self.open_import(Source::Magnet(String::new()), false);
                        }
                    });
                });
                ui.add_space(9.0);
                self.history.show(ui, tasks);
                ui.add_space(7.0);
                self.show_notice(ui);
                let search = self.search.trim().to_lowercase();
                let rows: Vec<_> = tasks
                    .iter()
                    .filter(|task| {
                        self.filter.includes(task)
                            && (search.is_empty()
                                || task.name.to_lowercase().contains(&search)
                                || task.hash.contains(&search))
                    })
                    .collect();
                let selected = rows
                    .iter()
                    .copied()
                    .find(|task| Some(task.id) == self.selected);
                if let Some(task) = selected {
                    let files = snapshot
                        .files
                        .as_ref()
                        .filter(|(id, _)| *id == task.id)
                        .map(|(_, files)| files.as_slice());
                    egui::TopBottomPanel::bottom("task-details")
                        .exact_height(193.0)
                        .show_separator_line(false)
                        .frame(egui::Frame::new().inner_margin(egui::Margin {
                            top: 9,
                            ..egui::Margin::ZERO
                        }))
                        .show_inside(ui, |ui| {
                            dashboard::details(ui, task, files, &mut self.show_files);
                        });
                }
                self.queue_panel(ui, &rows, selected);
            });
    }

    fn queue_panel(&mut self, ui: &mut egui::Ui, rows: &[&Task], selected: Option<&Task>) {
        style::card()
            .inner_margin(egui::Margin::symmetric(13, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(style::title(self.filter.label(), 19.0));
                    ui.label(style::muted(format!("{} 个", rows.len())));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("搜索名称或哈希")
                                .background_color(style::BG)
                                .desired_width(154.0)
                                .margin(vec2(9.0, 5.0)),
                        );
                        let (rect, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
                        style::icon(ui.painter(), rect, Icon::Search, style::MUTED);
                    });
                });
                ui.separator();
                self.task_actions(ui, selected);
                ui.separator();
                let empty = if let Some(error) = &self.fatal {
                    ("下载引擎启动失败", error.as_str())
                } else if !self.ready() {
                    ("正在启动下载引擎", "正在读取本地任务和网络设置。")
                } else if !self.search.trim().is_empty() {
                    ("没有匹配的任务", "试试其他任务名称或信息哈希。")
                } else if self.filter != Filter::All {
                    ("此分类暂无任务", "可在左侧切换分类查看其他任务。")
                } else {
                    (
                        "暂无下载任务",
                        "添加种子、粘贴磁力链接，或将 .torrent 文件拖到窗口。",
                    )
                };
                if let Some(id) = dashboard::queue(ui, rows, self.selected, empty) {
                    self.select(Some(id));
                }
            });
    }

    fn task_actions(&mut self, ui: &mut egui::Ui, selected: Option<&Task>) {
        ui.horizontal(|ui| {
            let can_resume =
                selected.is_some_and(|task| matches!(task.status, Status::Paused | Status::Error));
            let can_pause = selected.is_some() && !can_resume;
            let resume_label = if selected.is_some_and(|task| task.status == Status::Error) {
                "重试"
            } else {
                "继续"
            };
            if style::button(
                ui,
                resume_label,
                Some(Icon::Play),
                Button::Quiet,
                can_resume,
            )
            .clicked()
                && let Some(task) = selected
            {
                self.engine.send(Command::SetPaused {
                    id: task.id,
                    paused: false,
                });
            }
            if style::button(ui, "暂停", Some(Icon::Pause), Button::Quiet, can_pause).clicked()
                && let Some(task) = selected
            {
                self.engine.send(Command::SetPaused {
                    id: task.id,
                    paused: true,
                });
            }
            if style::button(
                ui,
                "打开目录",
                Some(Icon::Folder),
                Button::Quiet,
                selected.is_some(),
            )
            .clicked()
                && let Some(task) = selected
            {
                self.open_folder(&task.folder, false);
            }
            if style::button(
                ui,
                "移除",
                Some(Icon::Trash),
                Button::Quiet,
                selected.is_some(),
            )
            .clicked()
                && let Some(task) = selected
            {
                self.dialog = Some(Dialog::Remove {
                    id: task.id,
                    name: task.name.clone(),
                });
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.receive_updates();
        self.shortcuts(ctx, frame);
        let snapshot = self.snapshot.clone();
        self.sidebar(ctx, &snapshot.tasks);
        self.footer(ctx);
        self.content(ctx, frame, &snapshot);
        if let Some(mut dialog) = self.dialog.take() {
            let keep = match &mut dialog {
                Dialog::Import(import) => import.show(ctx, frame, &self.engine),
                Dialog::Preferences(preferences) => preferences.show(ctx, frame, &self.engine),
                Dialog::Remove { id, name } => {
                    dialogs::confirm_remove(ctx, &self.engine, *id, name)
                }
            };
            if keep {
                self.dialog = Some(dialog);
            }
        }
    }
}

fn is_torrent(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
}

fn open_folder(path: &Path, create: bool) -> Result<()> {
    if create {
        std::fs::create_dir_all(path).context("无法创建下载目录")?;
    }
    anyhow::ensure!(path.is_dir(), "下载目录不可用：{}", path.display());
    let program = if cfg!(target_os = "windows") {
        std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("explorer.exe")
    } else if cfg!(target_os = "macos") {
        PathBuf::from("open")
    } else {
        PathBuf::from("xdg-open")
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .context("无法打开下载目录")?;
    Ok(())
}
