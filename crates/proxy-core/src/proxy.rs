use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use http::header::{self, HeaderName, HeaderValue};
use http::request::Parts;
use http::uri::Uri;
use http::{Method, Request, Response, StatusCode, Version};
use http_body_util::BodyExt;
use hudsucker::{Body, HttpContext, HttpHandler, RequestOrResponse};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::ca::{CaAuthority, CaExportFormat};
use crate::error::ProxyError;
use crate::intercept::InterceptQueue;
use crate::pipeline::{run_storage_blocking, FlowBatcher, FlowContext, Pipeline, RequestOutcome};
use crate::repeater::Repeater;
use crate::rules;
use crate::storage::Storage;
use crate::types::{
    CaInfo, FlowBatchEvent, FlowDetail, FlowId, FlowQuery, FlowSummary, HttpHeader,
    ImpersonationProfileInfo, InterceptDecision, InterceptEvent, InterceptRule, PendingIntercept,
    ProxyConfig, ProxyStatus, RepeaterRequest, RepeaterResponse, RepeaterSendId, RewriteRule,
    RuleId, RuleTestInput, RuleTestResult, WebSocketMessageDetail, WebSocketMessageId,
    WebSocketMessagePage,
};
use crate::upstream::{
    available_impersonation_profiles, build_upstream_https_connector, headers_from_http,
    upstream_error_message, UpstreamRequest, UpstreamResponse, UpstreamTransport,
    WebSocketResponse,
};
use crate::websocket::{run_websocket_tunnel, WebSocketRecorder};

const FLOW_BATCH_INTERVAL_MS: u64 = 50;
const FLOW_BATCH_CHANNEL_CAPACITY: usize = 256;
const INTERCEPT_EVENT_CHANNEL_CAPACITY: usize = 256;
const MAGIC_CERT_HOST: &str = "mandar.local";
const MAGIC_CERT_PATH: &str = "/cert";
const MAGIC_CERT_PEM_PATH: &str = "/cert.pem";
const MAGIC_CERT_DER_PATH: &str = "/cert.der";
const PEM_CONTENT_TYPE: &str = "application/x-pem-file";
const DER_CONTENT_TYPE: &str = "application/pkix-cert";
const TEXT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

#[derive(Clone)]
pub struct ProxyService {
    inner: Arc<ProxyServiceInner>,
}

struct ProxyServiceInner {
    data_dir: PathBuf,
    ca: RwLock<CaAuthority>,
    pipeline: Pipeline,
    runtime: Mutex<ProxyRuntime>,
    repeater: Repeater,
    flusher_shutdown: CancellationToken,
    flusher_started: AtomicBool,
}

#[derive(Default)]
struct ProxyRuntime {
    task: Option<JoinHandle<()>>,
    shutdown_token: Option<CancellationToken>,
    websocket_tunnels: TaskTracker,
    bound_host: Option<String>,
    bound_port: Option<u16>,
}

impl Drop for ProxyServiceInner {
    fn drop(&mut self) {
        self.flusher_shutdown.cancel();

        let mut runtime = match self.runtime.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let shutdown_token = runtime.shutdown_token.take();
        let task = runtime.task.take();
        drop(runtime);

        if let Some(token) = shutdown_token {
            token.cancel();
        }
        if let Some(task) = task {
            task.abort();
        }
        self.pipeline.intercept_queue().forward_all_pending();
    }
}

impl ProxyService {
    pub fn new(data_dir: &Path, storage: Storage) -> Result<Self, ProxyError> {
        let config = storage.load_config()?;
        Self::new_with_config(data_dir, storage, config)
    }

    pub fn new_with_config(
        data_dir: &Path,
        storage: Storage,
        config: ProxyConfig,
    ) -> Result<Self, ProxyError> {
        validate_service_config(&config)?;

        let ca = CaAuthority::load_or_create(data_dir)?;
        let next_flow_id = Arc::new(AtomicU64::new(storage.max_flow_id()?.saturating_add(1)));
        let config = Arc::new(RwLock::new(config));
        let intercept_queue = InterceptQueue::new();

        let (flow_batch_sender, _) = broadcast::channel(FLOW_BATCH_CHANNEL_CAPACITY);
        let flow_batcher = FlowBatcher::new(flow_batch_sender);
        let (intercept_sender, _) = broadcast::channel(INTERCEPT_EVENT_CHANNEL_CAPACITY);

        let pipeline = Pipeline::new(
            storage,
            intercept_queue,
            config,
            next_flow_id,
            flow_batcher,
            intercept_sender,
        );

        let service = Self {
            inner: Arc::new(ProxyServiceInner {
                data_dir: data_dir.to_path_buf(),
                ca: RwLock::new(ca),
                pipeline,
                runtime: Mutex::new(ProxyRuntime::default()),
                repeater: Repeater::default(),
                flusher_shutdown: CancellationToken::new(),
                flusher_started: AtomicBool::new(false),
            }),
        };
        service.ensure_flusher_started();
        Ok(service)
    }

