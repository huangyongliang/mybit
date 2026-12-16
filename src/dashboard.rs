use std::collections::VecDeque;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Shape, Stroke, pos2, vec2,
};
use egui_extras::{Column, TableBuilder};

use crate::{
    engine::{FileProgress, Status, Task},
    style::{self, Icon},
};

#[derive(Default)]
pub struct History {
    down: VecDeque<u64>,
    up: VecDeque<u64>,
}

impl History {
    pub fn push(&mut self, down: u64, up: u64) {
        for (history, value) in [(&mut self.down, down), (&mut self.up, up)] {
            if history.len() == 60 {
                history.pop_front();
            }
            history.push_back(value);
        }
    }

    pub fn show(&self, ui: &mut egui::Ui, tasks: &[Task]) {
        let (down, up, peers, seeders) = tasks.iter().fold((0, 0, 0u64, 0u64), |totals, task| {
            (
                totals.0 + task.down,
                totals.1 + task.up,
                totals.2 + u64::from(task.peers),
                totals.3 + u64::from(task.seeders),
            )
        });
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.columns(3, |columns| {
            metric(
                &mut columns[0],
                "下载速度",
                style::speed(down),
                Icon::Download,
                (style::BLUE, style::BLUE_BG),
                Some(&self.down),
                None,
            );
            metric(
                &mut columns[1],
                "上传速度",
                style::speed(up),
                Icon::Upload,
                (style::PURPLE, style::PURPLE_BG),
                Some(&self.up),
                None,
            );
            metric(
                &mut columns[2],
                "连接节点",
                peers.to_string(),
                Icon::Peers,
                (style::GREEN, style::GREEN_BG),
                None,
                Some(format!("{seeders} 个做种节点")),
            );
        });
    }
}

fn metric(
    ui: &mut egui::Ui,
    label: &str,
    value: String,
    icon: Icon,
    colors: (Color32, Color32),
    history: Option<&VecDeque<u64>>,
    note: Option<String>,
) {
    style::card().inner_margin(14.0).show(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
        let glyph = Rect::from_min_size(rect.min, vec2(29.0, 29.0));
        let painter = ui.painter();
        painter.rect_filled(glyph, 8, colors.1);
        style::icon(painter, glyph.shrink(5.0), icon, colors.0);
        painter.text(
            pos2(glyph.right() + 9.0, glyph.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            style::MUTED,
        );
        painter.text(
            rect.left_bottom() + vec2(1.0, 0.0),
            Align2::LEFT_BOTTOM,
            value,
            style::strong(28.0),
            style::INK,
        );
        if let Some(history) = history {
            let width = (rect.width() * 0.32).clamp(42.0, 92.0);
            let area = Rect::from_min_max(
                pos2(rect.right() - width, rect.top() + 9.0),
                rect.right_bottom() - vec2(0.0, 4.0),
            );
            sparkline(ui, area, history, colors.0);
        }
        if let Some(note) = note {
            painter.text(
                rect.right_bottom() - vec2(0.0, 4.0),
                Align2::RIGHT_BOTTOM,
                note,
                FontId::proportional(12.0),
                style::MUTED,
            );
        }
    });
}

fn sparkline(ui: &egui::Ui, rect: Rect, series: &VecDeque<u64>, color: Color32) {
    let painter = ui.painter();
    let base = rect.bottom() - 4.0;
    painter.hline(rect.x_range(), base, Stroke::new(1.0_f32, style::LINE));
    let max = series.iter().copied().max().unwrap_or(0).max(1) as f32;
    let spacing = rect.width() / 59.0;
    let start = rect.right() - spacing * series.len().saturating_sub(1) as f32;
    let points: Vec<_> = series
        .iter()
        .enumerate()
        .map(|(index, value)| {
            pos2(
                start + index as f32 * spacing,
                base - (rect.height() - 7.0) * (*value as f32 / max),
            )
        })
        .collect();
    if points.len() > 1 && series.iter().any(|value| *value > 0) {
        painter.add(Shape::line(points, Stroke::new(1.7_f32, color)));
    }
    ui.interact(rect, ui.id().with("speed-history"), Sense::hover())
        .on_hover_text("最近一分钟的传输速度");
}

