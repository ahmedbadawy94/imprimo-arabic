fn main() {
    // macOS: the menu in the system menu bar; Windows, Linux: in the window next to the logo
    let mac = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    let main = std::fs::read_to_string("ui/main.slint").expect("ui/main.slint");
    let src = if mac {
        main.replace("    // @MENUBAR@", &std::fs::read_to_string("ui/menubar.part").expect("ui/menubar.part"))
    } else {
        main.replace("in property <bool> in-window-menu: false;", "in property <bool> in-window-menu: true;")
    };
    // written only when it changes, so it does not trigger another build
    if std::fs::read_to_string("ui/app.gen.slint").ok().as_deref() != Some(src.as_str()) {
        std::fs::write("ui/app.gen.slint", &src).expect("ui/app.gen.slint");
    }
    println!("cargo:rerun-if-changed=ui");
    // MouseCursor.custom (the rotate pointer over a number's frame corner) is still experimental
    // in Slint 1.19
    // SAFETY: the build script is single-threaded at this point
    unsafe { std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "custom-mouse-cursor") };
    slint_build::compile_with_config("ui/app.gen.slint", slint_build::CompilerConfiguration::new().with_style("fluent".into()))
        .expect("Slint build failed");
    // Windows: the icon of Imprimo.exe (Explorer, taskbar)
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icon/imprimo-rs.ico");
        // Common Controls 6: TaskDialog (message boxes with named buttons) and modern controls
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#,
        );
        res.compile().expect("Windows resources");
    }
}
