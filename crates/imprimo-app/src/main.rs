//! Imprimo desktop app (Slint).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();


/// Translations and number formatting for the texts of a window (every Slint window
/// has its own copy of the `T` global).
#[macro_export]
macro_rules! install_tr {
    ($w:expr) => {{
        let tr = $w.global::<$crate::T>();
        tr.on_tr(|_rev, key| $crate::app::strip_tags(&imprimo_core::i18n::t(&key)).into());
        tr.on_trf(|_rev, key, params| {
            let pairs: Vec<(String, String)> =
                params.split('|').filter_map(|p| p.split_once('=').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
            let refs: Vec<(&str, &dyn std::fmt::Display)> = pairs.iter().map(|(a, b)| (a.as_str(), b as &dyn std::fmt::Display)).collect();
            $crate::app::strip_tags(&imprimo_core::i18n::tf(&key, &refs)).into()
        });
        tr.on_fmt_num(|v, dec, comma| {
            let s = format!("{:.*}", dec.max(0) as usize, v);
            if comma { s.replace('.', ",").into() } else { s.into() }
        });
        tr.on_parse_num(|text, fallback| {
            let s: String = text.trim().replace(',', ".").chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
            s.parse::<f32>().unwrap_or(fallback)
        });
        tr.set_decimal_comma(imprimo_core::i18n::get_language() == "sk");
        // texts evaluated before the callbacks existed are evaluated again
        tr.set_rev(tr.get_rev() + 1);
        // the same light / dark as the main window (title bar once it is shown)
        let mode = $crate::THEME_MODE.lock().unwrap().clone();
        $w.global::<$crate::Palette>().set_color_scheme($crate::color_scheme(&mode));
        let weak = $w.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(d) = weak.upgrade() {
                d.window().with_winit_window(|w| w.set_theme($crate::window_theme(&mode)));
            }
        });
    }};
}

mod app;
mod crash;
mod dialogs;
mod preview;
mod store;
mod windows;

use app::{with_app, App, APP};
use imprimo_core::i18n::{self, t};
use slint::ComponentHandle;

/// The chosen appearance (system / light / dark) – dialogs follow it too.
pub static THEME_MODE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn color_scheme(mode: &str) -> slint::language::ColorScheme {
    match mode {
        "light" => slint::language::ColorScheme::Light,
        "dark" => slint::language::ColorScheme::Dark,
        _ => slint::language::ColorScheme::Unknown,
    }
}

pub fn window_theme(mode: &str) -> Option<slint::winit_030::winit::window::Theme> {
    match mode {
        "light" => Some(slint::winit_030::winit::window::Theme::Light),
        "dark" => Some(slint::winit_030::winit::window::Theme::Dark),
        _ => None,
    }
}

pub fn set_theme(ui: &AppWindow, mode: &str) {
    *THEME_MODE.lock().unwrap() = mode.to_string();
    let scheme = match mode {
        "light" => slint::language::ColorScheme::Light,
        "dark" => slint::language::ColorScheme::Dark,
        _ => slint::language::ColorScheme::Unknown,
    };
    ui.global::<Palette>().set_color_scheme(scheme);
    // the title bar (macOS, Windows) in the same light / dark as the app
    use slint::winit_030::{winit, WinitWindowAccessor};
    let wt = match mode {
        "light" => Some(winit::window::Theme::Light),
        "dark" => Some(winit::window::Theme::Dark),
        _ => None,
    };
    ui.window().with_winit_window(|w| w.set_theme(wt));
}

/// Open a file or folder in the system (Finder, Explorer, default PDF viewer).
pub fn open_path(path: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

thread_local! {
    /// The main window's native handle, once it exists: every later window (Spot colors,
    /// Cover with spine, About…) belongs to it – it stays above it, minimizes with it and
    /// cannot get lost behind it.
    static MAIN_HANDLE: std::cell::Cell<Option<slint::winit_030::winit::raw_window_handle::RawWindowHandle>> =
        const { std::cell::Cell::new(None) };
}

fn install_window_hook() {
    let r = slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|attrs| {
            let Some(h) = MAIN_HANDLE.with(|m| m.get()) else { return attrs };
            #[cfg(target_os = "windows")]
            {
                use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
                match h {
                    slint::winit_030::winit::raw_window_handle::RawWindowHandle::Win32(w) => attrs.with_owner_window(w.hwnd.get()),
                    _ => attrs,
                }
            }
            #[cfg(not(target_os = "windows"))]
            {
                // macOS: attached after showing (see attach_to_main) – a parent set here
                // shows the window too early for Slint's accessibility adapter
                let _ = h;
                attrs
            }
        })
        .select();
    if let Err(e) = r {
        eprintln!("window hook: {e}");
    }
}

