//! Linux desktop integration: the window's app id (so the dock shows "Imprimo RS" with its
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
    if std::env::var_os("IMPRIMO_WAYLAND").is_none() {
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
        "[Desktop Entry]\nType=Application\nName=Imprimo RS\nGenericName=PDF imposition\nComment=Imposition of print-ready PDFs\n\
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