    pub fn ensure_flusher_started(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };

        if self
            .inner
            .flusher_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let flusher_token = self.inner.flusher_shutdown.clone();
        let flusher_pipeline = self.inner.pipeline.clone();

        handle.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(FLOW_BATCH_INTERVAL_MS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = flusher_token.cancelled() => {
                        flusher_pipeline.flush_flows();
                        break;
                    }
                    _ = interval.tick() => {
                        flusher_pipeline.flush_flows();
                    }
                }
            }
        });
    }

    pub fn status(&self) -> ProxyStatus {
        let config = self.inner.pipeline.read_config();
        let runtime = self.lock_runtime();
        let running = runtime
            .task
            .as_ref()
            .is_some_and(|task| !task.is_finished());

        let (listen_host, listen_port) = if running {
            let host = runtime
                .bound_host
                .clone()
                .unwrap_or_else(|| config.listen_host.clone());
            let port = runtime.bound_port.unwrap_or(config.listen_port);
            (host, port)
        } else if config.listen_port != 0 {
            (config.listen_host.clone(), config.listen_port)
        } else {
            let host = runtime
                .bound_host
                .clone()
                .unwrap_or_else(|| config.listen_host.clone());
            let port = runtime.bound_port.unwrap_or(0);
            (host, port)
        };
        drop(runtime);

        let pending_intercepts = self.inner.pipeline.intercept_queue().pending_count();
        let ca_info = Some(self.current_ca().ca_info());

        ProxyStatus {
            running,
            listen_host,
            listen_port,
            pending_intercepts,
            ca_info,
        }
    }

    pub fn config(&self) -> ProxyConfig {
        self.inner.pipeline.read_config()
    }

    pub fn impersonation_profiles(&self) -> Vec<ImpersonationProfileInfo> {
        available_impersonation_profiles()
    }

    pub async fn update_config(&self, config: ProxyConfig) -> Result<ProxyConfig, ProxyError> {
        validate_service_config(&config)?;
        if config.impersonation.enabled && available_impersonation_profiles().is_empty() {
            return Err(ProxyError::Validation(
                "browser impersonation is not included in this build".to_owned(),
            ));
        }
        self.persist_config(&config).await?;

        let previous = self.inner.pipeline.read_config();
        self.inner.pipeline.write_config(config.clone());

        if previous.intercept_enabled && !config.intercept_enabled {
            self.inner.pipeline.intercept_queue().forward_all_pending();
        }

        let listener_changed = previous.listen_host != config.listen_host
            || previous.listen_port != config.listen_port
            || previous.allow_insecure_upstream_tls != config.allow_insecure_upstream_tls
            || previous.impersonation != config.impersonation;

        if listener_changed && self.status().running {
            self.stop().await?;
            self.start().await?;
        }

        Ok(config)
    }

    pub async fn set_intercept_enabled(&self, enabled: bool) -> Result<ProxyConfig, ProxyError> {
        let mut config = self.inner.pipeline.read_config();
        config.intercept_enabled = enabled;
        self.update_config(config).await
    }

    pub fn ca_info(&self) -> CaInfo {
        self.current_ca().ca_info()
    }

    pub async fn export_ca_cert(
        &self,
        dest: &Path,
        format: CaExportFormat,
    ) -> Result<String, ProxyError> {
        let ca = self.current_ca();
        let dest_path = dest.to_path_buf();

        tokio::task::spawn_blocking(move || ca.export_cert(&dest_path, format))
            .await
            .map_err(|error| ProxyError::Ca(format!("blocking CA export task failed: {error}")))?
    }

    pub async fn regenerate_ca(&self) -> Result<CaInfo, ProxyError> {
        let data_dir = self.inner.data_dir.clone();
        let new_ca = tokio::task::spawn_blocking(move || CaAuthority::regenerate(&data_dir))
            .await
            .map_err(|error| {
                ProxyError::Ca(format!("blocking CA regeneration task failed: {error}"))
            })??;
        let new_info = new_ca.ca_info();

        {
            let mut ca_guard = match self.inner.ca.write() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            *ca_guard = new_ca;
        }

        if self.status().running {
            self.stop().await?;
            self.start().await?;
        }

        Ok(new_info)
    }

    pub fn list_pending_intercepts(&self) -> Vec<PendingIntercept> {
        self.inner.pipeline.intercept_queue().list_pending()
    }

    pub fn resolve_intercept(
        &self,
        flow_id: FlowId,
        decision: InterceptDecision,
    ) -> Result<(), ProxyError> {
        self.inner
            .pipeline
            .intercept_queue()
            .resolve(flow_id, decision)
    }

    pub async fn query_flows(&self, query: FlowQuery) -> Result<Vec<FlowSummary>, ProxyError> {
        self.run_storage_task(move |storage| storage.query_flows(&query))
            .await
    }

    pub async fn get_flow_detail(&self, flow_id: FlowId) -> Result<Option<FlowDetail>, ProxyError> {
        self.run_storage_task(move |storage| storage.get_flow_detail(flow_id))
            .await
    }

    pub async fn list_websocket_messages(
        &self,
        flow_id: FlowId,
        after: Option<WebSocketMessageId>,
    ) -> Result<WebSocketMessagePage, ProxyError> {
        self.run_storage_task(move |storage| storage.list_websocket_messages(flow_id, after))
            .await
    }

    pub async fn get_websocket_message(
        &self,
        message_id: WebSocketMessageId,
    ) -> Result<Option<WebSocketMessageDetail>, ProxyError> {
        self.run_storage_task(move |storage| storage.get_websocket_message(message_id))
            .await
    }

    pub async fn delete_flow(&self, flow_id: FlowId) -> Result<bool, ProxyError> {
        self.run_storage_task(move |storage| storage.delete_flow(flow_id))
            .await
    }

    pub async fn clear_history(&self) -> Result<(), ProxyError> {
        self.ensure_flusher_started();
        self.run_storage_task(|storage| storage.clear_history())
            .await?;
        self.inner.pipeline.mark_flows_cleared();
        Ok(())
    }

    pub async fn export_session(&self, dest: &Path) -> Result<(), ProxyError> {
        let dest_path = dest.to_path_buf();
        self.run_storage_task(move |storage| storage.export_session(&dest_path))
            .await
    }

    pub async fn import_session(&self, src: &Path) -> Result<(), ProxyError> {
        let src_path = src.to_path_buf();
        let pipeline = self.inner.pipeline.clone();
        self.run_storage_task(move |storage| {
            storage.import_session(&src_path)?;
            pipeline.skip_stored_flow_ids(&storage)
        })
        .await
    }

    pub async fn list_intercept_rules(&self) -> Result<Vec<InterceptRule>, ProxyError> {
        self.run_storage_task(|storage| storage.list_intercept_rules())
            .await
    }

    pub async fn save_intercept_rule(&self, rule: InterceptRule) -> Result<(), ProxyError> {
        self.run_storage_task(move |storage| storage.save_intercept_rule(&rule))
            .await
    }

    pub async fn delete_intercept_rule(&self, rule_id: RuleId) -> Result<bool, ProxyError> {
        self.run_storage_task(move |storage| storage.delete_intercept_rule(&rule_id))
            .await
    }

    pub async fn reorder_intercept_rules(
        &self,
        ordered_ids: Vec<RuleId>,
    ) -> Result<(), ProxyError> {
        self.run_storage_task(move |storage| storage.reorder_intercept_rules(&ordered_ids))
            .await
    }

    pub async fn list_rewrite_rules(&self) -> Result<Vec<RewriteRule>, ProxyError> {
        self.run_storage_task(|storage| storage.list_rewrite_rules())
            .await
    }

    pub async fn save_rewrite_rule(&self, rule: RewriteRule) -> Result<(), ProxyError> {
        self.run_storage_task(move |storage| storage.save_rewrite_rule(&rule))
            .await
    }

    pub async fn delete_rewrite_rule(&self, rule_id: RuleId) -> Result<bool, ProxyError> {
        self.run_storage_task(move |storage| storage.delete_rewrite_rule(&rule_id))
            .await
    }

    pub async fn reorder_rewrite_rules(&self, ordered_ids: Vec<RuleId>) -> Result<(), ProxyError> {
        self.run_storage_task(move |storage| storage.reorder_rewrite_rules(&ordered_ids))
            .await
    }

    pub async fn test_rule_match(
        &self,
        input: RuleTestInput,
    ) -> Result<RuleTestResult, ProxyError> {
        let (intercept_rules, rewrite_rules) = self
            .run_storage_task(|storage| {
                let intercept_rules = storage.list_intercept_rules()?;
                let rewrite_rules = storage.list_rewrite_rules()?;
                Ok((intercept_rules, rewrite_rules))
            })
            .await?;

        rules::test_rule_match(&input, &intercept_rules, &rewrite_rules)
    }

    pub async fn send_repeater_request(
        &self,
        send_id: RepeaterSendId,
        request: RepeaterRequest,
    ) -> Result<RepeaterResponse, ProxyError> {
        let config = self.inner.pipeline.read_config();
        self.inner.repeater.send(send_id, request, &config).await
    }

    pub fn cancel_repeater_request(&self, send_id: &RepeaterSendId) {
        self.inner.repeater.cancel(send_id);
    }

    pub fn subscribe_flows(&self) -> broadcast::Receiver<FlowBatchEvent> {
        self.ensure_flusher_started();
        self.inner.pipeline.subscribe_flows()
    }

    pub fn subscribe_intercepts(&self) -> broadcast::Receiver<InterceptEvent> {
        self.inner.pipeline.subscribe_intercepts()
    }

    pub async fn start(&self) -> Result<ProxyStatus, ProxyError> {
        self.ensure_flusher_started();
        let already_running = {
            let mut runtime = self.lock_runtime();
            if runtime
                .task
                .as_ref()
                .is_some_and(|task| !task.is_finished())
            {
                true
            } else {
                runtime.task = None;
                runtime.shutdown_token = None;
                false
            }
        };

        if already_running {
            return Ok(self.status());
        }

        let config = self.inner.pipeline.read_config();
        validate_service_config(&config)?;

        let listener = TcpListener::bind((config.listen_host.as_str(), config.listen_port))
            .await
            .map_err(|error| {
                ProxyError::Proxy(format!(
                    "failed to bind {}:{}: {error}",
                    config.listen_host, config.listen_port
                ))
            })?;
        let local_address = listener.local_addr().map_err(|error| {
            ProxyError::Proxy(format!("failed to read bound listener address: {error}"))
        })?;
        let bound_port = local_address.port();

        let connector = build_upstream_https_connector(config.allow_insecure_upstream_tls)?;
        let upstream = UpstreamTransport::new(connector.clone(), &config)?;
        let ca = self.current_ca();

        let shutdown_token = CancellationToken::new();
        let websocket_tunnels = TaskTracker::new();
        let handler = ProxyHandler {
            pipeline: self.inner.pipeline.clone(),
            ca: ca.clone(),
            upstream,
            shutdown_token: shutdown_token.clone(),
            websocket_tunnels: websocket_tunnels.clone(),
        };

        let shutdown_token_for_proxy = shutdown_token.clone();

        let proxy = hudsucker::Proxy::builder()
            .with_listener(listener)
            .with_ca(ca)
            .with_http_connector(connector)
            .with_http_handler(handler)
            .with_graceful_shutdown(async move {
                shutdown_token_for_proxy.cancelled().await;
            })
            .build()
            .map_err(|error| ProxyError::Proxy(format!("failed to build proxy: {error}")))?;

        let task = tokio::spawn(async move {
            if let Err(error) = proxy.start().await {
                tracing::error!(error = %error, "proxy server stopped with error");
            }
        });

        {
            let mut runtime = self.lock_runtime();
            runtime.task = Some(task);
            runtime.shutdown_token = Some(shutdown_token);
            runtime.websocket_tunnels = websocket_tunnels;
            runtime.bound_host = Some(config.listen_host.clone());
            runtime.bound_port = Some(bound_port);
        }

        Ok(self.status())
    }

    pub async fn stop(&self) -> Result<ProxyStatus, ProxyError> {
        let (task, shutdown_token, websocket_tunnels) = {
            let mut runtime = self.lock_runtime();
            let task = runtime.task.take();
            let shutdown_token = runtime.shutdown_token.take();
            (task, shutdown_token, runtime.websocket_tunnels.clone())
        };

        if let Some(token) = shutdown_token {
            token.cancel();
        }
        self.inner.pipeline.intercept_queue().forward_all_pending();

        if let Some(task) = task {
            match task.await {
                Ok(()) => {}
                Err(error) if error.is_cancelled() => {}
                Err(error) => {
                    tracing::warn!(error = %error, "proxy task join failed");
                }
            }
        }

        // Closing tunnels still save their last messages.
        websocket_tunnels.close();
        websocket_tunnels.wait().await;

        Ok(self.status())
    }

    pub fn current_ca(&self) -> CaAuthority {
        match self.inner.ca.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn lock_runtime(&self) -> MutexGuard<'_, ProxyRuntime> {
        match self.inner.runtime.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    async fn persist_config(&self, config: &ProxyConfig) -> Result<(), ProxyError> {
        if config.listen_port == 0 {
            return Ok(());
        }

        let config_to_store = config.clone();
        self.run_storage_task(move |storage| storage.save_config(&config_to_store))
            .await
    }

    async fn run_storage_task<T, F>(&self, operation: F) -> Result<T, ProxyError>
    where
        T: Send + 'static,
        F: FnOnce(Storage) -> Result<T, ProxyError> + Send + 'static,
    {
        let storage = self.inner.pipeline.storage();
        run_storage_blocking(storage, operation).await
    }
}