/// Remembers the main window (after it was created) as the owner of all later windows.
fn remember_main_window(ui: &AppWindow) {
    use slint::winit_030::winit::raw_window_handle::HasWindowHandle;
    use slint::winit_030::WinitWindowAccessor;
    let h = ui.window().with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten();
    if h.is_some() {
        MAIN_HANDLE.with(|m| m.set(h));
    }
}

thread_local! {
    static MAIN_UI: std::cell::RefCell<Option<slint::Weak<AppWindow>>> = const { std::cell::RefCell::new(None) };
}

/// macOS: makes a just shown window a child of the main window (stays above it, minimizes
/// and moves with it). Windows gets the same through the owner window in the hook.
/// The native windows appear a moment after show(), so this retries for a while.
pub fn attach_to_main<C: slint::ComponentHandle + 'static>(d: &C) {
    #[cfg(target_os = "macos")]
    attach_try(d.clone_strong(), 0);
    #[cfg(not(target_os = "macos"))]
    let _ = d;
}

#[cfg(target_os = "macos")]
fn attach_try<C: slint::ComponentHandle + 'static>(d: C, attempt: u32) {
    slint::Timer::single_shot(std::time::Duration::from_millis(40), move || {
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        let raw = |w: &slint::Window| w.with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw())).flatten();
        let parent = MAIN_UI.with(|m| m.borrow().as_ref().and_then(|w| w.upgrade())).and_then(|ui| raw(ui.window()));
        let child = raw(d.window());
        let debug = std::env::var_os("IMPRIMO_TIMING").is_some();
        let (Some(RawWindowHandle::AppKit(p)), Some(RawWindowHandle::AppKit(c))) = (parent, child) else {
            if debug {
                eprintln!("attach: attempt {attempt}: parent {} child {}", parent.is_some(), child.is_some());
            }
            if attempt < 25 {
                attach_try(d, attempt + 1);
            }
            return;
        };
        // SAFETY: both views belong to live windows of this app, on the main thread
        unsafe {
            let pv = &*(p.ns_view.as_ptr() as *const AnyObject);
            let cv = &*(c.ns_view.as_ptr() as *const AnyObject);
            let pw: *mut AnyObject = msg_send![pv, window];
            let cw: *mut AnyObject = msg_send![cv, window];
            if debug {
                eprintln!("attach: attempt {attempt}: parent {pw:?} child {cw:?}");
            }
            if !pw.is_null() && !cw.is_null() && pw != cw {
                let _: () = msg_send![&*pw, addChildWindow: &*cw, ordered: 1isize];
            } else if attempt < 25 {
                attach_try(d, attempt + 1);
            }
        }
    });
}

