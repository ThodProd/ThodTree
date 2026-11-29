#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod document_icons;
mod scan;
mod settings;
mod shell;
mod ui;
mod worker;

use eframe::egui;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn main() -> eframe::Result<()> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let option = args.first().and_then(|arg| arg.to_str());
    let hook = match option {
        Some("--install" | "--enable-menu") => Some(shell::set_enabled(true)),
        Some("--register-integrations") => Some(shell::configure()),
        Some("--disable-menu") => Some(shell::set_enabled(false)),
        Some("--uninstall") => Some(shell::cleanup()),
        Some("--scan-worker") => {
            match args.get(1) {
                Some(path) => complete_command(worker::run(
                    Path::new(path),
                    args.get(2).is_some_and(|arg| arg == "root"),
                )),
                None => std::process::exit(2),
            }
            return Ok(());
        }
        _ => None,
    };
    if let Some(result) = hook {
        complete_command(result);
        return Ok(());
    }
    let initial = args
        .get(usize::from(option == Some("--target")))
        .map(PathBuf::from);
    let icon = ico::IconDir::read(std::io::Cursor::new(include_bytes!(
        "../assets/thodtree.ico"
    )))
    .ok()
    .and_then(|dir| {
        dir.entries()
            .iter()
            .find(|entry| entry.width() == 64)?
            .decode()
            .ok()
    })
    .map(|image| egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.rgba_data().to_vec(),
    })
    .unwrap_or_default();

    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([720.0, 560.0])
            .with_icon(icon)
            .with_title("ThodTree"),
        ..Default::default()
    };
    eframe::run_native(
        "ThodTree",
        opts,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, initial)))),
    )
}

fn complete_command(result: Result<(), impl std::fmt::Display>) {
    if let Err(error) = result {
        eprintln!("ThodTree: {error}");
        std::process::exit(1);
    }
}