#[derive(Clone)]
struct ProxyHandler {
    pipeline: Pipeline,
    ca: CaAuthority,
    upstream: UpstreamTransport,
    shutdown_token: CancellationToken,
    websocket_tunnels: TaskTracker,
}

enum ProxyDecision {
    Forward(Request<Body>),
    Respond(Response<Body>),
}

impl ProxyHandler {
    async fn should_intercept(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        let config = self.pipeline.read_config();
        let Some(host) = request_host(req) else {
            return true;
        };
        !host_matches_passthrough(&host, &config.tls_passthrough_hosts)
    }

    async fn handle_inner(
        &mut self,
        ctx: &HttpContext,
        req: Request<Body>,
    ) -> Result<ProxyDecision, ProxyError> {
        if req.method() == Method::CONNECT {
            return Ok(ProxyDecision::Forward(req));
        }

        let is_recorded = self.should_intercept(ctx, &req).await;
        if is_websocket_upgrade(&req) {
            let response = self.relay_websocket(req, is_recorded).await;
            return Ok(ProxyDecision::Respond(response));
        }
        if !is_recorded {
            let response = self.forward_raw(req).await?;
            return Ok(ProxyDecision::Respond(response));
        }

        let (parts, incoming_body) = req.into_parts();
        let method = parts.method.to_string();

        if let Some(response) = magic_cert_response(&self.ca, &method, &parts.uri) {
            return Ok(ProxyDecision::Respond(response));
        }

        let url = request_url(&parts, "http")?;
        let protocol = protocol_label(parts.version);
        let headers = headers_from_http(&parts.headers);
        let body = match incoming_body.collect().await {
            Ok(collected) => collected.to_bytes().to_vec(),
            Err(error) => {
                return Ok(ProxyDecision::Respond(build_text_response(
                    502,
                    &format!("failed to read request body: {error}"),
                )));
            }
        };

        let started_instant = Instant::now();
        let flow_id = FlowId(self.pipeline.next_flow_id());
        let outcome = match self
            .pipeline
            .begin_request(flow_id, method, url, protocol, headers, body)
            .await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                tracing::warn!(error = %error, "request pipeline failed");
                return Ok(ProxyDecision::Respond(build_text_response(
                    502,
                    &format!("request pipeline error: {error}"),
                )));
            }
        };

        let RequestOutcome {
            mut context,
            method: final_method,
            url: final_url,
            headers: final_headers,
            body: final_body,
            mock_response,
            dropped,
            force_response_intercept,
        } = outcome;

        if let Some(mock) = mock_response {
            let response_headers = mock.headers;
            let response_body = mock.body.into_bytes();
            let response =
                build_response(mock.status, response_headers.clone(), response_body.clone());
            let total_ms = elapsed_ms_u64(started_instant);

            if let Err(error) = self
                .pipeline
                .complete_mock_flow(
                    context,
                    mock.status,
                    response_headers,
                    response_body,
                    total_ms,
                )
                .await
            {
                tracing::warn!(error = %error, "failed to persist mock flow");
            }

            return Ok(ProxyDecision::Respond(response));
        }

        if dropped {
            let total_ms = elapsed_ms_u64(started_instant);
            if let Err(error) = self
                .pipeline
                .complete_dropped_request_flow(context, total_ms)
                .await
            {
                tracing::warn!(error = %error, "failed to persist dropped flow");
            }
            return Ok(ProxyDecision::Respond(build_text_response(502, "")));
        }

        let upstream_request = UpstreamRequest {
            method: final_method,
            url: final_url,
            headers: final_headers,
            host_override: None,
            body: final_body,
        };
        let upstream_response = match self.upstream.send(upstream_request).await {
            Ok(response) => response,
            Err(error) => {
                let message = upstream_error_message(error);
                return Ok(ProxyDecision::Respond(
                    self.complete_error_response(context, message, started_instant)
                        .await,
                ));
            }
        };

        let ttfb_ms = elapsed_ms_u64(started_instant);
        let upstream_status = upstream_response.status;
        let upstream_headers = upstream_response.headers;
        let upstream_body = match upstream_response.body.collect().await {
            Ok(collected) => collected.to_bytes().to_vec(),
            Err(error) => {
                let message = format!("failed to read upstream response body: {error}");
                return Ok(ProxyDecision::Respond(
                    self.complete_error_response(context, message, started_instant)
                        .await,
                ));
            }
        };

        let response_outcome = match self
            .pipeline
            .process_response(
                &mut context,
                upstream_status,
                upstream_headers,
                upstream_body,
                force_response_intercept,
                ttfb_ms,
            )
            .await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                context.ttfb_ms = Some(ttfb_ms);
                let message = format!("response pipeline failed: {error}");
                return Ok(ProxyDecision::Respond(
                    self.complete_error_response(context, message, started_instant)
                        .await,
                ));
            }
        };

        let total_ms = elapsed_ms_u64(started_instant);
        if let Err(error) = self.pipeline.finish_flow(context, total_ms).await {
            tracing::warn!(error = %error, "failed to persist flow");
        }

        if response_outcome.dropped {
            return Ok(ProxyDecision::Respond(build_text_response(502, "")));
        }

        let response = build_response(
            response_outcome.status,
            response_outcome.headers,
            response_outcome.body,
        );
        Ok(ProxyDecision::Respond(response))
    }

    async fn relay_websocket(&self, mut req: Request<Body>, is_recorded: bool) -> Response<Body> {
        let started_instant = Instant::now();
        let client_upgrade = hyper::upgrade::on(&mut req);
        let (parts, _) = req.into_parts();
        let url = match request_url(&parts, "http") {
            Ok(url) => url,
            Err(error) => return build_text_response(502, &format!("{error}\n")),
        };
        let headers = headers_from_http(&parts.headers);

        let flow_context = if is_recorded {
            self.begin_websocket_flow(&url, protocol_label(parts.version), &headers)
        } else {
            None
        };

        let websocket_response = self
            .upstream
            .open_websocket(UpstreamRequest {
                method: parts.method.to_string(),
                url,
                headers,
                host_override: None,
                body: Vec::new(),
            })
            .await;

        match websocket_response {
            Ok(WebSocketResponse::Accepted {
                headers,
                connection,
            }) => {
                let recorder = match flow_context {
                    Some(context) => {
                        self.start_recording_websocket(context, &headers, started_instant)
                            .await
                    }
                    None => None,
                };
                self.websocket_tunnels.spawn(run_websocket_tunnel(
                    client_upgrade,
                    connection,
                    recorder,
                    self.shutdown_token.clone(),
                ));
                build_websocket_accepted_response(headers)
            }
            Ok(WebSocketResponse::Refused(refusal)) => {
                self.relay_websocket_refusal(refusal, flow_context, started_instant)
                    .await
            }
            Err(error) => {
                self.websocket_error_response(error, flow_context, started_instant)
                    .await
            }
        }
    }

    fn begin_websocket_flow(
        &self,
        url: &str,
        protocol: String,
        headers: &[HttpHeader],
    ) -> Option<FlowContext> {
        match self.pipeline.begin_websocket_flow(url, protocol, headers) {
            Ok(context) => Some(context),
            Err(error) => {
                tracing::warn!(error = %error, "failed to record WebSocket handshake");
                None
            }
        }
    }

    async fn start_recording_websocket(
        &self,
        context: FlowContext,
        response_headers: &[HttpHeader],
        started_instant: Instant,
    ) -> Option<WebSocketRecorder> {
        let status = StatusCode::SWITCHING_PROTOCOLS.as_u16();
        let ttfb_ms = elapsed_ms_u64(started_instant);
        let opened_flow = self
            .pipeline
            .open_websocket_flow(context, status, response_headers, ttfb_ms)
            .await;

        match opened_flow {
            Ok(flow) => Some(WebSocketRecorder::new(
                self.pipeline.clone(),
                &flow,
                response_headers,
                started_instant,
            )),
            Err(error) => {
                tracing::warn!(error = %error, "failed to persist WebSocket flow");
                None
            }
        }
    }

    async fn relay_websocket_refusal(
        &self,
        refusal: UpstreamResponse,
        flow_context: Option<FlowContext>,
        started_instant: Instant,
    ) -> Response<Body> {
        let body = match refusal.body.collect().await {
            Ok(collected) => collected.to_bytes().to_vec(),
            Err(error) => {
                let error =
                    ProxyError::Proxy(format!("failed to read upstream response body: {error}"));
                return self
                    .websocket_error_response(error, flow_context, started_instant)
                    .await;
            }
        };

        if let Some(context) = flow_context {
            let total_ms = elapsed_ms_u64(started_instant);
            if let Err(error) = self
                .pipeline
                .complete_refused_websocket_flow(
                    context,
                    refusal.status,
                    &refusal.headers,
                    &body,
                    total_ms,
                )
                .await
            {
                tracing::warn!(error = %error, "failed to persist refused WebSocket flow");
            }
        }
        build_response(refusal.status, refusal.headers, body)
    }

    async fn websocket_error_response(
        &self,
        error: ProxyError,
        flow_context: Option<FlowContext>,
        started_instant: Instant,
    ) -> Response<Body> {
        tracing::warn!(error = %error, "failed to open upstream WebSocket");
        let message = upstream_error_message(error);
        match flow_context {
            Some(context) => {
                self.complete_error_response(context, message, started_instant)
                    .await
            }
            None => {
                let (status, headers, body) = error_response_parts(&message);
                build_response(status, headers, body)
            }
        }
    }

    async fn complete_error_response(
        &self,
        context: FlowContext,
        error_message: String,
        started_instant: Instant,
    ) -> Response<Body> {
        let total_ms = elapsed_ms_u64(started_instant);
        let (status, headers, body) = error_response_parts(&error_message);

        let response = build_response(status, headers.clone(), body.clone());
        if let Err(error) = self
            .pipeline
            .complete_error_flow(context, status, headers, body, error_message, total_ms)
            .await
        {
            tracing::warn!(error = %error, "failed to persist error flow");
        }

        response
    }

    async fn forward_raw(&self, req: Request<Body>) -> Result<Response<Body>, ProxyError> {
        let (parts, incoming_body) = req.into_parts();
        let url = request_url(&parts, "http")?;
        let headers = headers_from_http(&parts.headers);
        let body = incoming_body
            .collect()
            .await
            .map_err(|error| {
                ProxyError::Proxy(format!("failed to read passthrough request body: {error}"))
            })?
            .to_bytes()
            .to_vec();

        let upstream_response = self
            .upstream
            .send(UpstreamRequest {
                method: parts.method.to_string(),
                url,
                headers,
                host_override: None,
                body,
            })
            .await?;

        let response_body = upstream_response
            .body
            .collect()
            .await
            .map_err(|error| {
                ProxyError::Proxy(format!("failed to read upstream response body: {error}"))
            })?
            .to_bytes()
            .to_vec();

        Ok(build_response(
            upstream_response.status,
            upstream_response.headers,
            response_body,
        ))
    }
}

