//! Development only: loads each new build of `sc-ui-panel` into the open window.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use eframe::egui::{self, Event, ViewportCommand};
use sc_ui_panel::Panel;

pub struct Reloader {
    library: PathBuf,
    loaded: Option<SystemTime>,
    count: u32,
}

impl Reloader {
    pub fn new() -> Self {
        let library = std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("libsc_ui_panel.so");
        eprintln!("live edit: watching {}", library.display());
        Self {
            loaded: modified(&library),
            library,
            count: 0,
        }
    }

    /// Returns a panel from the newest build, once per build.
    pub fn poll(&mut self) -> Option<Box<dyn Panel>> {
        let now = modified(&self.library)?;
        // Leave a file that is still being written until it settles.
        let settled = now.elapsed().is_ok_and(|age| age.as_millis() > 300);
        if Some(now) == self.loaded || !settled {
            return None;
        }
        self.loaded = Some(now);
        self.count += 1;
        match load(&self.library, self.count) {
            Ok(panel) => {
                eprintln!("live edit: loaded change {}", self.count);
                Some(panel)
            }
            Err(error) => {
                eprintln!("live edit: kept the old panel: {error}");
                None
            }
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn load(library: &Path, count: u32) -> Result<Box<dyn Panel>, Box<dyn Error>> {
    // The loader returns the old library for a path it has seen, so give each build its own.
    let copy = library.with_file_name(format!(
        "libsc_ui_panel-live-{}-{count}.so",
        std::process::id()
    ));
    fs::copy(library, &copy)?;
    // SAFETY: the library is our own crate, built by the same compiler and command as this
    // program (see the README), so types match. It is leaked, so its code outlives every panel.
    let opened = unsafe { libloading::Library::new(&copy) };
    // Once it is loaded, the file itself is no longer needed.
    let _ = fs::remove_file(&copy);
    let opened: &'static libloading::Library = Box::leak(Box::new(opened?));
    let create =
        unsafe { opened.get::<extern "C" fn() -> Box<dyn Panel>>(b"sc_ui_panel_create_v2\0")? };
    Ok(create())
}

/// With `SC_UI_SCREENSHOT=file.ppm`, saves the window there whenever `file.ppm.request` appears.
pub fn screenshot(ctx: &egui::Context) {
    let Ok(path) = std::env::var("SC_UI_SCREENSHOT") else {
        return;
    };
    if fs::remove_file(format!("{path}.request")).is_ok() {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
    }
    let image = ctx.input(|input| {
        input.events.iter().find_map(|event| match event {
            Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(image) = image {
        let mut out = format!("P6 {} {} 255\n", image.size[0], image.size[1]).into_bytes();
        for pixel in &image.pixels {
            out.extend_from_slice(&pixel.to_array()[..3]);
        }
        if let Err(error) = fs::write(&path, out) {
            eprintln!("screenshot: {error}");
        }
    }
}
