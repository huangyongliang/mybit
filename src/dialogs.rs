use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use eframe::egui::{self, Align, Layout, RichText, vec2};
use egui_extras::{Column, TableBuilder};

use crate::{
    engine::{Command, Engine},
    import::{Prepared, Source},
    settings::{MAX_LIMIT, MIN_LIMIT, Settings},
    style::{self, Button, Icon},
};

pub enum Dialog {
    Import(ImportDialog),
    Preferences(Preferences),
    Remove { id: usize, name: String },
}

#[derive(PartialEq, Eq)]
enum InputMode {
    Torrent,
    Magnet,
}

pub struct ImportDialog {
    mode: InputMode,
    torrent: Option<PathBuf>,
    magnet: String,
    directory: PathBuf,
    pub waiting: Option<u64>,
    prepared: Option<Arc<Prepared>>,
    checked: Vec<bool>,
    pub sending: bool,
    pub error: Option<String>,
}

impl ImportDialog {
    pub fn new(directory: PathBuf, source: Source) -> Self {
        let (mode, torrent, magnet) = match source {
            Source::Torrent(path) => (InputMode::Torrent, Some(path), String::new()),
            Source::Magnet(text) => (InputMode::Magnet, None, text),
        };
        Self {
            mode,
            torrent,
            magnet,
            directory,
            waiting: None,
            prepared: None,
            checked: Vec::new(),
            sending: false,
            error: None,
        }
    }

    pub fn begin_preview(&mut self, engine: &Engine) {
        static NEXT_REQUEST: AtomicU64 = AtomicU64::new(0);
        let source = match self.mode {
            InputMode::Torrent => self.torrent.clone().map(Source::Torrent),
            InputMode::Magnet => Some(Source::Magnet(self.magnet.clone())),
        };
        let Some(source) = source else { return };
        let request = NEXT_REQUEST.fetch_add(1, Ordering::Relaxed);
        if engine.send(Command::Prepare(request, source)) {
            self.waiting = Some(request);
            self.error = None;
        } else {
            self.error = Some("下载引擎已停止".into());
        }
    }

    pub fn show_preview(&mut self, prepared: Prepared) {
        self.waiting = None;
        self.checked = prepared.files.iter().map(|file| file.checked).collect();
        self.prepared = Some(Arc::new(prepared));
    }

    pub fn show(&mut self, ctx: &egui::Context, frame: &eframe::Frame, engine: &Engine) -> bool {
        let modal = style::modal(ctx, "import").show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(style::title("添加下载", 23.0));
            ui.add_space(5.0);
            if self.waiting.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if self.mode == InputMode::Magnet {
                        "正在寻找节点并获取种子信息…"
                    } else {
                        "正在读取种子文件…"
                    });
                });
                ui.add_space(10.0);
            } else if let Some(prepared) = self.prepared.clone() {
                self.file_picker(ui, &prepared);
            } else {
                self.source_input(ui, frame);
            }
            ui.separator();
            ui.add_enabled_ui(!self.sending, |ui| {
                directory_field(ui, frame, &mut self.directory)
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(style::RED));
            }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.waiting.is_some() {
                    return style::button(ui, "取消", None, Button::Secondary, true).clicked();
                }
                if let Some(prepared) = self.prepared.clone() {
                    let enabled = !self.sending && self.checked.iter().any(|checked| *checked);
                    let label = if self.sending {
                        "正在添加…"
                    } else {
                        "开始下载"
                    };
                    if style::button(ui, label, Some(Icon::Download), Button::Primary, enabled)
                        .clicked()
                    {
                        let selected = prepared
                            .files
                            .iter()
                            .zip(&self.checked)
                            .filter_map(|(file, checked)| checked.then_some(file.index))
                            .collect();
                        self.sending = engine.send(Command::Start {
                            prepared,
                            directory: self.directory.clone(),
                            selected,
                        });
                        if self.sending {
                            self.error = None;
                        } else {
                            self.error = Some("下载引擎已停止".into());
                        }
                    }
                    if style::button(ui, "返回", None, Button::Secondary, !self.sending).clicked()
                    {
                        self.prepared = None;
                        self.error = None;
                    }
                } else {
                    let ready = match self.mode {
                        InputMode::Torrent => self.torrent.is_some(),
                        InputMode::Magnet => !self.magnet.trim().is_empty(),
                    };
                    if style::button(ui, "读取文件列表", None, Button::Primary, ready).clicked()
                    {
                        self.begin_preview(engine);
                    }
                }
                style::button(ui, "取消", None, Button::Quiet, !self.sending).clicked()
            })
            .inner
        });
        let closing = !self.sending && (modal.inner || modal.should_close());
        if closing && self.waiting.is_some() {
            engine.send(Command::CancelPreview);
        }
        !closing
    }

    fn source_input(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.mode, InputMode::Torrent, "种子文件");
            ui.selectable_value(&mut self.mode, InputMode::Magnet, "磁力链接");
        });
        match self.mode {
            InputMode::Torrent => {
                ui.horizontal(|ui| {
                    if style::button(
                        ui,
                        "选择 .torrent",
                        Some(Icon::File),
                        Button::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        self.torrent = pick_torrent(frame).or_else(|| self.torrent.take());
                        self.error = None;
                    }
                    if let Some(path) = &self.torrent {
                        let display = path.display().to_string();
                        ui.add(egui::Label::new(style::muted(&display)).truncate())
                            .on_hover_text(display);
                    }
                });
            }
            InputMode::Magnet => {
                let input = ui.add(
                    egui::TextEdit::multiline(&mut self.magnet)
                        .hint_text("粘贴 magnet:?xt=urn:btih:… 或 v1 信息哈希")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                if input.changed() {
                    self.error = None;
                }
            }
        }
    }

    fn file_picker(&mut self, ui: &mut egui::Ui, prepared: &Prepared) {
        ui.add(egui::Label::new(style::title(&prepared.name, 17.0)).truncate())
            .on_hover_text(&prepared.name);
        let mut count = 0;
        let mut bytes = 0u64;
        for (file, checked) in prepared.files.iter().zip(&self.checked) {
            if *checked {
                count += 1;
                bytes = bytes.saturating_add(file.size);
            }
        }
        ui.horizontal(|ui| {
            ui.label(style::muted(format!(
                "已选 {count} / {} 个文件 · {}",
                prepared.files.len(),
                style::size(bytes)
            )));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let all = count == prepared.files.len();
                if style::button(
                    ui,
                    if all { "清空选择" } else { "全选" },
                    None,
                    Button::Quiet,
                    !self.sending,
                )
                .clicked()
                {
                    self.checked.fill(!all);
                }
            });
        });
        ui.add_enabled_ui(!self.sending, |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::exact(28.0))
                .column(Column::remainder())
                .column(Column::exact(90.0))
                .max_scroll_height(236.0)
                .body(|body| {
                    body.rows(28.0, prepared.files.len(), |mut row| {
                        let index = row.index();
                        let file = &prepared.files[index];
                        row.col(|ui| {
                            ui.checkbox(&mut self.checked[index], "");
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&file.path).truncate())
                                .on_hover_text(&file.path);
                        });
                        row.col(|ui| {
                            ui.label(style::muted(style::size(file.size)));
                        });
                    })
                });
        });
    }
}