impl HttpHandler for ProxyHandler {
    async fn handle_request(&mut self, ctx: &HttpContext, req: Request<Body>) -> RequestOrResponse {
        match self.handle_inner(ctx, req).await {
            Ok(ProxyDecision::Forward(request)) => RequestOrResponse::Request(request),
            Ok(ProxyDecision::Respond(response)) => RequestOrResponse::Response(response),
            Err(error) => {
                tracing::error!(error = %error, "proxy handler failed");
                RequestOrResponse::Response(build_text_response(
                    502,
                    &format!("proxy error: {error}"),
                ))
            }
        }
    }

    async fn should_intercept_connect(&mut self, _ctx: &HttpContext, req: &Request<Body>) -> bool {
        let config = self.pipeline.read_config();
        let Some(host) = request_host(req) else {
            return true;
        };
        !host_matches_passthrough(&host, &config.tls_passthrough_hosts)
    }

    async fn should_intercept_tls(
        &mut self,
        _ctx: &HttpContext,
        client_hello: tokio_rustls::rustls::server::ClientHello<'_>,
    ) -> bool {
        let config = self.pipeline.read_config();
        match client_hello.server_name() {
            Some(server_name) => {
                !host_matches_passthrough(server_name, &config.tls_passthrough_hosts)
            }
            None => true,
        }
    }
}

