use proxy_core::{ProxyService, Storage};
use tauri::{Manager, RunEvent, WindowEvent};
#[cfg(debug_assertions)]
use tracing_subscriber::EnvFilter;

mod commands;
mod error;
mod keychain;
mod main_window;
mod typed_path;

pub use error::IpcError;

pub struct AppState {
    pub proxy_service: ProxyService,
}

#[cfg(debug_assertions)]
fn init_tracing() {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,mandar_app_lib=debug,proxy_core=debug"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();
}

#[cfg(not(debug_assertions))]
fn init_tracing() {}

fn stop_proxy_for_app(app_handle: &tauri::AppHandle) {
    let proxy_service = {
        let Some(state) = app_handle.try_state::<AppState>() else {
            return;
        };
        state.proxy_service.clone()
    };

    tauri::async_runtime::block_on(async move {
        if let Err(error) = proxy_service.stop().await {
            tracing::warn!(error = %error, "failed to stop proxy during shutdown");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    let builder = tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;

            let database_path = data_dir.join("mandar.db");
            let storage = Storage::open_file(&database_path)?;
            let proxy_service = ProxyService::new(&data_dir, storage)?;

            let flusher_service = proxy_service.clone();
            tauri::async_runtime::spawn(async move {
                flusher_service.ensure_flusher_started();
            });

            app.manage(AppState { proxy_service });
            main_window::create_main_window(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                stop_proxy_for_app(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_proxy,
            commands::stop_proxy,
            commands::get_proxy_status,
            commands::get_proxy_config,
            commands::update_proxy_config,
            commands::list_impersonation_profiles,
            commands::get_ca_info,
            commands::export_ca_cert,
            commands::regenerate_ca_cert,
            commands::get_ca_trust,
            commands::install_ca_in_keychain,
            commands::remove_ca_from_keychain,
            commands::set_intercept_enabled,
            commands::list_pending_intercepts,
            commands::resolve_intercept,
            commands::query_flows,
            commands::get_flow_detail,
            commands::list_websocket_messages,
            commands::get_websocket_message,
            commands::delete_flow,
            commands::clear_history,
            commands::export_session,
            commands::import_session,
            commands::list_intercept_rules,
            commands::save_intercept_rule,
            commands::delete_intercept_rule,
            commands::reorder_intercept_rules,
            commands::list_rewrite_rules,
            commands::save_rewrite_rule,
            commands::delete_rewrite_rule,
            commands::reorder_rewrite_rules,
            commands::test_rule_match,
            commands::send_repeater_request,
            commands::cancel_repeater_request,
            commands::subscribe_flows,
            commands::subscribe_intercepts
        ]);

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(error) => {
            tracing::error!(error = %error, "failed to build tauri application");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            stop_proxy_for_app(app_handle);
        }
    });
}
