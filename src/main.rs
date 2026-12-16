#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod dashboard;
mod dialogs;
mod engine;
mod import;
mod settings;
mod style;
#[cfg(test)]
mod tests;

use std::{path::PathBuf, sync::Arc};

use eframe::egui;

fn main() {
    let source = std::env::args_os().nth(1).map(|argument| {
        if let Some(magnet) = argument
            .to_str()
            .filter(|text| text.to_ascii_lowercase().starts_with("magnet:"))
        {
            import::Source::Magnet(magnet.to_owned())
        } else {
            import::Source::Torrent(PathBuf::from(argument))
        }
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MyBit")
            .with_inner_size([1170.0, 755.0])
            .with_min_inner_size([930.0, 665.0])
            .with_icon(Arc::new(window_icon())),
        ..Default::default()
    };
    if let Err(error) = eframe::run_native(
        "MyBit",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, source)?))),
    ) {
        rfd::MessageDialog::new()
            .set_title("MyBit 无法启动")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn window_icon() -> egui::IconData {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64i32 {
        for x in 0..64i32 {
            let radius_x = (x - 32).abs().saturating_sub(17).max(0);
            let radius_y = (y - 32).abs().saturating_sub(17).max(0);
            let alpha = if radius_x.pow(2) + radius_y.pow(2) <= 14i32.pow(2) {
                255
            } else {
                0
            };
            let shaft = (29..=34).contains(&x) && (14..=35).contains(&y);
            let chevron = (26..=38).contains(&y) && ((x - 32).abs() + y - 36).abs() <= 3;
            let tray = ((16..=20).contains(&x) || (43..=47).contains(&x)) && (36..=49).contains(&y)
                || (16..=47).contains(&x) && (45..=49).contains(&y);
            let color = if shaft || chevron || tray {
                [255, 255, 255]
            } else {
                [34, 84, 221]
            };
            rgba.extend_from_slice(&[color[0], color[1], color[2], alpha]);
        }
    }
    egui::IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