fn validate_service_config(config: &ProxyConfig) -> Result<(), ProxyError> {
    if config.listen_host.trim().is_empty() {
        return Err(ProxyError::Validation(
            "listen host must not be empty".to_owned(),
        ));
    }

    if config.max_body_capture_bytes == 0 {
        return Err(ProxyError::Validation(
            "max body capture bytes must be greater than zero".to_owned(),
        ));
    }

    Ok(())
}

fn magic_cert_response(ca: &CaAuthority, method: &str, uri: &Uri) -> Option<Response<Body>> {
    if !method.eq_ignore_ascii_case("GET") {
        return None;
    }

    let authority = uri.authority()?;
    if !authority.host().eq_ignore_ascii_case(MAGIC_CERT_HOST) {
        return None;
    }

    let body = match uri.path() {
        MAGIC_CERT_PATH | MAGIC_CERT_PEM_PATH => (PEM_CONTENT_TYPE, ca.cert_pem_bytes().to_vec()),
        MAGIC_CERT_DER_PATH => (DER_CONTENT_TYPE, ca.cert_der_bytes().to_vec()),
        _ => return None,
    };

    Some(build_response_with_content_type(200, body.0, body.1))
}

fn request_url(parts: &Parts, default_scheme: &str) -> Result<String, ProxyError> {
    if parts.uri.scheme_str().is_some() && parts.uri.authority().is_some() {
        return Ok(parts.uri.to_string());
    }

    let scheme = parts.uri.scheme_str().unwrap_or(default_scheme);
    let authority = match parts.uri.authority() {
        Some(authority) => authority.as_str().to_owned(),
        None => match parts
            .headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
        {
            Some(host_header) => host_header.to_owned(),
            None => {
                return Err(ProxyError::Proxy(
                    "request is missing host authority".to_owned(),
                ));
            }
        },
    };

    let path_and_query = match parts.uri.path_and_query() {
        Some(path_and_query) => path_and_query.as_str(),
        None => "/",
    };

    Ok(format!("{scheme}://{authority}{path_and_query}"))
}