pub fn queue(
    ui: &mut egui::Ui,
    rows: &[&Task],
    selected: Option<usize>,
    empty: (&str, &str),
) -> Option<usize> {
    const HEADER_HEIGHT: f32 = 30.0;
    let height =
        (ui.available_height() - HEADER_HEIGHT - ui.spacing().item_spacing.y * 2.0).max(0.0);
    let mut clicked = None;
    let table = TableBuilder::new(ui)
        .id_salt("tasks")
        .striped(false)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::remainder().at_least(152.0).clip(true))
        .column(Column::exact(78.0))
        .column(Column::exact(115.0))
        .column(Column::exact(92.0))
        .column(Column::exact(93.0))
        .column(Column::exact(48.0))
        .min_scrolled_height(0.0)
        .auto_shrink([true, rows.is_empty()])
        .max_scroll_height(if rows.is_empty() { 0.0 } else { height });
    table
        .header(HEADER_HEIGHT, |mut header| {
            for (index, heading) in ["任务名称", "大小", "进度", "状态", "下载速度", "节点"]
                .into_iter()
                .enumerate()
            {
                header.col(|ui| {
                    if index == 0 {
                        ui.add_space(6.0);
                    }
                    ui.label(style::muted(heading));
                });
            }
        })
        .body(|body| {
            body.rows(47.0, rows.len(), |mut row| {
                let task = rows[row.index()];
                row.set_selected(selected == Some(task.id));
                row.col(|ui| {
                    ui.add_space(5.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                    ui.painter().rect_filled(rect, 7, style::BLUE_BG);
                    style::icon(ui.painter(), rect.shrink(5.5), Icon::File, style::BLUE);
                    ui.add(egui::Label::new(style::title(&task.name, 14.0)).truncate())
                        .on_hover_text(&task.name);
                });
                row.col(|ui| {
                    ui.label(style::muted(style::size(task.total)));
                });
                row.col(|ui| progress(ui, task));
                row.col(|ui| status_pill(ui, task));
                row.col(|ui| {
                    let value = if task.down > 0 {
                        style::speed(task.down)
                    } else {
                        "—".to_owned()
                    };
                    ui.label(RichText::new(value).size(13.0).color(if task.down > 0 {
                        style::INK
                    } else {
                        style::SUBTLE
                    }));
                });
                row.col(|ui| {
                    ui.label(style::muted(task.peers.to_string()));
                });
                if row.response().clicked() {
                    clicked = Some(task.id);
                }
            })
        });
    if rows.is_empty() {
        empty_state(ui, height, empty.0, empty.1);
    }
    clicked
}

fn progress(ui: &mut egui::Ui, task: &Task) {
    let fraction = task.fraction();
    let (track, _) = ui.allocate_exact_size(vec2(57.0, 6.0), Sense::hover());
    ui.painter().rect_filled(track, 3, style::LINE);
    if fraction > 0.0 {
        let fill = Rect::from_min_size(track.min, vec2(track.width() * fraction, track.height()));
        let color = if task.finished {
            style::GREEN
        } else {
            style::BLUE
        };
        ui.painter().rect_filled(fill, 3, color);
    }
    ui.label(style::muted(format!("{:.1}%", fraction * 100.0)));
}

fn status_pill(ui: &mut egui::Ui, task: &Task) {
    let (ink, bg) = match task.status {
        Status::Checking | Status::Waiting => (style::AMBER, style::AMBER_BG),
        Status::Downloading => (style::BLUE, style::BLUE_BG),
        Status::Seeding => (style::GREEN, style::GREEN_BG),
        Status::Paused => (style::MUTED, style::BG),
        Status::Error => (style::RED, style::RED_BG),
    };
    let label = task.status.label();
    let (rect, response) = ui.allocate_exact_size(
        vec2(17.0 + label.chars().count() as f32 * 13.0, 23.0),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 6, bg);
    ui.painter()
        .circle_filled(pos2(rect.left() + 8.0, rect.center().y), 2.5, ink);
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        ink,
    );
    if let Some(error) = &task.error {
        response.on_hover_text(error);
    }
}

