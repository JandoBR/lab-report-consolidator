mod api;
#[cfg(target_os = "linux")]
mod linux;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        linux::ensure_gschemas();
        linux::apply_linux_graphics_workarounds();
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(api::AppState::default())
        .invoke_handler(tauri::generate_handler![
            api::anla_subterranea::anla_subterranea_add_reports,
            api::anla_subterranea::anla_subterranea_reports,
            api::anla_subterranea::anla_subterranea_remove_report,
            api::anla_subterranea::anla_subterranea_clear_reports,
            api::anla_subterranea::anla_subterranea_build,
            api::anla_subterranea::anla_subterranea_options,
            api::plan_manejo::plan_manejo_get,
            api::plan_manejo::plan_manejo_set,
            api::plan_manejo::plan_manejo_remove,
            api::export::export_report,
            api::projects::list_projects,
            api::projects::create_project,
            api::projects::delete_project,
            api::projects::open_project,
            api::projects::close_project,
            api::projects::default_output_for,
            api::projects::load_project,
            api::projects::save_project,
            api::projects::set_project_output,
            api::projects::default_export_dir,
            api::startup_folder,
            api::open_path,
            api::reveal_path,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the application");
}