fn main() -> Result<(), slint::PlatformError> {
    if let Ok(spec) = std::env::var("IMPRIMO_PROXY_TEST") {
        preview::proxy_selftest(&spec);
        return Ok(());
    }
    crash::install();
    install_window_hook();
    let ui = AppWindow::new()?;
    MAIN_UI.with(|m| *m.borrow_mut() = Some(ui.as_weak()));

    install_tr!(ui);

    let app = App::new(&ui);
    // window size: the last one, or 1440 × 900 (less on a small screen – the OS fits it)
    {
        let st = &app.borrow().store;
        let w = st.get("window_w").and_then(|v| v.as_f64()).unwrap_or(1440.0).max(1100.0);
        let h = st.get("window_h").and_then(|v| v.as_f64()).unwrap_or(900.0).max(680.0);
        ui.window().set_size(slint::LogicalSize::new(w as f32, h as f32));
        ui.set_tab(st.get("tab").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 2) as i32);
        ui.set_side_tab(st.get("side_tab").and_then(|v| v.as_i64()).unwrap_or(0).clamp(0, 1) as i32);
    }
    APP.with(|a| *a.borrow_mut() = Some(app));

    macro_rules! on {
        ($setter:ident, |$ui:ident, $a:ident $(, $arg:ident : $ty:ty)*| $body:expr) => {{
            let w = ui.as_weak();
            ui.$setter(move |$($arg: $ty),*| {
                let Some($ui) = w.upgrade() else { return Default::default() };
                with_app(|$a| $body).unwrap_or_default()
            });
        }};
    }

    on!(on_changed, |ui, a| a.changed(&ui));
    on!(on_sheet_changed, |ui, a| a.sheet_changed(&ui));
    on!(on_open_file, |ui, a| {
        if let Some(p) = dialogs::open_pdf(&t("open_title"), &a.last_dir.clone()) {
            a.open_file(&ui, &p);
        }
    });
    on!(on_open_recent, |ui, a, i: i32| {
        if let Some(p) = a.recent().get(i as usize).cloned() {
            a.open_file(&ui, &p);
        }
    });
    on!(on_clear_recent, |ui, a| {
        a.store.set("recent_files", Vec::<String>::new());
        a.fill_recent(&ui);
    });
    on!(on_save, |ui, a| a.save(&ui));
    on!(on_quit_app, |ui, a| {
        a.store_settings(&ui);
        a.cleanup();
        let _ = slint::quit_event_loop();
    });
    on!(on_job_chosen, |ui, a, i: i32| a.job_chosen(&ui, i));
    on!(on_job_save, |ui, a| {
        let suggest = a.current_user_preset_name(&ui);
        let w = ui.as_weak();
        ask_text(&t("job_save_title"), &t("job_save_prompt"), &suggest, move |name| {
            if let Some(ui) = w.upgrade() {
                with_app(|a| a.save_job_preset(&ui, &name));
            }
        });
    });
    on!(on_job_manage, |ui, a| manage_presets(&ui, a));
    on!(on_job_import, |ui, a| {
        let Some(p) = rfd::FileDialog::new().set_title(t("job_import_action")).set_directory(&a.last_dir).add_filter("JSON", &["json"]).pick_file() else {
            return;
        };
        let res = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|txt| imprimo_core::presets::loads(&txt));
        match res {
            Ok(new) if !new.is_empty() => {
                let (merged, n) = imprimo_core::presets::merge(&a.job_presets, new);
                a.job_presets = merged;
                a.store_jobs(&ui);
                dialogs::info(&i18n::tf("job_imported", &[("n", &n)]));
            }
            Ok(_) => dialogs::warn(&i18n::tf("job_import_fail", &[("err", &p.display())])),
            Err(e) => dialogs::warn(&i18n::tf("job_import_fail", &[("err", &e)])),
        }
    });
    on!(on_job_export, |ui, a| {
        if a.job_presets.is_empty() {
            dialogs::info(&t("job_none_to_export"));
            return;
        }
        let Some(p) = rfd::FileDialog::new()
            .set_title(t("job_export_action"))
            .set_directory(&a.last_dir)
            .set_file_name("imprimo-predvolby.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return;
        };
        let mut path = p.to_string_lossy().into_owned();
        if !path.to_lowercase().ends_with(".json") {
            path += ".json";
        }
        match std::fs::write(&path, imprimo_core::presets::file_text(&a.job_presets)) {
            Ok(_) => a.status(&ui, &i18n::tf("job_exported", &[("n", &a.job_presets.len()), ("path", &path)]), 8),
            Err(e) => dialogs::warn(&i18n::tf("save_fail", &[("err", &e)])),
        }
    });
    on!(on_manual_toggled, |ui, a, on: bool| a.manual_toggled(&ui, on));
    on!(on_gutter_double, |ui, a| {
        let mut f = ui.get_form();
        f.gutter_x = 2.0 * f.bleed;
        f.gutter_y = 2.0 * f.bleed;
        ui.set_form(f);
        a.changed(&ui);
    });
    on!(on_picked, |ui, a, c: i32, r: i32| a.picked(&ui, c, r));
    on!(on_picker_hover, |ui, a, c: i32, r: i32| a.picker_hover(&ui, c, r));
    on!(on_tile_target_chosen, |ui, a, i: i32| a.tile_target_chosen(&ui, i));
    on!(on_icc_chosen, |ui, a, i: i32| a.icc_chosen(&ui, i));
    on!(on_crease_pick, |ui, a| a.choose_crease_pdf(&ui));
    on!(on_crease_clear, |ui, a| a.remove_crease_pdf(&ui));
    on!(on_add_layer, |ui, a| a.add_layer(&ui));
    on!(on_layer_changed, |ui, a, i: i32, d: LayerData| a.layer_changed(&ui, i as usize, d));
    on!(on_layer_removed, |ui, a, i: i32| a.layer_removed(&ui, i as usize));
    on!(on_add_jobs, |ui, a| {
        let paths = dialogs::open_pdfs(&t("gang_add"), &a.last_dir.clone());
        if !paths.is_empty() {
            a.add_jobs(&ui, paths);
        }
    });
    on!(on_job_qty, |ui, a, i: i32, v: i32| a.job_qty(&ui, i as usize, v.max(1) as usize));
    on!(on_job_remove, |ui, a, i: i32| a.job_remove(&ui, i as usize));
    on!(on_section_toggled, |ui, a, i: i32, o: bool| {
        let _ = &ui;
        a.section_toggled(i as usize, o)
    });
    on!(on_view_mode, |ui, a, all: bool| a.set_view_mode(&ui, all));
    on!(on_step, |ui, a, d: i32| a.step(&ui, d));
    on!(on_zoom, |ui, a, f: f32| a.zoom_by(&ui, f as f64, None));
    on!(on_zoom_fit, |ui, a| a.zoom_fit(&ui));
    on!(on_zoom_actual, |ui, a| a.zoom_actual(&ui));
    on!(on_view_resized, |ui, a| a.render_current(&ui));
    on!(on_view_pointer, |ui, a, k: i32, x: f32, y: f32| a.pointer(&ui, k, x as f64, y as f64));
    on!(on_view_scroll, |ui, a, dx: f32, dy: f32, z: bool, sh: bool, x: f32, y: f32| {
        // Shift + wheel scrolls sideways (macOS does that by itself)
        let (dx, dy) = if sh && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        a.scroll(&ui, dx as f64, dy as f64, z, x as f64, y as f64)
    });
    on!(on_view_double, |ui, a, x: f32, y: f32| a.toggle_zoom(&ui, x as f64, y as f64));
    on!(on_thumb_clicked, |ui, a, i: i32| a.open_side(&ui, i as usize));
    on!(on_page_clicked, |ui, a, i: i32| a.page_clicked(&ui, i as usize));
    on!(on_side_clicked, |ui, a, i: i32| a.side_clicked(&ui, i as usize));
    on!(on_side_tab_changed, |ui, a| {
        a.store.set("side_tab", ui.get_side_tab() as f64);
        a.request_sides(&ui);
    });
    on!(on_undo, |ui, a| a.undo_redo(&ui, -1));
    on!(on_tab_changed, |ui, a, i: i32| {
        let _ = &ui;
        a.store.set("tab", i as i64)
    });
    on!(on_redo, |ui, a| a.undo_redo(&ui, 1));
    on!(on_guides_toggled, |ui, a| a.render_current(&ui));
    on!(on_numbers_toggled, |ui, a| {
        a.store.set("page_numbers", ui.get_numbers());
        a.render_current(&ui);
    });
    on!(on_language, |ui, a, i: i32| {
        let choices = app::language_choices();
        let Some((choice, _)) = choices.get(i as usize) else { return };
        a.store.set("language", choice.as_str());
        let lang = app::effective_language(choice);
        let s = a.read_settings(&ui);
        let key = a.sheet_key(&ui);
        i18n::set_language(&lang);
        let tr = ui.global::<T>();
        tr.set_rev(tr.get_rev() + 1);
        a.build_texts(&ui);
        a.apply_settings(&ui, &s, Some(&key));
        a.refresh(&ui);
    });
    on!(on_theme, |ui, a, i: i32| {
        let mode = ["system", "light", "dark"][i.clamp(0, 2) as usize];
        a.store.set("theme", mode);
        ui.set_theme_index(i);
        set_theme(&ui, mode);
        a.render_current(&ui);
    });
    on!(on_github, |ui, a| {
        let _ = (&ui, &a);
        open_path(app::REPO_URL)
    });
    on!(on_support, |ui, a| {
        let _ = (&ui, &a);
        open_path(app::SUPPORT_URL)
    });
    on!(on_show_about, |ui, a| {
        let _ = (&ui, &a);
        windows::about()
    });
    on!(on_license, |ui, a| {
        let _ = (&ui, &a);
        windows::license()
    });
    on!(on_check_updates, |ui, a| {
        let _ = &a;
        windows::check_updates(&ui, false)
    });
    on!(on_report, |ui, a| {
        let _ = &a;
        windows::report(&ui)
    });
    on!(on_examples, |ui, a| {
        let _ = &a;
        windows::examples(&ui)
    });
    on!(on_cover, |ui, a| {
        let _ = &a;
        windows::cover(&ui)
    });
    on!(on_spots, |ui, a| {
        let _ = &ui;
        windows::spots(&a.last_dir.clone())
    });

    // the theme menu shows the stored choice
    with_app(|a| {
        let i = ["system", "light", "dark"].iter().position(|m| *m == a.store.str("theme", "system")).unwrap_or(0);
        ui.set_theme_index(i as i32);
    });
    // the title bar color can be set only once the system window exists
    {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
            if let Some(ui) = w.upgrade() {
                let mode = with_app(|a| a.store.str("theme", "system")).unwrap_or_default();
                set_theme(&ui, &mode);
                remember_main_window(&ui);
            }
        });
    }

    // a PDF given on the command line (or by the system: “Open with”)
    if let Some(p) = std::env::args().nth(1).filter(|p| std::path::Path::new(p).exists()) {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
            if let Some(ui) = w.upgrade() {
                with_app(|a| a.open_file(&ui, &p));
            }
        });
    } else {
        with_app(|a| a.refresh(&ui));
    }

    // PDFs dropped anywhere on the window (several files come one event each)
    {
        use slint::winit_030::{winit, WinitWindowAccessor};
        let dropped: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let w = ui.as_weak();
        let w2 = ui.as_weak();
        // trackpad gestures (macOS) and the middle button for panning
        let cursor = std::rc::Rc::new(std::cell::Cell::new((0.0f64, 0.0f64)));
        let middle = std::rc::Rc::new(std::cell::Cell::new(false));
        let zoom_mods = std::rc::Rc::new(std::cell::Cell::new(false)); // Ctrl / Cmd / Alt held
        ui.window().on_winit_window_event(move |win, ev| {
            use winit::event::{ElementState, MouseButton, WindowEvent};
            let Some(ui) = w.upgrade() else { return slint::winit_030::EventResult::Propagate };
            let in_view = |(x, y): (f64, f64)| -> Option<(f64, f64)> {
                let (vx, vy) = (ui.get_view_x() as f64, ui.get_view_y() as f64);
                let (vw, vh) = (ui.get_view_w() as f64, ui.get_view_h() as f64);
                let (lx, ly) = (x - vx, y - vy);
                (lx >= 0.0 && ly >= 0.0 && lx <= vw && ly <= vh && !ui.get_overview_mode()).then_some((lx, ly))
            };
            // like in_view, but also over All sheets (pinch there changes the thumbnail size)
            let in_area = |(x, y): (f64, f64)| -> Option<(f64, f64)> {
                let (vx, vy) = (ui.get_view_x() as f64, ui.get_view_y() as f64);
                let (vw, vh) = (ui.get_view_w() as f64, ui.get_view_h() as f64);
                let (lx, ly) = (x - vx, y - vy);
                (lx >= 0.0 && ly >= 0.0 && lx <= vw && ly <= vh).then_some((lx, ly))
            };
            match ev {
                WindowEvent::CursorMoved { position, .. } => {
                    let sf = win.scale_factor() as f64;
                    cursor.set((position.x / sf, position.y / sf));
                    if middle.get() {
                        let (vx, vy) = (ui.get_view_x() as f64, ui.get_view_y() as f64);
                        let (x, y) = cursor.get();
                        with_app(|a| a.pointer(&ui, 1, x - vx, y - vy));
                    }
                }
                WindowEvent::PinchGesture { delta, .. } if delta.is_finite() => {
                    if let Some(p) = in_area(cursor.get()) {
                        with_app(|a| a.zoom_by(&ui, 1.0 + *delta, Some(p)));
                        return slint::winit_030::EventResult::PreventDefault;
                    }
                }
                WindowEvent::ModifiersChanged(m) => {
                    let st = m.state();
                    zoom_mods.set(st.control_key() || st.super_key() || st.alt_key());
                }
                // All sheets: Ctrl/Cmd + wheel changes the thumbnail size (the list scrolls otherwise)
                WindowEvent::MouseWheel { delta, .. } if zoom_mods.get() && ui.get_overview_mode() => {
                    if let Some(p) = in_area(cursor.get()) {
                        let dy = match delta {
                            winit::event::MouseScrollDelta::LineDelta(_, y) => *y as f64 * 40.0,
                            winit::event::MouseScrollDelta::PixelDelta(d) => d.y / win.scale_factor() as f64,
                        };
                        if dy != 0.0 {
                            with_app(|a| a.zoom_by(&ui, (dy / 400.0).exp(), Some(p)));
                        }
                        return slint::winit_030::EventResult::PreventDefault;
                    }
                }
                WindowEvent::DoubleTapGesture { .. } => {
                    if let Some((x, y)) = in_view(cursor.get()) {
                        with_app(|a| a.toggle_zoom(&ui, x, y));
                        return slint::winit_030::EventResult::PreventDefault;
                    }
                }
                WindowEvent::MouseInput { state, button: MouseButton::Middle, .. } => {
                    if *state == ElementState::Pressed {
                        if let Some((x, y)) = in_view(cursor.get()) {
                            middle.set(true);
                            with_app(|a| a.pointer(&ui, 0, x, y));
                        }
                    } else if middle.get() {
                        middle.set(false);
                        with_app(|a| a.pointer(&ui, 2, 0.0, 0.0));
                    }
                }
                _ => {}
            }
            if let WindowEvent::DroppedFile(p) = ev {
                let first = dropped.borrow().is_empty();
                dropped.borrow_mut().push(p.to_string_lossy().into_owned());
                if first {
                    let (w, dropped) = (w2.clone(), dropped.clone());
                    // open after the drop returns, so Finder is not kept waiting
                    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
                        let paths = std::mem::take(&mut *dropped.borrow_mut());
                        if let Some(ui) = w.upgrade() {
                            with_app(|a| a.drop_files(&ui, paths));
                        }
                    });
                }
            }
            slint::winit_030::EventResult::Propagate
        });
    }

    // development: open a window at start for screenshots (tools/shot.sh)
    #[cfg(debug_assertions)]
    // debug: minimize the main window after N s (side windows must go with it)
    if let Some(secs) = std::env::var("IMPRIMO_DEBUG_MINIMIZE").ok().and_then(|v| v.parse::<u64>().ok()) {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_secs(secs), move || {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(ui) = w.upgrade() {
                ui.window().with_winit_window(|w| w.set_minimized(true));
            }
        });
    }
    if let Ok(which) = std::env::var("IMPRIMO_DEBUG_WINDOW") {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
            let Some(ui) = w.upgrade() else { return };
            match which.as_str() {
                "cover" => windows::cover(&ui),
                "spots" => windows::spots(""),
                "examples" => windows::examples(&ui),
                "about" => windows::about(),
                "report" => windows::report(&ui),
                "tabs" => {
                    // switch the tabs every second (to watch the sliding pill)
                    let w = ui.as_weak();
                    let t = slint::Timer::default();
                    t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(1000), move || {
                        if let Some(ui) = w.upgrade() {
                            ui.set_tab((ui.get_tab() + 1) % 3);
                        }
                    });
                    std::mem::forget(t);
                }
                _ => {}
            }
        });
    }

    // IMPRIMO_BENCH=1: zoom in, pan and step through sheets like a user (with IMPRIMO_TIMING)
    if std::env::var_os("IMPRIMO_BENCH").is_some() {
        let w = ui.as_weak();
        let step = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), move || {
            let Some(ui) = w.upgrade() else { return };
            let i = step.get();
            step.set(i + 1);
            let (vw, vh) = (ui.get_view_w() as f64, ui.get_view_h() as f64);
            with_app(|a| match i {
                8..=17 => {
                    eprintln!("[bench] zoom in {}", i - 7);
                    a.zoom_by(&ui, 1.25, Some((vw * 0.4, vh * 0.4)));
                }
                18..=27 => {
                    eprintln!("[bench] pan {}", i - 17);
                    a.scroll(&ui, 40.0, 25.0, false, vw / 2.0, vh / 2.0);
                }
                28..=32 => {
                    eprintln!("[bench] next sheet");
                    a.step(&ui, 1);
                }
                33 => {
                    eprintln!("[bench] fit");
                    a.zoom_fit(&ui);
                }
                40 => {
                    eprintln!("[bench] done");
                    let _ = slint::quit_event_loop();
                }
                _ => {}
            });
        });
        std::mem::forget(timer);
    }

    // a newer version? (at most once a day, silent otherwise)
    {
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_secs(4), move || {
            if let Some(ui) = w.upgrade() {
                windows::check_updates(&ui, true);
            }
        });
    }

    ui.window().on_close_requested({
        let w = ui.as_weak();
        move || {
            if let Some(ui) = w.upgrade() {
                with_app(|a| {
                    let sz = ui.window().size().to_logical(ui.window().scale_factor());
                    a.store.set("window_w", sz.width as f64);
                    a.store.set("window_h", sz.height as f64);
                    a.store_settings(&ui);
                    a.cleanup();
                });
            }
            slint::CloseRequestResponse::HideWindow
        }
    });

    ui.run()
}