pub struct Preferences {
    pub settings: Settings,
    pub sending: bool,
    pub error: Option<String>,
}

impl Preferences {
    pub fn show(&mut self, ctx: &egui::Context, frame: &eframe::Frame, engine: &Engine) -> bool {
        let modal = style::modal(ctx, "settings").show(ctx, |ui| {
            ui.set_width(455.0);
            ui.label(style::title("偏好设置", 23.0));
            ui.add_space(10.0);
            ui.add_enabled_ui(!self.sending, |ui| {
                directory_field(ui, frame, &mut self.settings.download_dir);
                ui.add_space(8.0);
                ui.separator();
                ui.label(style::title("全局传输限速", 15.0));
                egui::Grid::new("speed-limits")
                    .spacing(vec2(24.0, 7.0))
                    .show(ui, |ui| {
                        ui.label("下载");
                        ui.add(
                            egui::DragValue::new(&mut self.settings.download_limit)
                                .range(0..=MAX_LIMIT)
                                .suffix(" KiB/s"),
                        );
                        ui.end_row();
                        ui.label("上传");
                        ui.add(
                            egui::DragValue::new(&mut self.settings.upload_limit)
                                .range(0..=MAX_LIMIT)
                                .suffix(" KiB/s"),
                        );
                        ui.end_row();
                    });
                ui.label(style::muted(format!(
                    "填 0 表示不限速，最低限速为 {MIN_LIMIT} KiB/s。"
                )));
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(style::RED));
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.sending {
                    "正在保存…"
                } else {
                    "保存设置"
                };
                if style::button(ui, label, None, Button::Primary, !self.sending).clicked() {
                    self.sending = engine.send(Command::SaveSettings(self.settings.clone()));
                    self.error = (!self.sending).then(|| "下载引擎已停止".into());
                }
                style::button(ui, "取消", None, Button::Quiet, !self.sending).clicked()
            })
            .inner
        });
        self.sending || !(modal.inner || modal.should_close())
    }
}

pub fn confirm_remove(ctx: &egui::Context, engine: &Engine, id: usize, name: &str) -> bool {
    let modal = style::modal(ctx, "remove").show(ctx, |ui| {
        ui.set_width(420.0);
        ui.label(style::title("从列表移除任务？", 22.0));
        ui.add(egui::Label::new(name).truncate())
            .on_hover_text(name);
        ui.label(style::muted("移除后可在下载目录中访问已保存的文件。"));
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if style::button(ui, "移除任务", Some(Icon::Trash), Button::Danger, true).clicked()
            {
                engine.send(Command::Remove(id));
                return true;
            }
            style::button(ui, "取消", None, Button::Secondary, true).clicked()
        })
        .inner
    });
    !(modal.inner || modal.should_close())
}

pub fn pick_torrent(frame: &eframe::Frame) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_parent(frame)
        .set_title("选择 BT 种子")
        .add_filter("BT 种子", &["torrent"])
        .pick_file()
}

fn directory_field(ui: &mut egui::Ui, frame: &eframe::Frame, path: &mut PathBuf) {
    ui.label(style::title("保存目录", 14.0));
    ui.horizontal(|ui| {
        if style::button(ui, "浏览", Some(Icon::Folder), Button::Secondary, true).clicked() {
            let picker = rfd::FileDialog::new()
                .set_parent(frame)
                .set_title("选择下载目录");
            if let Some(directory) = picker.set_directory(existing_parent(path)).pick_folder() {
                *path = directory;
            }
        }
        let display = path.display().to_string();
        ui.add(egui::Label::new(&display).truncate())
            .on_hover_text(display);
    });
}

fn existing_parent(path: &Path) -> &Path {
    path.ancestors().find(|part| part.is_dir()).unwrap_or(path)
}
