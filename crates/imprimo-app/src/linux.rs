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
    sel.with_winit_window_attributes_hook(|a| {
        let a = winit::platform::x11::WindowAttributesExtX11::with_name(a, APP_ID, "imprimo");
        winit::platform::wayland::WindowAttributesExtWayland::with_name(a, APP_ID, "imprimo")
    })
}

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// Writes ~/.local/share/applications/sk.darak.imprimo.rs.desktop and the icon when they
/// are missing or point to another copy of the app (moved or a new version unpacked).
pub fn install_desktop_entry() {
    let (Some(home), Ok(exe)) = (data_home(), std::env::current_exe()) else { return };
    let exe = exe.to_string_lossy().into_owned();
    let desktop = home.join("applications").join(format!("{APP_ID}.desktop"));
    let icon = home.join("icons/hicolor/256x256/apps").join(format!("{APP_ID}.png"));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Imprimo RS\nGenericName=PDF imposition\nComment=Imposition of print-ready PDFs\n\
         Exec=\"{exe}\" %f\nIcon={APP_ID}\nTerminal=false\nCategories=Graphics;Publishing;\nMimeType=application/pdf;\n\
         StartupWMClass={APP_ID}\nStartupNotify=true\n"
    );
    if std::fs::read_to_string(&desktop).ok().as_deref() != Some(entry.as_str()) {
        if let Some(d) = desktop.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&desktop, entry);
    }
    if !icon.exists() {
        if let Some(d) = icon.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&icon, ICON);
    }
}