/// A small window asking for one line of text.
fn ask_text(title: &str, prompt: &str, value: &str, done: impl Fn(String) + 'static) {
    let Ok(d) = InputDialog::new() else { return };
    install_tr!(d);
    d.set_dlg_title(title.into());
    d.set_prompt(prompt.into());
    d.set_value(value.into());
    let w = d.as_weak();
    d.on_accept(move |v| {
        done(v.to_string());
        if let Some(d) = w.upgrade() {
            let _ = d.hide();
        }
    });
    let w = d.as_weak();
    d.on_cancel(move || {
        if let Some(d) = w.upgrade() {
            let _ = d.hide();
        }
    });
    let _ = d.show();
    attach_to_main(&d);
}

/// Rename, delete and reorder the user's job presets.
fn manage_presets(ui: &AppWindow, a: &mut app::App) {
    let Ok(d) = PresetsDialog::new() else { return };
    install_tr!(d);
        let refill = |d: &PresetsDialog, a: &app::App, sel: i32| {
        let names = preset_items(a);
        let n = names.len() as i32;
        d.set_items(slint::ModelRc::new(slint::VecModel::from(names)));
        d.set_current(if n == 0 { -1 } else { sel.clamp(0, n - 1) });
    };
    refill(&d, a, 0);
    let (dw, uw) = (d.as_weak(), ui.as_weak());
    d.on_rename(move |r| {
        let (Some(d), Some(ui)) = (dw.upgrade(), uw.upgrade()) else { return };
        let old = with_app(|a| a.job_presets.get(r as usize).map(|p| p.name.clone())).flatten();
        let Some(old) = old else { return };
        let (dw2, uw2) = (d.as_weak(), ui.as_weak());
        ask_text(&t("job_rename"), &t("job_save_prompt"), &old.clone(), move |name| {
            let name = name.trim().to_string();
            let (Some(d), Some(ui)) = (dw2.upgrade(), uw2.upgrade()) else { return };
            with_app(|a| {
                if !name.is_empty() && name != old {
                    let taken: Vec<String> = a.job_presets.iter().map(|p| p.name.clone()).collect();
                    a.job_presets[r as usize].name = imprimo_core::presets::unique_name(&name, &taken);
                    a.store_jobs(&ui);
                }
                d.set_items(slint::ModelRc::new(slint::VecModel::from(preset_items(a))));
            });
        });
    });
    let (dw, uw) = (d.as_weak(), ui.as_weak());
    d.on_delete(move |r| {
        let (Some(d), Some(ui)) = (dw.upgrade(), uw.upgrade()) else { return };
        with_app(|a| {
            let Some(name) = a.job_presets.get(r as usize).map(|p| p.name.clone()) else { return };
            if dialogs::ask(&i18n::tf("job_delete_q", &[("name", &name)])) {
                a.job_presets.remove(r as usize);
                a.store_jobs(&ui);
                refill(&d, a, r);
            }
        });
    });
    let (dw, uw) = (d.as_weak(), ui.as_weak());
    d.on_move(move |r, delta| {
        let (Some(d), Some(ui)) = (dw.upgrade(), uw.upgrade()) else { return };
        with_app(|a| {
            let (r, n) = (r as usize, a.job_presets.len());
            let to = r as i32 + delta;
            if r < n && to >= 0 && (to as usize) < n {
                a.job_presets.swap(r, to as usize);
                a.store_jobs(&ui);
                refill(&d, a, to);
            }
        });
    });
    let dw = d.as_weak();
    d.on_close_dialog(move || {
        if let Some(d) = dw.upgrade() {
            let _ = d.hide();
        }
    });
    let _ = d.show();
    attach_to_main(&d);
}

fn preset_items(a: &app::App) -> Vec<slint::SharedString> {
    a.job_presets.iter().map(|p| slint::SharedString::from(p.name.as_str())).collect()
}
