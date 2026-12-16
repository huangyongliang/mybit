use std::{path::PathBuf, sync::Arc};

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, RichText,
    Sense, Shape, Stroke, StrokeKind, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(244, 247, 252);
pub const WHITE: Color32 = Color32::WHITE;
pub const INK: Color32 = Color32::from_rgb(22, 36, 60);
pub const MUTED: Color32 = Color32::from_rgb(88, 105, 130);
pub const SUBTLE: Color32 = Color32::from_rgb(109, 124, 147);
pub const LINE: Color32 = Color32::from_rgb(224, 231, 242);
pub const BLUE: Color32 = Color32::from_rgb(34, 84, 221);
pub const BLUE_BG: Color32 = Color32::from_rgb(233, 240, 255);
pub const PURPLE: Color32 = Color32::from_rgb(104, 68, 189);
pub const PURPLE_BG: Color32 = Color32::from_rgb(241, 235, 253);
pub const GREEN: Color32 = Color32::from_rgb(6, 117, 90);
pub const GREEN_BG: Color32 = Color32::from_rgb(227, 248, 239);
pub const AMBER: Color32 = Color32::from_rgb(145, 86, 4);
pub const AMBER_BG: Color32 = Color32::from_rgb(255, 243, 217);
pub const RED: Color32 = Color32::from_rgb(173, 45, 58);
pub const RED_BG: Color32 = Color32::from_rgb(255, 237, 238);

pub fn setup(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut strong = fonts.families[&FontFamily::Proportional].clone();
    if let Some(windows) = std::env::var_os("WINDIR") {
        let folder = PathBuf::from(windows).join("Fonts");
        if let Ok(data) = std::fs::read(folder.join("segoeui.ttf")) {
            fonts
                .font_data
                .insert("Segoe UI".to_owned(), Arc::new(FontData::from_owned(data)));
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, "Segoe UI".into());
        }
        strong = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(folder.join("seguisb.ttf")) {
            fonts.font_data.insert(
                "Segoe UI Semibold".to_owned(),
                Arc::new(FontData::from_owned(data)),
            );
            strong.insert(0, "Segoe UI Semibold".into());
        }
        if let Ok(data) = std::fs::read(folder.join("msyh.ttc")) {
            fonts.font_data.insert(
                "Microsoft YaHei".to_owned(),
                Arc::new(FontData::from_owned(data)),
            );
            for family in fonts.families.values_mut() {
                family.push("Microsoft YaHei".into());
            }
            strong.push("Microsoft YaHei".into());
        }
    }
    fonts.families.insert(strong_family(), strong);
    ctx.set_fonts(fonts);

    let mut style = egui::Style {
        visuals: egui::Visuals::light(),
        ..Default::default()
    };
    style.visuals.override_text_color = Some(INK);
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = WHITE;
    style.visuals.extreme_bg_color = WHITE;
    style.visuals.faint_bg_color = BG;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.selection.bg_fill = BLUE_BG;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, BLUE);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(149, 173, 232));
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BLUE);
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.interact_size = vec2(36.0, 27.0);
    style.spacing.button_padding = vec2(10.0, 5.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    ctx.set_theme(egui::Theme::Light);
    ctx.set_style_of(egui::Theme::Light, style);
}

fn strong_family() -> FontFamily {
    FontFamily::Name("MyBit Semibold".into())
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, strong_family())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(strong(size)).color(INK)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).color(MUTED)
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(WHITE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(12)
}

pub fn modal(ctx: &egui::Context, id: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::new(id)).frame(
        egui::Frame::popup(&ctx.style())
            .fill(WHITE)
            .stroke(Stroke::new(1.0_f32, LINE))
            .corner_radius(12)
            .inner_margin(18.0),
    )
}

#[derive(Clone, Copy)]
pub enum Icon {
    Download,
    Upload,
    List,
    Check,
    Pause,
    Play,
    Plus,
    File,
    Link,
    Folder,
    Settings,
    Search,
    Peers,
    Trash,
    Alert,
    Copy,
    Close,
}

