use proxy_core::{
    CaAuthority, CaExportFormat, CaInfo, FlowBatchEvent, FlowDetail, FlowId, FlowQuery,
    FlowSummary, ImpersonationProfileInfo, InterceptDecision, InterceptEvent, InterceptRule,
    PendingIntercept, ProxyConfig, ProxyStatus, RepeaterRequest, RepeaterResponse, RepeaterSendId,
    RewriteRule, RuleId, RuleTestInput, RuleTestResult, WebSocketMessageDetail, WebSocketMessageId,
    WebSocketMessagePage,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tokio::sync::broadcast::error::RecvError;

use crate::error::IpcError;
use crate::keychain::{self, CaTrust, KeychainError};
use crate::typed_path::resolve_typed_path;
use crate::AppState;

#[tauri::command]
pub async fn start_proxy(state: State<'_, AppState>) -> Result<ProxyStatus, IpcError> {
    state.proxy_service.start().await.map_err(IpcError::from)
}

#[tauri::command]
pub async fn stop_proxy(state: State<'_, AppState>) -> Result<ProxyStatus, IpcError> {
    state.proxy_service.stop().await.map_err(IpcError::from)
}

#[tauri::command]
pub fn get_proxy_status(state: State<'_, AppState>) -> Result<ProxyStatus, IpcError> {
    Ok(state.proxy_service.status())
}

#[tauri::command]
pub fn get_proxy_config(state: State<'_, AppState>) -> Result<ProxyConfig, IpcError> {
    Ok(state.proxy_service.config())
}

#[tauri::command]
pub async fn update_proxy_config(
    state: State<'_, AppState>,
    config: ProxyConfig,
) -> Result<ProxyConfig, IpcError> {
    state
        .proxy_service
        .update_config(config)
        .await
        .map_err(IpcError::from)
}

/// Empty when the app was built without browser impersonation.
#[tauri::command]
pub fn list_impersonation_profiles(state: State<'_, AppState>) -> Vec<ImpersonationProfileInfo> {
    state.proxy_service.impersonation_profiles()
}

#[tauri::command]
pub fn get_ca_info(state: State<'_, AppState>) -> Result<CaInfo, IpcError> {
    Ok(state.proxy_service.ca_info())
}

#[tauri::command]
pub async fn export_ca_cert(
    app: AppHandle,
    state: State<'_, AppState>,
    format: CaExportFormat,
    destination_path: String,
) -> Result<String, IpcError> {
    let destination = resolve_typed_path(&app, &destination_path)?;
    state
        .proxy_service
        .export_ca_cert(&destination, format)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn regenerate_ca_cert(state: State<'_, AppState>) -> Result<CaInfo, IpcError> {
    state
        .proxy_service
        .regenerate_ca()
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn get_ca_trust(state: State<'_, AppState>) -> Result<CaTrust, IpcError> {
    run_keychain_task(state.proxy_service.current_ca(), keychain::read_trust).await
}

#[tauri::command]
pub async fn install_ca_in_keychain(state: State<'_, AppState>) -> Result<CaTrust, IpcError> {
    run_keychain_task(state.proxy_service.current_ca(), keychain::install).await
}

#[tauri::command]
pub async fn remove_ca_from_keychain(state: State<'_, AppState>) -> Result<CaTrust, IpcError> {
    run_keychain_task(state.proxy_service.current_ca(), keychain::remove).await
}

// macOS holds these calls open while its password dialog is up.
async fn run_keychain_task(
    ca_authority: CaAuthority,
    task: fn(&CaAuthority) -> Result<CaTrust, KeychainError>,
) -> Result<CaTrust, IpcError> {
    tauri::async_runtime::spawn_blocking(move || task(&ca_authority))
        .await
        .map_err(|error| IpcError::new("keychain_error", error.to_string(), None))?
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn set_intercept_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .set_intercept_enabled(enabled)
        .await
        .map(|_| ())
        .map_err(IpcError::from)
}

#[tauri::command]
pub fn list_pending_intercepts(
    state: State<'_, AppState>,
) -> Result<Vec<PendingIntercept>, IpcError> {
    Ok(state.proxy_service.list_pending_intercepts())
}

#[tauri::command]
pub fn resolve_intercept(
    state: State<'_, AppState>,
    flow_id: FlowId,
    decision: InterceptDecision,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .resolve_intercept(flow_id, decision)
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn query_flows(
    state: State<'_, AppState>,
    query: FlowQuery,
) -> Result<Vec<FlowSummary>, IpcError> {
    state
        .proxy_service
        .query_flows(query)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn get_flow_detail(
    state: State<'_, AppState>,
    flow_id: FlowId,
) -> Result<FlowDetail, IpcError> {
    let detail = state
        .proxy_service
        .get_flow_detail(flow_id)
        .await
        .map_err(IpcError::from)?;

    match detail {
        Some(detail) => Ok(detail),
        None => Err(IpcError::not_found(format!("flow {flow_id} not found"))),
    }
}

#[tauri::command]
pub async fn list_websocket_messages(
    state: State<'_, AppState>,
    flow_id: FlowId,
    after: Option<WebSocketMessageId>,
) -> Result<WebSocketMessagePage, IpcError> {
    state
        .proxy_service
        .list_websocket_messages(flow_id, after)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn get_websocket_message(
    state: State<'_, AppState>,
    message_id: WebSocketMessageId,
) -> Result<WebSocketMessageDetail, IpcError> {
    let message = state
        .proxy_service
        .get_websocket_message(message_id)
        .await
        .map_err(IpcError::from)?;

    match message {
        Some(message) => Ok(message),
        None => Err(IpcError::not_found("message not found".to_owned())),
    }
}

#[tauri::command]
pub async fn delete_flow(state: State<'_, AppState>, flow_id: FlowId) -> Result<bool, IpcError> {
    state
        .proxy_service
        .delete_flow(flow_id)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn clear_history(state: State<'_, AppState>) -> Result<(), IpcError> {
    state
        .proxy_service
        .clear_history()
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn export_session(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(), IpcError> {
    let destination = resolve_typed_path(&app, &path)?;
    state
        .proxy_service
        .export_session(&destination)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn import_session(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(), IpcError> {
    let source = resolve_typed_path(&app, &path)?;
    state
        .proxy_service
        .import_session(&source)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn list_intercept_rules(
    state: State<'_, AppState>,
) -> Result<Vec<InterceptRule>, IpcError> {
    state
        .proxy_service
        .list_intercept_rules()
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn save_intercept_rule(
    state: State<'_, AppState>,
    rule: InterceptRule,
) -> Result<InterceptRule, IpcError> {
    let saved_rule = rule.clone();
    state
        .proxy_service
        .save_intercept_rule(rule)
        .await
        .map_err(IpcError::from)?;

    Ok(saved_rule)
}

#[tauri::command]
pub async fn delete_intercept_rule(
    state: State<'_, AppState>,
    rule_id: RuleId,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .delete_intercept_rule(rule_id)
        .await
        .map(|_| ())
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn reorder_intercept_rules(
    state: State<'_, AppState>,
    ordered_rule_ids: Vec<RuleId>,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .reorder_intercept_rules(ordered_rule_ids)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn list_rewrite_rules(state: State<'_, AppState>) -> Result<Vec<RewriteRule>, IpcError> {
    state
        .proxy_service
        .list_rewrite_rules()
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn save_rewrite_rule(
    state: State<'_, AppState>,
    rule: RewriteRule,
) -> Result<RewriteRule, IpcError> {
    let saved_rule = rule.clone();
    state
        .proxy_service
        .save_rewrite_rule(rule)
        .await
        .map_err(IpcError::from)?;

    Ok(saved_rule)
}

#[tauri::command]
pub async fn delete_rewrite_rule(
    state: State<'_, AppState>,
    rule_id: RuleId,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .delete_rewrite_rule(rule_id)
        .await
        .map(|_| ())
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn reorder_rewrite_rules(
    state: State<'_, AppState>,
    ordered_rule_ids: Vec<RuleId>,
) -> Result<(), IpcError> {
    state
        .proxy_service
        .reorder_rewrite_rules(ordered_rule_ids)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn test_rule_match(
    state: State<'_, AppState>,
    input: RuleTestInput,
) -> Result<RuleTestResult, IpcError> {
    state
        .proxy_service
        .test_rule_match(input)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub async fn send_repeater_request(
    state: State<'_, AppState>,
    send_id: RepeaterSendId,
    request: RepeaterRequest,
) -> Result<RepeaterResponse, IpcError> {
    state
        .proxy_service
        .send_repeater_request(send_id, request)
        .await
        .map_err(IpcError::from)
}

#[tauri::command]
pub fn cancel_repeater_request(state: State<'_, AppState>, send_id: RepeaterSendId) {
    state.proxy_service.cancel_repeater_request(&send_id);
}

#[tauri::command]
pub fn subscribe_flows(
    state: State<'_, AppState>,
    channel: Channel<FlowBatchEvent>,
) -> Result<(), IpcError> {
    let mut receiver = state.proxy_service.subscribe_flows();

    tauri::async_runtime::spawn(async move {
        loop {
            match receiver.recv().await {
                Ok(event) => {
                    if let Err(error) = channel.send(event) {
                        tracing::debug!(error = %error, "flow subscriber channel closed");
                        break;
                    }
                }
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "flow event subscriber lagged");
                }
                Err(RecvError::Closed) => break,
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub fn subscribe_intercepts(
    state: State<'_, AppState>,
    channel: Channel<InterceptEvent>,
) -> Result<(), IpcError> {
    let proxy_service = state.proxy_service.clone();
    // Subscribing before the snapshot is taken means nothing can be paused unnoticed in between.
    let mut receiver = proxy_service.subscribe_intercepts();
    let take_snapshot = move || InterceptEvent::Snapshot {
        pending: proxy_service.list_pending_intercepts(),
    };

    tauri::async_runtime::spawn(async move {
        let mut next_event = take_snapshot();
        loop {
            if let Err(error) = channel.send(next_event) {
                tracing::debug!(error = %error, "intercept subscriber channel closed");
                break;
            }
            next_event = match receiver.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::warn!(skipped, "intercept event subscriber lagged");
                    take_snapshot()
                }
                Err(RecvError::Closed) => break,
            };
        }
    });

    Ok(())
}
