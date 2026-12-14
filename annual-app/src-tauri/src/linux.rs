#[cfg(target_os = "linux")]
pub fn ensure_gschemas() {
    use std::env;
    use std::path::Path;

    // GTK/GLib need a GSettings schema directory. On NixOS the environment does
    // not always expose them, so we carry a compiled copy inside the binary and
    // materialize it into a temporary directory.
    static GSCHEMAS: &[u8] = include_bytes!("../resources/schemas/gschemas.compiled");

    let is_valid = |dir: &Path| dir.join("gschemas.compiled").is_file();

    if let Some(dir) = env::var_os("GSETTINGS_SCHEMA_DIR") {
        if is_valid(Path::new(&dir)) {
            return;
        }
    }

    let target = env::temp_dir().join("consucaribe-annual-gschemas");
    if std::fs::create_dir_all(&target).is_ok() {
        let file = target.join("gschemas.compiled");
        if file.is_file() || std::fs::write(&file, GSCHEMAS).is_ok() {
            env::set_var("GSETTINGS_SCHEMA_DIR", &target);
        }
    }
}

#[cfg(target_os = "linux")]
pub fn apply_linux_graphics_workarounds() {
    use std::env;

    // WebKitGTK (GTK3) calculates its zoom as gdk_screen_get_resolution() / 96.
    // On Wayland GDK may return -1 (unknown DPI), which produces
    // devicePixelRatio = -1/96 and collapses the interface. If XWayland is
    // available, we prefer the X11 backend unless the user sets it.
    //
    // Note: forcing X11 is not the cause of the `EGL_BAD_PARAMETER`; that failure
    // came from a mismatch between the flake's `nixpkgs` and the system one
    // (Mesa/WebKit). Keep the flake up to date together with the system.
    if env::var_os("GDK_BACKEND").is_none()
        && env::var_os("WAYLAND_DISPLAY").is_some()
        && env::var_os("DISPLAY").is_some()
    {
        env::set_var("GDK_BACKEND", "x11");
    }

    // Prevents blank windows caused by the DMA-BUF renderer on some drivers.
    if env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}