fn protocol_label(version: Version) -> String {
    match version {
        Version::HTTP_09 => "HTTP/0.9",
        Version::HTTP_10 => "HTTP/1.0",
        Version::HTTP_11 => "HTTP/1.1",
        Version::HTTP_2 => "HTTP/2.0",
        Version::HTTP_3 => "HTTP/3.0",
        _ => "HTTP/1.1",
    }
    .to_owned()
}

fn is_websocket_upgrade(req: &Request<Body>) -> bool {
    req.method() == Method::GET
        && header_lists_token(req, header::CONNECTION, "upgrade")
        && header_lists_token(req, header::UPGRADE, "websocket")
}

fn header_lists_token(req: &Request<Body>, name: HeaderName, expected_token: &str) -> bool {
    req.headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case(expected_token))
        })
}

fn build_websocket_accepted_response(headers: Vec<HttpHeader>) -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    for header in headers {
        let Ok(header_name) = HeaderName::from_bytes(header.name.as_bytes()) else {
            continue;
        };
        let Ok(header_value) = HeaderValue::from_bytes(header.value.as_bytes()) else {
            continue;
        };
        response.headers_mut().append(header_name, header_value);
    }
    response
}

fn request_host(req: &Request<Body>) -> Option<String> {
    if let Some(authority) = req.uri().authority() {
        return Some(authority.host().to_ascii_lowercase());
    }

    let host_header = req.headers().get(header::HOST)?.to_str().ok()?;
    host_from_header(host_header)
}

