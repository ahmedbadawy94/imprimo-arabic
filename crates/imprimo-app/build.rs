fn main() {
    slint_build::compile_with_config("ui/app.slint", slint_build::CompilerConfiguration::new().with_style("fluent".into()))
        .expect("Slint build failed");
    // Windows: the icon of Imprimo.exe (Explorer, taskbar)
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icon/imprimo-rs.ico");
        res.compile().expect("Windows resources");
    }
}
