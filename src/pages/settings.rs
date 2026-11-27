//! Settings page (Windows 11 Task Manager layout).

use crate::app::{Ctx, Page, Speed, ThemeChoice};
use crate::ui::controls;
use crate::ui::theme::{font, semibold};
use eframe::egui::{self, Id, Ui, vec2};

fn section(ui: &mut Ui, cx: &Ctx, title: &str) {
    ui.add_space(14.0);
    ui.label(egui::RichText::new(title).font(semibold(14.0)).color(cx.p.text));
    ui.add_space(2.0);
}

pub fn ui(ui: &mut Ui, cx: &mut Ctx) {
    let p = cx.p.clone();
    egui::ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin { left: 56, right: 40, top: 32, bottom: 32 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ui.label(egui::RichText::new("Settings").font(semibold(28.0)).color(p.text));
            ui.add_space(10.0);

            section(ui, cx, "App theme");
            for (label, val) in [("Light", ThemeChoice::Light), ("Dark", ThemeChoice::Dark), ("Use system setting", ThemeChoice::System)] {
                if controls::radio(ui, &p, cx.s.theme == val, label).clicked() {
                    cx.s.theme = val;
                }
            }

            section(ui, cx, "Default start page");
            let pages = [Page::Processes, Page::Performance, Page::AppHistory, Page::Startup, Page::Users, Page::Details, Page::Services];
            let names: Vec<&str> = pages.iter().map(|p| p.title()).collect();
            let cur = pages.iter().position(|p| *p == cx.s.start_page).unwrap_or(0);
            if let Some(i) = controls::dropdown(ui, &p, Id::new("start_page"), cur, &names, 200.0) {
                cx.s.start_page = pages[i];
            }

            section(ui, cx, "Real time update speed");
            let speeds = [Speed::High, Speed::Normal, Speed::Low, Speed::Paused];
            let snames = ["High", "Normal", "Low", "Paused"];
            let cur = speeds.iter().position(|s| *s == cx.s.speed).unwrap_or(1);
            if let Some(i) = controls::dropdown(ui, &p, Id::new("speed"), cur, &snames, 200.0) {
                cx.s.speed = speeds[i];
            }

            section(ui, cx, "Window management");
            controls::checkbox(ui, &p, &mut cx.s.always_on_top, "Always on top");
            controls::checkbox(ui, &p, &mut cx.s.minimize_on_use, "Minimize on use");
            controls::checkbox(ui, &p, &mut cx.s.hide_when_minimized, "Hide when minimized");

            section(ui, cx, "Other options");
            controls::checkbox(ui, &p, &mut cx.s.full_account_name, "Show full account name");
            controls::checkbox(ui, &p, &mut cx.s.history_all, "Show history for all processes");
            controls::checkbox(ui, &p, &mut cx.s.confirm_efficiency, "Ask me before applying Efficiency mode");

            section(ui, cx, "About");
            ui.label(egui::RichText::new(format!("Task Manager for Linux  ·  Version {}", env!("CARGO_PKG_VERSION"))).font(font(13.0)).color(p.text2));
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(if cx.snap.hypr { "Window information from Hyprland" } else { "Window information unavailable (not running under Hyprland)" })
                    .font(font(12.0))
                    .color(p.text3),
            );
        });
    });
}
