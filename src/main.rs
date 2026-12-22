//! Reusable Gizlet OS Store Installer (`bin/gizlet-installer`).
//!
//! ```text
//! gizlet-installer             connects to GIZLET_HOST_SOCK
//! gizlet-installer --demo      desktop demo mode reading bundled rules/asset-rules.json
//! gizlet-installer --version
//! ```
//!
//! Environment variables:
//! - `INSTALLER_DEMO=1`            run with built-in demo host data
//! - `INSTALLER_CAPTURE=FILE.png`  render into a hidden window and export a PNG screenshot
//! - `INSTALLER_TAB=0|1|2|3`       initial filter tab in capture mode
//! - `INSTALLER_WINDOW=WxH`        explicit desktop window size in points
//! - `GIZLET_LANG=zh-CN|en`        initial UI language override

mod app;
mod host;
mod input;
mod rules;
mod text;
mod ui;

use raylib_sys::{self as ffi, ConfigFlags as F};
use rayui::paint::Painter;
use rayui::platform::fonts::Fonts;
use rayui::theme::Theme;
use std::ffi::CString;

pub const VERSION: &str = match option_env!("GIZLET_APP_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const KMS: bool = cfg!(feature = "gizlet-os");

fn env_size(name: &str) -> Option<(i32, i32)> {
    let v = std::env::var(name).ok()?;
    let (w, h) = v.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
}

fn main() {
    let mut force_demo = env_flag("INSTALLER_DEMO");
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("gizlet-installer {VERSION}");
                return;
            }
            "--help" | "-h" => {
                println!("usage: gizlet-installer [--demo] [--version]");
                return;
            }
            "--demo" => {
                force_demo = true;
            }
            other => {
                eprintln!("gizlet-installer: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }

    let (catalog, rules_error) = match rules::Catalog::load_default() {
        Ok(c) => (c, None),
        Err(e) => (rules::Catalog::empty_fallback(), Some(e)),
    };

    let capture = std::env::var("INSTALLER_CAPTURE").ok().filter(|s| !s.is_empty());
    let asked = env_size("INSTALLER_WINDOW");
    let startup = host::HostWorker::start(force_demo, capture.is_some(), &catalog);
    let swap_ab = startup.hello.swap_ab;
    let dynamic_seed = catalog.seed_text();
    let window_title = CString::new(catalog.title.as_str())
        .unwrap_or_else(|_| CString::new("Gizlet Installer").expect("static ASCII"));

    let mut batch = unsafe {
        ffi::SetTraceLogLevel(if KMS { ffi::TraceLogLevel::LOG_INFO } else { ffi::TraceLogLevel::LOG_ERROR } as i32);
        let mut flags = F::FLAG_VSYNC_HINT as u32;
        if !KMS {
            flags |= F::FLAG_WINDOW_RESIZABLE as u32 | F::FLAG_WINDOW_HIGHDPI as u32;
            if capture.is_some() {
                flags |= F::FLAG_WINDOW_HIDDEN as u32;
                #[cfg(target_os = "macos")]
                {
                    unsafe extern "C" {
                        fn glfwInitHint(hint: i32, value: i32);
                    }
                    // GLFW_COCOA_MENUBAR off: no Dock icon, never frontmost.
                    glfwInitHint(0x0005_1002, 0);
                }
            }
        }
        ffi::SetConfigFlags(flags);
        let (w, h) = if KMS {
            (0, 0)
        } else if let Some(sz) = asked {
            sz
        } else if capture.is_some() {
            (1024, 768)
        } else {
            (960, 720)
        };
        ffi::InitWindow(w, h, window_title.as_ptr());
        if !ffi::IsWindowReady() {
            eprintln!("gizlet-installer: could not open the display");
            std::process::exit(1);
        }
        // When capturing without an explicit INSTALLER_WINDOW on a HiDPI/Retina display,
        // adjust logical points so the exported PNG framebuffer is exactly 1024x768.
        if !KMS && capture.is_some() && asked.is_none() {
            let dpi = ffi::GetWindowScaleDPI();
            if dpi.x > 1.01 || dpi.y > 1.01 {
                let adj_w = (1024.0 / dpi.x.max(1.0)).round() as i32;
                let adj_h = (768.0 / dpi.y.max(1.0)).round() as i32;
                ffi::SetWindowSize(adj_w.max(320), adj_h.max(240));
            }
        }
        if KMS {
            ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_ERROR as i32);
        }
        let mut batch = Box::new(ffi::rlLoadRenderBatch(24, 4096));
        ffi::rlSetRenderBatchActive(batch.as_mut());
        ffi::SetExitKey(0);
        ffi::SetTargetFPS(60);
        if !KMS {
            ffi::SetWindowMinSize(640, 480);
        }
        batch
    };

    let now = unsafe { ffi::GetTime() };
    let mut app = app::App::new(catalog, rules_error, startup, now);
    if capture.is_some() {
        let tab = std::env::var("INSTALLER_TAB").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        app.set_tab(tab);
        app.tab_since = -10.0;
        app.hide_demo_badge = true;
    }

    let theme = if app.light_theme { Theme::light() } else { Theme::dark() };
    let mut painter = Painter::new(Fonts::new([text::SEED, dynamic_seed.as_str()]), theme);
    let mut controls = input::Controls::new(swap_ab);
    let mut last = now;
    let mut frames = 0u32;

    loop {
        let now = unsafe { ffi::GetTime() };
        let dt = ((now - last) as f32).clamp(0.0, 0.1);
        last = now;
        frames += 1;

        controls.poll(dt, now);
        if capture.is_none() {
            app.update(&controls, now, dt);
        } else {
            app.now = now;
        }

        painter.resize();
        painter.begin_frame();
        let shoot = capture.is_some() && frames >= 6;
        unsafe {
            ffi::BeginDrawing();
            ffi::ClearBackground(ui::clear_color(app.light_theme));
            ui::draw(&mut app, &mut painter, &controls);
            ffi::rlDrawRenderBatchActive();
            if let (true, Some(path)) = (shoot, &capture) {
                let image = ffi::LoadImageFromScreen();
                if image.format == ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32 && !image.data.is_null() {
                    let len = (image.width * image.height * 4) as usize;
                    let px = std::slice::from_raw_parts_mut(image.data as *mut u8, len);
                    px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                }
                if let Ok(c) = CString::new(path.as_str()) {
                    ffi::ExportImage(image, c.as_ptr());
                }
                ffi::UnloadImage(image);
            }
            ffi::EndDrawing();
        }
        if shoot || app.quit || unsafe { ffi::WindowShouldClose() } {
            break;
        }
    }

    drop(painter);
    drop(controls);
    unsafe {
        ffi::rlSetRenderBatchActive(std::ptr::null_mut());
        ffi::rlUnloadRenderBatch(*batch.as_mut());
        ffi::CloseWindow();
    }
}
