#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use task_manager::app;

fn icon() -> egui::IconData {
    // A small blue "monitor with pulse line" icon rendered at startup.
    let s = 64usize;
    let mut rgba = vec![0u8; s * s * 4];
    let mut put = |x: usize, y: usize, c: [u8; 4]| {
        if x < s && y < s {
            let i = (y * s + x) * 4;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    };
    let blue = [0x1F, 0x7A, 0xC9, 255];
    let screen = [0xE8, 0xF4, 0xFC, 255];
    let green = [0x15, 0x9A, 0x55, 255];
    for y in 4..48 {
        for x in 2..62 {
            let border = !(6..44).contains(&y) || !(6..58).contains(&x);
            put(x, y, if border { blue } else { screen });
        }
    }
    for y in 48..56 {
        for x in 24..40 {
            put(x, y, blue);
        }
    }
    for y in 56..60 {
        for x in 16..48 {
            put(x, y, blue);
        }
    }
    let pts = [(9, 32), (20, 32), (26, 16), (34, 40), (40, 25), (54, 25)];
    for w in pts.windows(2) {
        let (x0, y0, x1, y1) = (w[0].0 as f32, w[0].1 as f32, w[1].0 as f32, w[1].1 as f32);
        let steps = ((x1 - x0).abs().max((y1 - y0).abs()) * 2.0) as usize;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let (x, y) = ((x0 + (x1 - x0) * t) as usize, (y0 + (y1 - y0) * t) as usize);
            for dy in 0..3 {
                for dx in 0..3 {
                    put(x + dx - 1, y + dy - 1, green);
                }
            }
        }
    }
    egui::IconData { rgba, width: s as u32, height: s as u32 }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Task Manager")
            .with_app_id("task-manager")
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([520.0, 380.0])
            .with_decorations(false)
            .with_icon(icon()),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native("task-manager", options, Box::new(|cc| Ok(Box::new(app::TaskManager::new(cc)))))
}