fn empty_state(ui: &mut egui::Ui, height: f32, title: &str, hint: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    let center = rect.center() - vec2(0.0, 25.0);
    let plate = Rect::from_center_size(center - vec2(0.0, 13.0), vec2(72.0, 68.0));
    painter.rect_filled(plate.expand(6.0), 22, Color32::from_rgb(247, 249, 255));
    painter.rect_filled(plate, 17, style::BLUE_BG);
    style::icon(painter, plate.shrink(17.5), Icon::Download, style::BLUE);
    painter.circle_filled(
        plate.right_top() + vec2(7.0, 12.0),
        3.0,
        Color32::from_rgb(180, 200, 253),
    );
    painter.circle_filled(
        plate.left_bottom() + vec2(-7.0, -10.0),
        2.5,
        Color32::from_rgb(180, 200, 253),
    );
    painter.text(
        center + vec2(0.0, 41.0),
        Align2::CENTER_CENTER,
        title,
        style::strong(19.0),
        style::INK,
    );
    painter.text(
        center + vec2(0.0, 70.0),
        Align2::CENTER_CENTER,
        hint,
        FontId::proportional(13.0),
        style::MUTED,
    );
}

pub fn details(
    ui: &mut egui::Ui,
    task: &Task,
    files: Option<&[FileProgress]>,
    show_files: &mut bool,
) {
    style::card()
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_min_height(155.0);
            ui.horizontal(|ui| {
                ui.selectable_value(show_files, false, "任务详情");
                ui.selectable_value(show_files, true, "文件列表");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(style::muted(&task.name)).truncate())
                        .on_hover_text(&task.name);
                });
            });
            ui.separator();
            if *show_files {
                if let Some(files) = files {
                    file_progress(ui, files);
                } else {
                    ui.label(style::muted("正在读取文件列表…"));
                }
            } else {
                task_details(ui, task);
            }
        });
}

fn task_details(ui: &mut egui::Ui, task: &Task) {
    let eta = if task.status == Status::Downloading && task.down > 0 {
        format_duration(task.total.saturating_sub(task.done).div_ceil(task.down))
    } else {
        "—".to_owned()
    };
    ui.horizontal(|ui| {
        ui.label(style::muted(if task.status == Status::Checking {
            "已校验"
        } else {
            "已下载"
        }));
        ui.label(style::title(
            format!("{} / {}", style::size(task.done), style::size(task.total)),
            13.0,
        ));
        ui.add_space(10.0);
        ui.label(style::muted("已上传"));
        ui.label(style::title(
            format!("{} · {}", style::size(task.uploaded), style::speed(task.up)),
            13.0,
        ));
        ui.add_space(10.0);
        ui.label(style::muted("预计剩余"));
        ui.label(style::title(eta, 13.0));
    });
    ui.horizontal(|ui| {
        ui.label(style::muted("保存位置"));
        let path = task.folder.display().to_string();
        ui.add(egui::Label::new(path.as_str()).truncate())
            .on_hover_text(path);
    });
    ui.horizontal(|ui| {
        ui.label(style::muted("信息哈希"));
        ui.label(
            RichText::new(&task.hash)
                .monospace()
                .size(12.5)
                .color(style::INK),
        );
        if style::button(ui, "复制", Some(Icon::Copy), style::Button::Quiet, true).clicked() {
            ui.ctx().copy_text(task.hash.clone());
        }
    });
    if let Some(error) = &task.error {
        ui.add(egui::Label::new(RichText::new(error).color(style::RED)).truncate())
            .on_hover_text(error);
    }
}

fn file_progress(ui: &mut egui::Ui, files: &[FileProgress]) {
    TableBuilder::new(ui)
        .id_salt("task-files")
        .striped(true)
        .cell_layout(Layout::left_to_right(Align::Center))
        .column(Column::remainder().clip(true))
        .column(Column::exact(90.0))
        .column(Column::exact(103.0))
        .min_scrolled_height(0.0)
        .max_scroll_height(82.0)
        .header(22.0, |mut header| {
            for label in ["文件路径", "大小", "已下载"] {
                header.col(|ui| {
                    ui.label(style::muted(label));
                });
            }
        })
        .body(|body| {
            body.rows(24.0, files.len(), |mut row| {
                let file = &files[row.index()];
                row.col(|ui| {
                    ui.add(egui::Label::new(&file.path).truncate())
                        .on_hover_text(&file.path);
                });
                row.col(|ui| {
                    ui.label(style::muted(style::size(file.size)));
                });
                row.col(|ui| {
                    ui.label(style::muted(if file.selected {
                        style::size(file.done)
                    } else {
                        "未选择".into()
                    }));
                });
            })
        });
}

fn format_duration(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{} 小时 {} 分", seconds / 3600, seconds % 3600 / 60)
    } else if seconds >= 60 {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    } else {
        format!("{seconds} 秒")
    }
}