pub fn icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    use Icon::*;
    let scale = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - vec2(12.0, 12.0) * scale;
    let point = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let pen = Stroke::new(1.75 * scale, color);
    let line = |coords: &[(f32, f32)]| {
        painter.add(Shape::line(
            coords.iter().map(|(x, y)| point(*x, *y)).collect(),
            pen,
        ));
    };
    let circle = |x, y, r| painter.circle_stroke(point(x, y), r * scale, pen);
    let outline = |min: Pos2, max: Pos2, radius| {
        painter.rect_stroke(
            Rect::from_min_max(min, max),
            radius,
            pen,
            StrokeKind::Middle,
        );
    };
    match icon {
        Download => {
            line(&[(12., 3.5), (12., 15.)]);
            line(&[(7.5, 10.5), (12., 15.), (16.5, 10.5)]);
            line(&[(4., 15.), (4., 20.), (20., 20.), (20., 15.)]);
        }
        Upload => {
            line(&[(12., 16.), (12., 4.)]);
            line(&[(7.5, 8.5), (12., 4.), (16.5, 8.5)]);
            line(&[(4., 15.), (4., 20.), (20., 20.), (20., 15.)]);
        }
        List => {
            for y in [6., 12., 18.] {
                line(&[(4., y), (5., y)]);
                line(&[(9., y), (20., y)]);
            }
        }
        Check => line(&[(5., 12.), (10., 17.), (19., 7.)]),
        Pause => {
            line(&[(9., 5.), (9., 19.)]);
            line(&[(15., 5.), (15., 19.)]);
        }
        Play => line(&[(8., 5.), (19., 12.), (8., 19.), (8., 5.)]),
        Plus => {
            line(&[(12., 5.), (12., 19.)]);
            line(&[(5., 12.), (19., 12.)]);
        }
        File => {
            line(&[
                (6., 3.),
                (14., 3.),
                (19., 8.),
                (19., 21.),
                (6., 21.),
                (6., 3.),
            ]);
            line(&[(14., 3.), (14., 8.), (19., 8.)]);
            line(&[(9., 13.), (16., 13.)]);
            line(&[(9., 17.), (15., 17.)]);
        }
        Link => {
            line(&[
                (9., 10.),
                (12., 7.),
                (15., 4.),
                (18., 4.),
                (20., 6.),
                (20., 9.),
                (16., 13.),
            ]);
            line(&[
                (15., 14.),
                (9., 20.),
                (6., 20.),
                (4., 18.),
                (4., 15.),
                (8., 11.),
            ]);
        }
        Folder => line(&[
            (3., 6.),
            (10., 6.),
            (12., 8.),
            (21., 8.),
            (21., 19.),
            (3., 19.),
            (3., 6.),
        ]),
        Settings => {
            line(&[
                (9., 3.),
                (15., 3.),
                (16., 6.),
                (19., 7.),
                (21., 11.),
                (19., 14.),
                (19., 17.),
                (15., 21.),
                (12., 20.),
                (9., 21.),
                (5., 17.),
                (5., 14.),
                (3., 11.),
                (5., 7.),
                (8., 6.),
                (9., 3.),
            ]);
            circle(12., 12., 3.1);
        }
        Search => {
            circle(10.3, 10.3, 5.5);
            line(&[(14.6, 14.6), (20., 20.)]);
        }
        Peers => {
            circle(12., 5., 2.8);
            circle(4.8, 18., 2.8);
            circle(19.2, 18., 2.8);
            line(&[(10.6, 7.6), (6.2, 15.4)]);
            line(&[(13.4, 7.6), (17.8, 15.4)]);
            line(&[(7.6, 18.), (16.4, 18.)]);
        }
        Trash => {
            line(&[(4., 7.), (20., 7.)]);
            line(&[(8., 7.), (9., 4.), (15., 4.), (16., 7.)]);
            line(&[(6., 7.), (7., 21.), (17., 21.), (18., 7.)]);
            line(&[(10., 11.), (10., 17.)]);
            line(&[(14., 11.), (14., 17.)]);
        }
        Alert => {
            circle(12., 12., 8.);
            line(&[(12., 7.5), (12., 12.8)]);
            painter.circle_filled(point(12., 16.5), scale, color);
        }
        Copy => {
            outline(point(9., 8.), point(19., 21.), 2);
            line(&[(15., 5.), (15., 3.), (5., 3.), (5., 17.), (7., 17.)]);
        }
        Close => {
            line(&[(6., 6.), (18., 18.)]);
            line(&[(18., 6.), (6., 18.)]);
        }
    }
}

#[derive(Clone, Copy)]
pub enum Button {
    Primary,
    Secondary,
    Quiet,
    Danger,
}

pub fn button(
    ui: &mut egui::Ui,
    label: &str,
    symbol: Option<Icon>,
    kind: Button,
    enabled: bool,
) -> egui::Response {
    let font = strong(13.5);
    let icon_width = if symbol.is_some() { 23.0 } else { 0.0 };
    let text_color = if !enabled {
        SUBTLE
    } else {
        match kind {
            Button::Primary => WHITE,
            Button::Danger => RED,
            Button::Secondary | Button::Quiet => INK,
        }
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let width = 26.0 + icon_width + galley.size().x;
    let (_, response) = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_exact_size(vec2(width, 34.0), Sense::click())
        })
        .inner;
    let rect = response.rect;
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let hovered = response.hovered() || response.has_focus();
    let fill = match kind {
        Button::Primary if !enabled => LINE,
        Button::Primary if hovered => Color32::from_rgb(23, 62, 187),
        Button::Primary => BLUE,
        Button::Secondary if hovered => BG,
        Button::Secondary => WHITE,
        Button::Quiet if hovered => BLUE_BG,
        Button::Quiet => Color32::TRANSPARENT,
        Button::Danger if hovered => Color32::from_rgb(251, 219, 222),
        Button::Danger => RED_BG,
    };
    ui.painter().rect_filled(rect, 7, fill);
    if matches!(kind, Button::Secondary) || response.has_focus() {
        let border = if response.has_focus() { BLUE } else { LINE };
        ui.painter()
            .rect_stroke(rect, 7, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    }
    let x = rect.left() + 13.0;
    if let Some(symbol) = symbol {
        icon(
            ui.painter(),
            Rect::from_min_size(pos2(x, rect.center().y - 8.5), vec2(17.0, 17.0)),
            symbol,
            text_color,
        );
    }
    ui.painter().galley(
        pos2(x + icon_width, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn nav(
    ui: &mut egui::Ui,
    label: &str,
    symbol: Icon,
    count: Option<usize>,
    selected: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 39.0), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    if selected || response.hovered() {
        ui.painter()
            .rect_filled(rect, 7, if selected { BLUE_BG } else { BG });
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 7, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
    }
    let color = if selected { BLUE } else { MUTED };
    icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), Vec2::splat(19.0)),
        symbol,
        color,
    );
    ui.painter().text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        strong(14.0),
        if selected { BLUE } else { INK },
    );
    if let Some(count) = count {
        ui.painter().text(
            pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            count,
            strong(12.5),
            color,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut scaled = bytes as f64;
    for unit in UNITS {
        if scaled < 1024.0 || unit == "PiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{scaled:.1} {unit}")
            };
        }
        scaled /= 1024.0;
    }
    unreachable!()
}

pub fn speed(bytes_per_second: u64) -> String {
    format!("{}/s", size(bytes_per_second))
}
