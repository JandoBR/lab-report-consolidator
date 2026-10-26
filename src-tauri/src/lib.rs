mod api;
mod project;

use api::AppState;

#[cfg(target_os = "linux")]
fn ensure_gschemas() {
    use std::env;
    use std::path::Path;

    // GTK/GLib necesitan un directorio de esquemas GSettings. En NixOS el
    // entorno no siempre los expone, así que llevamos una copia compilada
    // dentro del binario y la materializamos en un directorio temporal.
    static GSCHEMAS: &[u8] = include_bytes!("../resources/schemas/gschemas.compiled");

    let is_valid = |dir: &Path| dir.join("gschemas.compiled").is_file();

    if let Some(dir) = env::var_os("GSETTINGS_SCHEMA_DIR") {
        if is_valid(Path::new(&dir)) {
            return;
        }
    }

    let target = env::temp_dir().join("consucaribe-gschemas");
    if std::fs::create_dir_all(&target).is_ok() {
        let file = target.join("gschemas.compiled");
        if file.is_file() || std::fs::write(&file, GSCHEMAS).is_ok() {
            env::set_var("GSETTINGS_SCHEMA_DIR", &target);
        }
    }
}

#[cfg(target_os = "linux")]
fn apply_linux_graphics_workarounds() {
    use std::env;

    // WebKitGTK (GTK3) calcula su zoom como gdk_screen_get_resolution() / 96.
    // En Wayland GDK puede devolver -1 (DPI desconocido), lo que produce
    // devicePixelRatio = -1/96 y colapsa la interfaz. Si hay XWayland
    // disponible, preferimos el backend X11 salvo que el usuario lo fije.
    //
    // Nota: forzar X11 no es la causa del `EGL_BAD_PARAMETER`; ese fallo venía
    // de un desajuste entre el `nixpkgs` del flake y el del sistema (Mesa/
    // WebKit). Mantén el flake actualizado junto con el sistema.
    if env::var_os("GDK_BACKEND").is_none()
        && env::var_os("WAYLAND_DISPLAY").is_some()
        && env::var_os("DISPLAY").is_some()
    {
        env::set_var("GDK_BACKEND", "x11");
    }

    // Evita ventanas en blanco por el renderizador DMA-BUF en algunos drivers.
    if env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        ensure_gschemas();
        apply_linux_graphics_workarounds();
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            api::settings_defaults,
            api::profiles,
            api::norms,
            api::cancel_extract,
            api::apply_settings,
            api::set_visibility,
            api::get_group,
            api::get_table,
            api::export_all,
            api::open_source,
            api::load_app_settings,
            api::save_app_settings,
            api::list_projects,
            api::create_project,
            api::delete_project,
            api::open_project,
            api::add_sources,
            api::remove_source,
            api::set_manual,
        ])
        .run(tauri::generate_context!())
        .expect("error al ejecutar la aplicación");
}
