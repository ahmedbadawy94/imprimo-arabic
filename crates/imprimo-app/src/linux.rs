//! Linux desktop integration: the window's app id (so the dock shows "Imprimo" with its
//! icon instead of "Unknown"), a .desktop entry and the icons in the user's folders, and
//! X11 by default – winit has no drag and drop of files on Wayland yet.

use std::path::PathBuf;

pub const APP_ID: &str = "sk.darak.imprimo.rs";
const ICON: &[u8] = include_bytes!("../assets/icon.png");

/// Backend options: X11 (XWayland on a Wayland desktop) unless IMPRIMO_WAYLAND is set,
/// the app id on every window, the Skia renderer for sharper text.
pub fn backend() -> slint::BackendSelector {
    use slint::winit_030::winit;
    let mut sel = slint::BackendSelector::new().renderer_name("skia".into());
    // X11 needs libX11 and libxkbcommon-x11; a Wayland-only system (newer Ubuntu) may lack
    // them – then Wayland, so Imprimo starts instead of failing (no file drag and drop there)
    if std::env::var_os("IMPRIMO_WAYLAND").is_none() && x11_libs() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        let mut b = winit::event_loop::EventLoop::<slint::winit_030::SlintEvent>::with_user_event();
        b.with_x11();
        sel = sel.with_winit_event_loop_builder(b);
    }
    // the frame's light / dark has to be there before the window appears: GNOME reads the GTK
    // theme variant of an X11 window when it is mapped (later changes may not reach the frame)
    let theme = stored_theme();
    sel.with_winit_window_attributes_hook(move |a| {
        let a = winit::platform::x11::WindowAttributesExtX11::with_name(a, APP_ID, "imprimo");
        let a = winit::platform::wayland::WindowAttributesExtWayland::with_name(a, APP_ID, "imprimo");
        match theme {
            Some(t) => a.with_theme(Some(t)),
            None => a,
        }
    })
}

/// "light" / "dark" chosen in Settings (None for "system": the frame follows the system then,
/// like the app), read straight from settings.json – the store is not open yet.
fn stored_theme() -> Option<slint::winit_030::winit::window::Theme> {
    use slint::winit_030::winit::window::Theme;
    let path = crate::crash::config_dir()?.join("settings.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    match v.get("theme")?.as_str()? {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

/// Can the X11 libraries winit needs be loaded?
fn x11_libs() -> bool {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    }
    const RTLD_LAZY: c_int = 1;
    [c"libX11.so.6", c"libxkbcommon-x11.so.0", c"libX11-xcb.so.1"]
        // SAFETY: dlopen with a valid C string; the handle is kept (the app loads them anyway)
        .iter()
        .all(|name| unsafe { !dlopen(name.as_ptr(), RTLD_LAZY).is_null() })
}

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// Writes ~/.local/share/applications/sk.darak.imprimo.rs.desktop and the icon when they
/// are missing, differ or point to another copy of the app (moved or a new version unpacked).
/// The entry names the icon by its absolute path, so GNOME finds it without an icon theme
/// cache; the desktop database and the icon cache are refreshed when the tools exist.
pub fn install_desktop_entry() {
    let (Some(home), Ok(exe)) = (data_home(), std::env::current_exe()) else { return };
    let exe = exe.to_string_lossy().into_owned();
    let apps = home.join("applications");
    let desktop = apps.join(format!("{APP_ID}.desktop"));
    let hicolor = home.join("icons/hicolor");
    let icon = hicolor.join("256x256/apps").join(format!("{APP_ID}.png"));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Imprimo\nGenericName=PDF imposition\nComment=Imposition of print-ready PDFs\n\
         Exec=\"{exe}\" %f\nIcon={}\nTerminal=false\nCategories=Graphics;Publishing;\nMimeType=application/pdf;\n\
         StartupWMClass={APP_ID}\nStartupNotify=true\n",
        icon.to_string_lossy()
    );
    let mut changed = false;
    if std::fs::read(&icon).ok().as_deref() != Some(ICON) {
        if let Some(d) = icon.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        changed |= std::fs::write(&icon, ICON).is_ok();
    }
    if std::fs::read_to_string(&desktop).ok().as_deref() != Some(entry.as_str()) {
        let _ = std::fs::create_dir_all(&apps);
        changed |= std::fs::write(&desktop, entry).is_ok();
    }
    if changed {
        // both are optional helpers; without them GNOME picks the files up a little later
        let _ = std::process::Command::new("update-desktop-database").arg(&apps).output();
        let _ = std::process::Command::new("gtk-update-icon-cache").args(["-f", "-t"]).arg(&hicolor).output();
    }
}

/// GNOME asks a window that announces _NET_WM_PING whether it still responds. While the system
/// file dialog (XDG portal) is open, Imprimo waits for it and can't answer, so GNOME shows
/// "not responding" after a few seconds. The window announces only WM_DELETE_WINDOW instead.
/// Returns false while the native window doesn't exist yet.
pub fn no_ping(ui: &crate::AppWindow) -> bool {
    use slint::winit_030::winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use slint::winit_030::WinitWindowAccessor;
    use slint::ComponentHandle;
    ui.window()
        .with_winit_window(|w| {
            let (Ok(wh), Ok(dh)) = (w.window_handle(), w.display_handle()) else { return };
            let (RawWindowHandle::Xlib(win), RawDisplayHandle::Xlib(disp)) = (wh.as_raw(), dh.as_raw()) else { return };
            let Some(display) = disp.display else { return };
            let Ok(xlib) = x11_dl::xlib::Xlib::open() else { return };
            // SAFETY: the display and window come from winit's live X11 window, on its thread
            unsafe {
                let d = display.as_ptr() as *mut x11_dl::xlib::Display;
                let name = c"WM_DELETE_WINDOW";
                let mut del = (xlib.XInternAtom)(d, name.as_ptr(), 0);
                (xlib.XSetWMProtocols)(d, win.window, &mut del, 1);
                (xlib.XFlush)(d);
            }
        })
        .is_some()
}

/// A GNOME window-manager setting (org.gnome.desktop.wm.preferences), without the quotes;
/// None when gsettings or the key is missing (other desktops).
pub fn gsetting(key: &str) -> Option<String> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.wm.preferences", key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string())
}

/// The window buttons left and right of the title bar as the desktop has them
/// ("appmenu:minimize,maximize,close"): 0 minimize, 1 maximize, 2 close.
pub fn button_layout() -> (Vec<i32>, Vec<i32>) {
    parse_button_layout(gsetting("button-layout").as_deref().unwrap_or(":minimize,maximize,close"))
}

fn parse_button_layout(s: &str) -> (Vec<i32>, Vec<i32>) {
    let side = |p: &str| -> Vec<i32> {
        p.split(',')
            .filter_map(|b| match b.trim() {
                "minimize" => Some(0),
                "maximize" => Some(1),
                "close" => Some(2),
                _ => None, // appmenu, icon, menu, spacer
            })
            .collect()
    };
    let (l, r) = s.split_once(':').unwrap_or(("", s));
    let (l, r) = (side(l), side(r));
    if l.is_empty() && r.is_empty() {
        return (vec![], vec![0, 1, 2]);
    }
    (l, r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn button_layout() {
        use super::parse_button_layout as p;
        assert_eq!(p("appmenu:minimize,maximize,close"), (vec![], vec![0, 1, 2]));
        assert_eq!(p("close,minimize,maximize:"), (vec![2, 0, 1], vec![]));
        assert_eq!(p("appmenu:close"), (vec![], vec![2]));
        assert_eq!(p(""), (vec![], vec![0, 1, 2]));
    }
}