fn host_from_header(host_header: &str) -> Option<String> {
    let trimmed = host_header.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        return Some(rest[..end].to_ascii_lowercase());
    }

    let host = match trimmed.split(':').next() {
        Some(value) => value,
        None => trimmed,
    };
    Some(host.to_ascii_lowercase())
}

fn host_matches_passthrough(host: &str, passthrough_patterns: &[String]) -> bool {
    let normalized_host = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if normalized_host.is_empty() {
        return false;
    }

    for pattern in passthrough_patterns {
        let normalized_pattern = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
        if normalized_pattern.is_empty() {
            continue;
        }

        if let Some(suffix) = normalized_pattern.strip_prefix("*.") {
            let suffix_with_dot = format!(".{suffix}");
            if normalized_host.ends_with(&suffix_with_dot) {
                return true;
            }
        } else if normalized_pattern == "*" || normalized_host == normalized_pattern {
            return true;
        }
    }

    false
}

fn status_code_from_u16(status: u16) -> StatusCode {
    StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY)
}

fn build_response(status: u16, headers: Vec<HttpHeader>, body: Vec<u8>) -> Response<Body> {
    let mut builder = Response::builder().status(status_code_from_u16(status));

    for header in headers {
        if header.name.eq_ignore_ascii_case("content-length")
            || header.name.eq_ignore_ascii_case("transfer-encoding")
        {
            continue;
        }

        let Ok(header_name) = HeaderName::from_bytes(header.name.as_bytes()) else {
            continue;
        };
        let Ok(header_value) = HeaderValue::from_bytes(header.value.as_bytes()) else {
            continue;
        };

        builder = builder.header(header_name, header_value);
    }

    builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
    builder
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn build_text_response(status: u16, message: &str) -> Response<Body> {
    build_response_with_content_type(status, TEXT_CONTENT_TYPE, message.as_bytes().to_vec())
}

fn build_response_with_content_type(
    status: u16,
    content_type: &str,
    body: Vec<u8>,
) -> Response<Body> {
    let content_length = body.len();
    let response_builder = Response::builder()
        .status(status_code_from_u16(status))
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, content_length);

    response_builder
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn error_response_parts(error_message: &str) -> (u16, Vec<HttpHeader>, Vec<u8>) {
    let headers = vec![HttpHeader {
        name: "Content-Type".to_owned(),
        value: TEXT_CONTENT_TYPE.to_owned(),
    }];
    let body = format!("proxy error: {error_message}\n").into_bytes();
    (502, headers, body)
}

fn elapsed_ms_u64(started_instant: Instant) -> u64 {
    u64::try_from(started_instant.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_host_matching_handles_exact_and_wildcard_patterns() {
        let patterns = vec![
            "apple.com".to_owned(),
            "*.icloud.com".to_owned(),
            "Edge.Example.COM.".to_owned(),
        ];

        assert!(host_matches_passthrough("apple.com", &patterns));
        assert!(host_matches_passthrough("APPLE.COM", &patterns));
        assert!(host_matches_passthrough("sub.icloud.com", &patterns));
        assert!(host_matches_passthrough("a.b.icloud.com", &patterns));
        assert!(host_matches_passthrough("edge.example.com", &patterns));

        assert!(!host_matches_passthrough("icloud.com", &patterns));
        assert!(!host_matches_passthrough("notapple.com", &patterns));
        assert!(!host_matches_passthrough("example.com", &patterns));
    }

    #[test]
    fn request_host_extracts_authority_and_host_header() {
        let connect_request = Request::builder()
            .method(Method::CONNECT)
            .uri("example.com:443")
            .body(Body::empty())
            .expect("connect request");
        assert_eq!(
            request_host(&connect_request).as_deref(),
            Some("example.com")
        );

        let header_only_request = Request::builder()
            .uri("/path")
            .header(header::HOST, "Example.COM:8080")
            .body(Body::empty())
            .expect("request with host header");
        assert_eq!(
            request_host(&header_only_request).as_deref(),
            Some("example.com")
        );
    }
}
