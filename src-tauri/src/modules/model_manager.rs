use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use chrono::Utc;
use futures_util::StreamExt;
use reqwest::{redirect::Policy, Client, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use url::{Host, Url};

use crate::error::{AuraError, AuraResult};

const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const DEFAULT_PROBE_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_DNS_RESOLUTION_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_STREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_FIRST_TOKEN_TIMEOUT: Duration = Duration::from_secs(45);
const DEFAULT_CHUNK_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LINE_BYTES: usize = 1024 * 1024; // 1 MiB safety cap per NDJSON line
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024; // 8 MiB safety cap per streamed reply
const MAX_TAGS_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_VERSION_BODY_BYTES: usize = 64 * 1024;
const MAX_PS_BODY_BYTES: usize = 1024 * 1024;
const MAX_HTTP_ERROR_BODY_BYTES: usize = 8 * 1024;
const MAX_HTTP_ERROR_MESSAGE_CHARS: usize = 240;
const MAX_CHAT_MESSAGES: usize = 128;
const MAX_MESSAGE_CONTENT_BYTES: usize = 1024 * 1024;
const MAX_CHAT_REQUEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_MODEL_NAME_BYTES: usize = 256;
// Cap KV-cache growth for the project's general Windows 11 target.
const MAX_NUM_CTX: u32 = 8_192;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaModel {
    pub name: String,
    pub size_bytes: Option<u64>,
    pub parameter_size: Option<String>,
    pub quantization_level: Option<String>,
    pub modified_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningOllamaModel {
    pub name: String,
    pub size_bytes: Option<u64>,
    pub size_vram_bytes: Option<u64>,
    pub expires_at: Option<String>,
    pub parameter_size: Option<String>,
    pub quantization_level: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus {
    pub endpoint: String,
    pub reachable: bool,
    pub version: Option<String>,
    pub models: Vec<OllamaModel>,
    #[serde(default)]
    pub running_models: Vec<RunningOllamaModel>,
    pub error: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub struct ChatOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_ctx: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct ChatStreamRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub options: Option<ChatOptions>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStreamResult {
    pub content: String,
    pub model: String,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_duration_ns: Option<u64>,
    pub done_reason: Option<String>,
}

#[derive(Debug, Serialize)]
struct OllamaChatPayload<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<&'a ChatOptions>,
}

fn serialize_chat_request(request: &ChatStreamRequest) -> AuraResult<(String, Vec<u8>)> {
    let model = request.model.trim();
    if model.is_empty() {
        return Err(AuraError::ModelNotSelected);
    }
    if model.len() > MAX_MODEL_NAME_BYTES || model.chars().any(char::is_control) {
        return Err(AuraError::Validation(
            "Chat model name is invalid or exceeds its size limit.".into(),
        ));
    }

    if request.messages.is_empty() {
        return Err(AuraError::Validation(
            "Chat request must contain at least one message.".into(),
        ));
    }
    if request.messages.len() > MAX_CHAT_MESSAGES {
        return Err(AuraError::Validation(
            "Chat request exceeds the message-count limit.".into(),
        ));
    }

    let mut content_bytes = 0usize;
    for message in &request.messages {
        if !matches!(message.role.as_str(), "system" | "user" | "assistant") {
            return Err(AuraError::Validation(
                "Chat message role must be system, user, or assistant.".into(),
            ));
        }
        if message.content.len() > MAX_MESSAGE_CONTENT_BYTES {
            return Err(AuraError::Validation(
                "Chat message exceeds the per-message size limit.".into(),
            ));
        }
        content_bytes = content_bytes.saturating_add(message.content.len());
        if content_bytes > MAX_CHAT_REQUEST_BYTES {
            return Err(AuraError::Validation(
                "Chat request exceeds the total payload size limit.".into(),
            ));
        }
    }

    if let Some(options) = request.options.as_ref() {
        if options
            .temperature
            .is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
        {
            return Err(AuraError::Validation(
                "Chat temperature must be finite and between 0 and 2.".into(),
            ));
        }
        if options
            .top_p
            .is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value))
        {
            return Err(AuraError::Validation(
                "Chat top_p must be finite and between 0 and 1.".into(),
            ));
        }
        if options
            .num_ctx
            .is_some_and(|value| value == 0 || value > MAX_NUM_CTX)
        {
            return Err(AuraError::Validation(format!(
                "Chat num_ctx must be between 1 and {MAX_NUM_CTX}."
            )));
        }
    }

    let payload = OllamaChatPayload {
        model,
        messages: &request.messages,
        stream: true,
        options: request.options.as_ref(),
    };
    let payload_bytes = serde_json::to_vec(&payload)?;
    if payload_bytes.len() > MAX_CHAT_REQUEST_BYTES {
        return Err(AuraError::Validation(
            "Chat request exceeds the total payload size limit.".into(),
        ));
    }

    Ok((model.to_string(), payload_bytes))
}

#[derive(Debug, Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<RawTagModel>,
}

#[derive(Debug, Deserialize)]
struct RawTagModel {
    name: String,
    size: Option<u64>,
    modified_at: Option<String>,
    details: Option<RawModelDetails>,
}

#[derive(Debug, Deserialize)]
struct PsResponse {
    #[serde(default)]
    models: Vec<RawPsModel>,
}

#[derive(Debug, Deserialize)]
struct RawPsModel {
    name: String,
    size: Option<u64>,
    size_vram: Option<u64>,
    expires_at: Option<String>,
    details: Option<RawModelDetails>,
}

#[derive(Debug, Deserialize)]
struct RawModelDetails {
    parameter_size: Option<String>,
    quantization_level: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StreamLine {
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    message: Option<StreamMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    done_reason: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    prompt_eval_count: Option<u64>,
    #[serde(default)]
    eval_count: Option<u64>,
    #[serde(default)]
    total_duration: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct StreamMessage {
    #[serde(default)]
    content: String,
}

struct StreamAccumulator {
    content: String,
    model: String,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_duration_ns: Option<u64>,
    done_reason: Option<String>,
    done: bool,
    saw_first_token: bool,
}

impl StreamAccumulator {
    fn new(model: &str) -> Self {
        Self {
            content: String::new(),
            model: model.to_string(),
            prompt_tokens: None,
            completion_tokens: None,
            total_duration_ns: None,
            done_reason: None,
            done: false,
            saw_first_token: false,
        }
    }
}

fn process_ndjson_line<F>(
    line: &[u8],
    state: &mut StreamAccumulator,
    on_delta: &mut F,
) -> AuraResult<()>
where
    F: FnMut(&str),
{
    let line = std::str::from_utf8(line).map_err(|_| {
        AuraError::OllamaUnavailable("Ollama stream contained invalid UTF-8.".into())
    })?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    let parsed = serde_json::from_str::<StreamLine>(trimmed).map_err(|_| {
        AuraError::OllamaUnavailable("Ollama stream contained invalid NDJSON.".into())
    })?;
    if let Some(error) = parsed.error {
        return Err(AuraError::OllamaUnavailable(format!(
            "Ollama error: {}",
            sanitized_error_message(error.as_bytes())
        )));
    }
    if let Some(model) = parsed.model {
        if !model.is_empty() {
            state.model = model;
        }
    }
    if let Some(message) = parsed.message {
        if !message.content.is_empty() {
            state.saw_first_token = true;
            if state.content.len() + message.content.len() > MAX_RESPONSE_BYTES {
                return Err(AuraError::OllamaUnavailable(
                    "Streamed response exceeded 8 MiB safety limit.".into(),
                ));
            }
            state.content.push_str(&message.content);
            on_delta(&message.content);
        }
    }
    if parsed.done {
        state.done = true;
        state.prompt_tokens = parsed.prompt_eval_count;
        state.completion_tokens = parsed.eval_count;
        state.total_duration_ns = parsed.total_duration;
        state.done_reason = parsed.done_reason;
    }

    Ok(())
}

async fn resolve_addresses_with_timeout<F>(
    resolution: F,
    timeout: Duration,
) -> AuraResult<Vec<SocketAddr>>
where
    F: std::future::Future<Output = std::io::Result<Vec<SocketAddr>>>,
{
    match tokio::time::timeout(timeout, resolution).await {
        Ok(Ok(addrs)) => Ok(addrs),
        Ok(Err(_)) => Err(AuraError::OllamaUnavailable(
            "Failed to resolve the local Ollama endpoint.".into(),
        )),
        Err(_) => Err(AuraError::Timeout(
            "Timed out resolving the local Ollama endpoint.".into(),
        )),
    }
}

pub struct ModelManager {
    probe_timeout: Duration,
    probe_connect_timeout: Duration,
    stream_connect_timeout: Duration,
    first_token_timeout: Duration,
    chunk_idle_timeout: Duration,
}

impl Default for ModelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelManager {
    pub fn new() -> Self {
        Self::with_timeouts(
            DEFAULT_PROBE_TIMEOUT,
            DEFAULT_PROBE_CONNECT_TIMEOUT,
            DEFAULT_STREAM_CONNECT_TIMEOUT,
            DEFAULT_FIRST_TOKEN_TIMEOUT,
            DEFAULT_CHUNK_IDLE_TIMEOUT,
        )
    }

    pub fn with_timeouts(
        probe_timeout: Duration,
        probe_connect_timeout: Duration,
        stream_connect_timeout: Duration,
        first_token_timeout: Duration,
        chunk_idle_timeout: Duration,
    ) -> Self {
        Self {
            probe_timeout,
            probe_connect_timeout,
            stream_connect_timeout,
            first_token_timeout,
            chunk_idle_timeout,
        }
    }

    fn client_for_endpoint(
        url: &Url,
        addrs: &[SocketAddr],
        timeout: Option<Duration>,
        connect_timeout: Duration,
    ) -> AuraResult<Client> {
        let host = url.host_str().ok_or_else(|| {
            AuraError::Validation("Ollama endpoint is missing a valid host.".into())
        })?;
        let mut builder = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .connect_timeout(connect_timeout)
            .resolve_to_addrs(host, addrs);
        if let Some(timeout) = timeout {
            builder = builder.timeout(timeout);
        }
        builder.build().map_err(|_| {
            AuraError::OllamaUnavailable("Failed to initialize local HTTP client.".into())
        })
    }

    /// Strict loopback-only URL syntax & host allow-list validation.
    /// Rejects non-HTTP schemes, userinfo, queries, fragments, non-root paths,
    /// and any host other than exact `localhost`, loopback IPv4 (`127.0.0.0/8`),
    /// or loopback IPv6 (`::1`).
    pub fn validate_local_endpoint(endpoint: &str) -> AuraResult<String> {
        let parsed = Self::parse_local_url(endpoint)?;
        Ok(Self::format_origin(&parsed))
    }

    fn parse_local_url(endpoint: &str) -> AuraResult<Url> {
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            return Err(AuraError::Validation(
                "Ollama endpoint cannot be empty.".into(),
            ));
        }

        let url = Url::parse(trimmed)
            .map_err(|_| AuraError::Validation("Invalid Ollama endpoint URL.".into()))?;

        if url.scheme() != "http" {
            return Err(AuraError::Validation(
                "Only local http:// Ollama endpoints are permitted.".into(),
            ));
        }

        if !url.username().is_empty() || url.password().is_some() {
            return Err(AuraError::Validation(
                "Ollama endpoint must not contain URL credentials/userinfo.".into(),
            ));
        }

        if url.query().is_some() || url.fragment().is_some() {
            return Err(AuraError::Validation(
                "Ollama endpoint must not contain query parameters or fragments.".into(),
            ));
        }

        if url.path() != "/" && !url.path().is_empty() {
            return Err(AuraError::Validation(
                "Ollama endpoint must be a root origin without a sub-path.".into(),
            ));
        }

        let host = url.host().ok_or_else(|| {
            AuraError::Validation("Ollama endpoint is missing a valid host.".into())
        })?;

        let allowed = match host {
            Host::Domain(domain) => domain.eq_ignore_ascii_case("localhost"),
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
        };

        if !allowed {
            return Err(AuraError::Validation(
                "Only local loopback Ollama endpoints (http://127.0.0.1, http://localhost, or http://[::1]) are permitted."
                    .into(),
            ));
        }

        Ok(url)
    }

    fn format_origin(url: &Url) -> String {
        let host = url.host_str().unwrap_or("127.0.0.1");
        match url.port() {
            Some(port) => format!("http://{host}:{port}"),
            None => format!("http://{host}"),
        }
    }

    fn verify_resolved_ips(addrs: &[IpAddr]) -> AuraResult<()> {
        if addrs.is_empty() {
            return Err(AuraError::Validation(
                "Could not resolve the local Ollama endpoint.".into(),
            ));
        }

        for ip in addrs {
            if !ip.is_loopback() {
                return Err(AuraError::Validation(
                    "The local Ollama endpoint resolved to a non-loopback address; connection blocked."
                        .into(),
                ));
            }
        }

        Ok(())
    }

    /// Parse, validate host allow-list, and verify every resolved IP address is loopback.
    pub async fn validate_and_resolve_local_endpoint(
        endpoint: &str,
    ) -> AuraResult<(Url, Vec<SocketAddr>)> {
        let url = Self::parse_local_url(endpoint)?;
        let port = url.port_or_known_default().unwrap_or(80);

        let resolved: Vec<SocketAddr> = match url.host() {
            Some(Host::Ipv4(ip)) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
            Some(Host::Ipv6(ip)) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
            Some(Host::Domain(domain)) => {
                let lookup = async {
                    tokio::net::lookup_host((domain, port))
                        .await
                        .map(|addrs| addrs.collect())
                };
                resolve_addresses_with_timeout(lookup, DEFAULT_DNS_RESOLUTION_TIMEOUT).await?
            }
            None => {
                return Err(AuraError::Validation(
                    "Ollama endpoint is missing a valid host.".into(),
                ));
            }
        };

        let ips: Vec<IpAddr> = resolved.iter().map(SocketAddr::ip).collect();
        Self::verify_resolved_ips(&ips)?;

        Ok((url, resolved))
    }

    pub async fn check_status(&self, endpoint: &str) -> OllamaStatus {
        let checked_at = Utc::now().to_rfc3339();
        let deadline = tokio::time::Instant::now() + self.probe_timeout;
        let resolution = Self::validate_and_resolve_local_endpoint(endpoint);
        self.check_status_with_deadline(endpoint, checked_at, deadline, resolution)
            .await
    }

    async fn check_status_with_deadline<F>(
        &self,
        endpoint: &str,
        checked_at: String,
        deadline: tokio::time::Instant,
        resolution: F,
    ) -> OllamaStatus
    where
        F: std::future::Future<Output = AuraResult<(Url, Vec<SocketAddr>)>>,
    {
        let safe_endpoint =
            Self::validate_local_endpoint(endpoint).unwrap_or_else(|_| "Local Ollama".to_string());
        match tokio::time::timeout_at(
            deadline,
            self.check_status_until_deadline(checked_at.clone(), resolution),
        )
        .await
        {
            Ok(status) => status,
            Err(_) => OllamaStatus {
                endpoint: safe_endpoint,
                reachable: false,
                version: None,
                models: Vec::new(),
                running_models: Vec::new(),
                error: Some("Local Ollama status check timed out.".into()),
                checked_at,
            },
        }
    }

    async fn check_status_until_deadline(
        &self,
        checked_at: String,
        resolution: impl std::future::Future<Output = AuraResult<(Url, Vec<SocketAddr>)>>,
    ) -> OllamaStatus {
        let (parsed_url, addrs) = match resolution.await {
            Ok(res) => res,
            Err(err) => {
                return OllamaStatus {
                    endpoint: "Local Ollama".into(),
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    running_models: Vec::new(),
                    error: Some(err.to_string()),
                    checked_at,
                };
            }
        };
        let normalized = Self::format_origin(&parsed_url);
        let client = match Self::client_for_endpoint(
            &parsed_url,
            &addrs,
            Some(self.probe_timeout),
            self.probe_connect_timeout,
        ) {
            Ok(client) => client,
            Err(err) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    running_models: Vec::new(),
                    error: Some(err.to_string()),
                    checked_at,
                };
            }
        };

        let tags_url = format!("{normalized}/api/tags");
        let tags_resp = match client.get(&tags_url).send().await {
            Ok(resp) => resp,
            Err(_) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    running_models: Vec::new(),
                    error: Some(
                        "Ollama is not reachable at the configured local endpoint. Install or start Ollama locally — no cloud fallback is used."
                            .into(),
                    ),
                    checked_at,
                };
            }
        };

        if tags_resp.status().is_redirection() {
            return OllamaStatus {
                endpoint: normalized,
                reachable: false,
                version: None,
                models: Vec::new(),
                running_models: Vec::new(),
                error: Some(format!(
                    "Ollama endpoint returned HTTP redirect ({}); redirects are blocked for security.",
                    tags_resp.status().as_u16()
                )),
                checked_at,
            };
        }

        if !tags_resp.status().is_success() {
            return OllamaStatus {
                endpoint: normalized,
                reachable: false,
                version: None,
                models: Vec::new(),
                running_models: Vec::new(),
                error: Some(format!(
                    "Ollama returned HTTP {}.",
                    tags_resp.status().as_u16()
                )),
                checked_at,
            };
        }

        let tags_body = match read_response_body(
            tags_resp,
            MAX_TAGS_BODY_BYTES,
            self.probe_timeout,
            None,
        )
        .await
        {
            Ok(body) => body,
            Err(err) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    running_models: Vec::new(),
                    error: Some(err.to_string()),
                    checked_at,
                };
            }
        };
        let models = match serde_json::from_slice::<TagsResponse>(&tags_body) {
            Ok(parsed) => parsed
                .models
                .into_iter()
                .map(|m| OllamaModel {
                    name: m.name,
                    size_bytes: m.size,
                    parameter_size: m.details.as_ref().and_then(|d| d.parameter_size.clone()),
                    quantization_level: m
                        .details
                        .as_ref()
                        .and_then(|d| d.quantization_level.clone()),
                    modified_at: m.modified_at,
                })
                .collect(),
            Err(_) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: true,
                    version: None,
                    models: Vec::new(),
                    running_models: Vec::new(),
                    error: Some("Failed to parse the Ollama model list.".into()),
                    checked_at,
                };
            }
        };

        let version_url = format!("{normalized}/api/version");
        let version = match client.get(&version_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                match read_response_body(resp, MAX_VERSION_BODY_BYTES, self.probe_timeout, None)
                    .await
                {
                    Ok(body) => serde_json::from_slice::<VersionResponse>(&body)
                        .ok()
                        .and_then(|v| v.version),
                    Err(_) => None,
                }
            }
            _ => None,
        };

        let running_models = self
            .fetch_running_models_from_origin(&client, &normalized)
            .await
            .unwrap_or_default();

        OllamaStatus {
            endpoint: normalized,
            reachable: true,
            version,
            models,
            running_models,
            error: None,
            checked_at,
        }
    }

    pub async fn list_running_models(&self, endpoint: &str) -> AuraResult<Vec<RunningOllamaModel>> {
        let (parsed_url, addrs) = Self::validate_and_resolve_local_endpoint(endpoint).await?;
        let normalized = Self::format_origin(&parsed_url);
        let client = Self::client_for_endpoint(
            &parsed_url,
            &addrs,
            Some(self.probe_timeout),
            self.probe_connect_timeout,
        )?;
        self.fetch_running_models_from_origin(&client, &normalized)
            .await
    }

    async fn fetch_running_models_from_origin(
        &self,
        client: &Client,
        normalized: &str,
    ) -> AuraResult<Vec<RunningOllamaModel>> {
        let ps_url = format!("{normalized}/api/ps");
        let resp = client.get(&ps_url).send().await.map_err(|_| {
            AuraError::OllamaUnavailable("Failed to query local Ollama running models.".into())
        })?;

        if resp.status().is_redirection() {
            return Err(AuraError::Validation(format!(
                "Ollama /api/ps returned HTTP redirect ({}); redirects are blocked.",
                resp.status().as_u16()
            )));
        }

        if !resp.status().is_success() {
            return Err(AuraError::OllamaUnavailable(format!(
                "Ollama /api/ps returned HTTP {}.",
                resp.status().as_u16()
            )));
        }

        let body = read_response_body(resp, MAX_PS_BODY_BYTES, self.probe_timeout, None).await?;
        let parsed = serde_json::from_slice::<PsResponse>(&body)
            .map_err(|_| AuraError::OllamaUnavailable("Invalid /api/ps response.".into()))?;

        Ok(parsed
            .models
            .into_iter()
            .map(|m| RunningOllamaModel {
                name: m.name,
                size_bytes: m.size,
                size_vram_bytes: m.size_vram,
                expires_at: m.expires_at,
                parameter_size: m.details.as_ref().and_then(|d| d.parameter_size.clone()),
                quantization_level: m
                    .details
                    .as_ref()
                    .and_then(|d| d.quantization_level.clone()),
            })
            .collect())
    }

    /// Streams NDJSON deltas from local Ollama `POST /api/chat`.
    /// This method never executes tools or bypasses the Rust permission engine;
    /// it strictly yields model text deltas and verified completion metadata.
    pub async fn stream_chat<F>(
        &self,
        endpoint: &str,
        request: &ChatStreamRequest,
        cancel_rx: &mut watch::Receiver<bool>,
        mut on_delta: F,
    ) -> AuraResult<ChatStreamResult>
    where
        F: FnMut(&str),
    {
        let (model, payload_bytes) = serialize_chat_request(request)?;
        if *cancel_rx.borrow() {
            return Err(AuraError::Cancelled);
        }

        let (parsed_url, addrs) = Self::validate_and_resolve_local_endpoint(endpoint).await?;
        let normalized = Self::format_origin(&parsed_url);
        let chat_url = format!("{normalized}/api/chat");
        // Streaming requests omit a total request timeout; first-token and idle timeouts
        // are enforced explicitly while sending and reading the response.
        let client =
            Self::client_for_endpoint(&parsed_url, &addrs, None, self.stream_connect_timeout)?;
        let first_token_deadline = tokio::time::Instant::now() + self.first_token_timeout;
        let send_fut = client
            .post(&chat_url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload_bytes)
            .send();
        let response = tokio::select! {
            _ = wait_cancelled(cancel_rx) => return Err(AuraError::Cancelled),
            res = tokio::time::timeout_at(first_token_deadline, send_fut) => {
                match res {
                    Ok(Ok(resp)) => resp,
                    Ok(Err(_)) => {
                        return Err(AuraError::OllamaUnavailable(
                            "Failed to connect to local Ollama.".into(),
                        ));
                    }
                    Err(_) => {
                        return Err(AuraError::Timeout(format!(
                            "Timed out waiting for Ollama response headers ({:?}).",
                            self.first_token_timeout
                        )));
                    }
                }
            }
        };

        let status = response.status();
        if status.is_redirection() {
            return Err(AuraError::Validation(format!(
                "Ollama /api/chat returned HTTP redirect ({}); redirects are blocked.",
                status.as_u16()
            )));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(AuraError::NotFound(format!(
                "Model '{model}' or /api/chat endpoint not found on local Ollama."
            )));
        }
        if !status.is_success() {
            let body = read_response_body(
                response,
                MAX_HTTP_ERROR_BODY_BYTES,
                self.chunk_idle_timeout,
                Some(cancel_rx),
            )
            .await?;
            let snippet = sanitized_error_message(&body);
            return Err(AuraError::OllamaUnavailable(format!(
                "Ollama /api/chat returned HTTP {}: {}",
                status.as_u16(),
                snippet.trim()
            )));
        }

        let mut byte_stream = response.bytes_stream();
        let mut line_buf: Vec<u8> = Vec::new();
        let mut stream_state = StreamAccumulator::new(&model);
        let mut received_bytes = 0usize;

        loop {
            let next_item = tokio::select! {
                _ = wait_cancelled(cancel_rx) => return Err(AuraError::Cancelled),
                res = async {
                    if stream_state.saw_first_token {
                        tokio::time::timeout(self.chunk_idle_timeout, byte_stream.next()).await
                    } else {
                        tokio::time::timeout_at(first_token_deadline, byte_stream.next()).await
                    }
                } => {
                    match res {
                        Ok(item) => item,
                        Err(_) => {
                            return Err(AuraError::Timeout(if stream_state.saw_first_token {
                                format!("Ollama stream stalled for {:?}.", self.chunk_idle_timeout)
                            } else {
                                "Timed out waiting for the first Ollama response token.".into()
                            }));
                        }
                    }
                }
            };

            match next_item {
                Some(Ok(bytes)) => {
                    if bytes.len() > MAX_RESPONSE_BYTES.saturating_sub(received_bytes) {
                        return Err(AuraError::OllamaUnavailable(
                            "Ollama stream exceeded the 8 MiB response limit.".into(),
                        ));
                    }
                    received_bytes += bytes.len();

                    for byte in bytes {
                        if byte == b'\n' {
                            process_ndjson_line(&line_buf, &mut stream_state, &mut on_delta)?;
                            line_buf.clear();
                            if stream_state.done {
                                break;
                            }
                        } else {
                            if line_buf.len() >= MAX_LINE_BYTES {
                                return Err(AuraError::OllamaUnavailable(
                                    "Ollama NDJSON line exceeded 1 MiB safety limit.".into(),
                                ));
                            }
                            line_buf.push(byte);
                        }
                    }

                    if stream_state.done {
                        break;
                    }
                }
                Some(Err(_)) => {
                    return Err(AuraError::OllamaUnavailable(
                        "Failed to read the local Ollama response.".into(),
                    ));
                }
                None => {
                    // Process a final trailing NDJSON line if server closed without trailing '\n'.
                    if !line_buf.is_empty() {
                        process_ndjson_line(&line_buf, &mut stream_state, &mut on_delta)?;
                        line_buf.clear();
                    }
                    break;
                }
            }
        }

        if !stream_state.done {
            return Err(AuraError::OllamaUnavailable(
                "Ollama stream terminated unexpectedly before sending done=true.".into(),
            ));
        }

        Ok(ChatStreamResult {
            content: stream_state.content,
            model: stream_state.model,
            prompt_tokens: stream_state.prompt_tokens,
            completion_tokens: stream_state.completion_tokens,
            total_duration_ns: stream_state.total_duration_ns,
            done_reason: stream_state.done_reason,
        })
    }
}

async fn read_response_body(
    mut response: reqwest::Response,
    limit: usize,
    idle_timeout: Duration,
    mut cancel_rx: Option<&mut watch::Receiver<bool>>,
) -> AuraResult<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|content_length| content_length > limit as u64)
    {
        return Err(AuraError::OllamaUnavailable(
            "Ollama response body exceeded its size limit.".into(),
        ));
    }

    let mut body = Vec::new();
    loop {
        let chunk_result = if let Some(receiver) = cancel_rx.as_deref_mut() {
            tokio::select! {
                _ = wait_cancelled(receiver) => return Err(AuraError::Cancelled),
                result = tokio::time::timeout(idle_timeout, response.chunk()) => result,
            }
        } else {
            tokio::time::timeout(idle_timeout, response.chunk()).await
        };

        let chunk = match chunk_result {
            Ok(Ok(Some(chunk))) => chunk,
            Ok(Ok(None)) => return Ok(body),
            Ok(Err(_)) => {
                return Err(AuraError::OllamaUnavailable(
                    "Failed to read the local Ollama response body.".into(),
                ));
            }
            Err(_) => {
                return Err(AuraError::Timeout(
                    "Timed out while reading Ollama response body.".into(),
                ));
            }
        };

        if chunk.len() > limit.saturating_sub(body.len()) {
            return Err(AuraError::OllamaUnavailable(
                "Ollama response body exceeded its size limit.".into(),
            ));
        }
        body.extend_from_slice(&chunk);
    }
}

fn sanitized_error_message(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let sanitized = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>();
    sanitized
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_HTTP_ERROR_MESSAGE_CHARS)
        .collect()
}

async fn wait_cancelled(cancel_rx: &mut watch::Receiver<bool>) {
    while !*cancel_rx.borrow() {
        if cancel_rx.changed().await.is_err() {
            // Sender dropped: wait indefinitely instead of spuriously cancelling.
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server<F, Fut>(handler: F) -> String
    where
        F: FnOnce(tokio::net::TcpStream) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock loopback listener");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                handler(stream).await;
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
        let mut buf = vec![0u8; 4096];
        let mut collected = Vec::new();
        loop {
            let n = stream.read(&mut buf).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            collected.extend_from_slice(&buf[..n]);
            if collected.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        String::from_utf8_lossy(&collected).to_string()
    }

    async fn write_sized_response(stream: &mut tokio::net::TcpStream, status: &str, size: usize) {
        let response =
            format!("HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
        let _ = stream.write_all(response.as_bytes()).await;
    }

    fn valid_chat_request() -> ChatStreamRequest {
        ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        }
    }

    async fn assert_chat_request_rejected(request: ChatStreamRequest) {
        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let err = mm
            .stream_chat("http://127.0.0.1:1", &request, &mut rx, |_| {})
            .await
            .expect_err("invalid chat request must be rejected before HTTP");
        assert_eq!(err.code(), "VALIDATION_ERROR");
    }

    #[test]
    fn accepts_loopback_endpoints() {
        assert_eq!(
            ModelManager::validate_local_endpoint("http://127.0.0.1:11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            ModelManager::validate_local_endpoint("http://localhost:11434/").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            ModelManager::validate_local_endpoint("http://[::1]:11434").unwrap(),
            "http://[::1]:11434"
        );
    }

    #[tokio::test]
    async fn resolves_localhost_to_only_loopback_socket_addresses() {
        let (url, addrs) =
            ModelManager::validate_and_resolve_local_endpoint("http://localhost:11434")
                .await
                .expect("localhost should resolve");
        assert_eq!(url.host_str(), Some("localhost"));
        assert!(!addrs.is_empty());
        assert!(addrs.iter().all(|addr| addr.ip().is_loopback()));
        assert!(addrs.iter().all(|addr| addr.port() == 11434));
    }

    #[tokio::test]
    async fn local_dns_resolution_timeout_is_enforced() {
        let pending_resolution = std::future::pending::<std::io::Result<Vec<SocketAddr>>>();
        let err = resolve_addresses_with_timeout(pending_resolution, Duration::from_millis(5))
            .await
            .expect_err("pending resolution must time out");
        assert_eq!(err.code(), "TIMEOUT");
        assert_eq!(
            err.to_string(),
            "Operation timed out: Timed out resolving the local Ollama endpoint."
        );
    }

    #[tokio::test]
    async fn check_status_deadline_includes_endpoint_resolution() {
        let mm = ModelManager::new();
        let resolution = std::future::pending::<AuraResult<(Url, Vec<SocketAddr>)>>();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(5);
        let status = mm
            .check_status_with_deadline(
                "http://localhost:11434",
                Utc::now().to_rfc3339(),
                deadline,
                resolution,
            )
            .await;

        assert!(!status.reachable);
        assert_eq!(status.endpoint, "http://localhost:11434");
        assert_eq!(
            status.error.as_deref(),
            Some("Local Ollama status check timed out.")
        );
    }

    #[test]
    fn rejects_remote_and_smuggled_endpoints() {
        let bad = [
            "",
            "https://api.openai.com",
            "https://127.0.0.1:11434",
            "http://192.168.1.5:11434",
            "http://0.0.0.0:11434",
            "http://127.0.0.1.evil.com:11434",
            "http://localhost.evil.com:11434",
            "http://localhost@evil.com:11434",
            "http://user:pass@127.0.0.1:11434",
            "http://127.0.0.1:11434?redirect=http://evil.com",
            "http://127.0.0.1:11434#frag",
            "http://127.0.0.1:11434/api/chat",
        ];

        for candidate in bad {
            assert!(
                ModelManager::validate_local_endpoint(candidate).is_err(),
                "expected rejection for '{candidate}'"
            );
        }
    }

    #[tokio::test]
    async fn endpoint_validation_diagnostics_do_not_echo_user_input() {
        let endpoint = "http://alice:secret@example.com/path?token=private";
        let error = ModelManager::validate_local_endpoint(endpoint)
            .expect_err("credentials and remote endpoint must be rejected")
            .to_string();
        assert!(!error.contains(endpoint));
        assert!(!error.contains("alice"));
        assert!(!error.contains("secret"));
        assert!(!error.contains("private"));

        let status = ModelManager::new().check_status(endpoint).await;
        assert_eq!(status.endpoint, "Local Ollama");
        let status_error = status
            .error
            .expect("invalid endpoint should report an error");
        assert!(!status_error.contains(endpoint));
        assert!(!status_error.contains("secret"));
        assert!(!status_error.contains("private"));
    }

    #[test]
    fn rejects_non_loopback_resolved_ips() {
        assert!(ModelManager::verify_resolved_ips(&[IpAddr::V4(Ipv4Addr::LOCALHOST)]).is_ok());

        assert!(ModelManager::verify_resolved_ips(&[
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
        ])
        .is_err());

        assert!(ModelManager::verify_resolved_ips(&[]).is_err());
    }

    #[tokio::test]
    async fn client_pins_localhost_to_the_validated_address_and_preserves_host() {
        let listener = TcpListener::bind("127.0.0.2:0")
            .await
            .expect("bind pinned loopback address");
        let port = listener.local_addr().expect("local addr").port();
        let endpoint = format!("http://localhost:{port}");
        let parsed_url = ModelManager::parse_local_url(&endpoint).expect("parse localhost URL");
        let pinned_addr = SocketAddr::from(([127, 0, 0, 2], port));

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept pinned request");
            let request = read_http_request(&mut stream).await;
            let body = "{}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("write mock response");
            request
        });

        let client = ModelManager::client_for_endpoint(
            &parsed_url,
            &[pinned_addr],
            Some(Duration::from_secs(2)),
            Duration::from_secs(1),
        )
        .expect("build pinned client");
        let response = client
            .get(format!("{endpoint}/api/tags"))
            .send()
            .await
            .expect("request should use pinned address");
        assert!(response.status().is_success());
        let request = server.await.expect("mock server task");
        assert!(request
            .lines()
            .any(|line| { line.eq_ignore_ascii_case(&format!("host: localhost:{port}")) }));
    }

    #[tokio::test]
    async fn check_status_reads_tags_version_and_ps() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().unwrap().port();
        let endpoint = format!("http://127.0.0.1:{port}");

        tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let req = read_http_request(&mut stream).await;
                let body = if req.starts_with("GET /api/tags ") {
                    r#"{"models":[{"name":"qwen3:4b","size":2500000000,"details":{"parameter_size":"4B","quantization_level":"Q4_K_M"}}]}"#
                } else if req.starts_with("GET /api/version ") {
                    r#"{"version":"0.6.5"}"#
                } else if req.starts_with("GET /api/ps ") {
                    r#"{"models":[{"name":"qwen3:4b","size":2500000000,"size_vram":2400000000,"expires_at":"2027-01-01T01:00:00Z"}]}"#
                } else {
                    r#"{}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let mm = ModelManager::new();
        let status = mm.check_status(&endpoint).await;
        assert!(status.reachable);
        assert_eq!(status.version.as_deref(), Some("0.6.5"));
        assert_eq!(status.models.len(), 1);
        assert_eq!(status.models[0].name, "qwen3:4b");
        assert_eq!(status.running_models.len(), 1);
        assert_eq!(
            status.running_models[0].size_vram_bytes,
            Some(2_400_000_000)
        );
    }

    #[tokio::test]
    async fn check_status_enforces_one_total_probe_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        let endpoint = format!("http://127.0.0.1:{port}");
        tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let request = read_http_request(&mut stream).await;
                tokio::time::sleep(Duration::from_millis(70)).await;
                let body = if request.starts_with("GET /api/tags ") {
                    r#"{"models":[]}"#
                } else if request.starts_with("GET /api/version ") {
                    r#"{"version":"0.6.5"}"#
                } else {
                    r#"{"models":[]}"#
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });

        let mm = ModelManager::with_timeouts(
            Duration::from_millis(190),
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
        );
        let status = mm.check_status(&endpoint).await;
        assert!(!status.reachable);
        assert!(status
            .error
            .as_deref()
            .is_some_and(|error| error.contains("timed out")));
    }

    #[tokio::test]
    async fn check_status_blocks_redirects() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let resp = "HTTP/1.1 302 Found\r\nLocation: http://example.com\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let status = mm.check_status(&endpoint).await;
        assert!(!status.reachable);
        assert!(status
            .error
            .as_deref()
            .is_some_and(|e| e.to_lowercase().contains("redirect")));
    }

    #[tokio::test]
    async fn transport_diagnostics_do_not_expose_urls_or_raw_errors() {
        let endpoint = "http://127.0.0.1:0";
        let status = ModelManager::new().check_status(endpoint).await;
        let status_error = status.error.expect("connection failure should be reported");
        assert!(!status_error.contains(endpoint));
        assert!(!status_error.contains("127.0.0.1"));
        assert!(!status_error.to_lowercase().contains("refused"));

        let (_tx, mut rx) = watch::channel(false);
        let err = ModelManager::new()
            .stream_chat(endpoint, &valid_chat_request(), &mut rx, |_| {})
            .await
            .expect_err("connection failure should fail");
        let diagnostic = err.to_string();
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert!(!diagnostic.contains(endpoint));
        assert!(!diagnostic.contains("127.0.0.1"));
        assert!(!diagnostic.to_lowercase().contains("refused"));
    }

    #[tokio::test]
    async fn check_status_rejects_oversized_tags_body() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            write_sized_response(&mut stream, "200 OK", MAX_TAGS_BODY_BYTES + 1).await;
        })
        .await;

        let status = ModelManager::new().check_status(&endpoint).await;
        assert!(!status.reachable);
        assert!(status
            .error
            .as_deref()
            .is_some_and(|message| message.contains("size limit")));
    }

    #[tokio::test]
    async fn check_status_rejects_oversized_version_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("local addr").port();
        let endpoint = format!("http://127.0.0.1:{port}");
        tokio::spawn(async move {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let request = read_http_request(&mut stream).await;
                if request.starts_with("GET /api/tags ") {
                    let body = r#"{"models":[]}"#;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                } else if request.starts_with("GET /api/version ") {
                    write_sized_response(&mut stream, "200 OK", MAX_VERSION_BODY_BYTES + 1).await;
                } else {
                    let body = r#"{"models":[]}"#;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                }
            }
        });

        let status = ModelManager::new().check_status(&endpoint).await;
        assert!(status.reachable);
        assert_eq!(status.version, None);
    }

    #[tokio::test]
    async fn list_running_models_rejects_oversized_ps_body() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            write_sized_response(&mut stream, "200 OK", MAX_PS_BODY_BYTES + 1).await;
        })
        .await;

        let err = ModelManager::new()
            .list_running_models(&endpoint)
            .await
            .expect_err("oversized /api/ps body must fail");
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert!(err.to_string().contains("size limit"));
    }

    #[tokio::test]
    async fn stream_chat_emits_deltas_including_split_utf8_and_metrics() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(headers.as_bytes()).await;

            // Split a multi-byte UTF-8 character across TCP writes to verify safe buffering.
            let line1 = "{\"model\":\"qwen3:4b\",\"message\":{\"content\":\"Hel\"},\"done\":false}\n";
            let line2 = "{\"model\":\"qwen3:4b\",\"message\":{\"content\":\"lo \u{2705}\"},\"done\":false}\n";
            let line3 = "{\"model\":\"qwen3:4b\",\"message\":{\"content\":\"\"},\"done\":true,\"done_reason\":\"stop\",\"prompt_eval_count\":12,\"eval_count\":5,\"total_duration\":123456}\n";

            let _ = stream.write_all(line1.as_bytes()).await;
            let bytes = line2.as_bytes();
            let split_at = bytes.len() - 12;
            let _ = stream.write_all(&bytes[..split_at]).await;
            tokio::time::sleep(Duration::from_millis(15)).await;
            let _ = stream.write_all(&bytes[split_at..]).await;
            let _ = stream.write_all(line3.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Hi".into(),
            }],
            options: None,
        };

        let mut deltas = Vec::new();
        let result = mm
            .stream_chat(&endpoint, &req, &mut rx, |d| deltas.push(d.to_string()))
            .await
            .expect("stream should succeed");

        assert_eq!(deltas, vec!["Hel", "lo ✅"]);
        assert_eq!(result.content, "Hel".to_string() + "lo ✅");
        assert_eq!(result.model, "qwen3:4b");
        assert_eq!(result.prompt_tokens, Some(12));
        assert_eq!(result.completion_tokens, Some(5));
        assert_eq!(result.done_reason.as_deref(), Some("stop"));
    }

    #[tokio::test]
    async fn stream_chat_handles_eof_terminated_line_like_newline_terminated_line() {
        let mut results = Vec::new();
        let mut deltas = Vec::new();
        for newline_terminated in [true, false] {
            let endpoint = spawn_mock_server(move |mut stream| async move {
                let _ = read_http_request(&mut stream).await;
                let mut body = r#"{"model":"qwen3:4b","message":{"content":"final"},"done":true,"done_reason":"stop","prompt_eval_count":3,"eval_count":1,"total_duration":77}"#.to_string();
                if newline_terminated {
                    body.push('\n');
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes()).await;
            })
            .await;

            let mut received_deltas = Vec::new();
            let (_tx, mut rx) = watch::channel(false);
            let result = ModelManager::new()
                .stream_chat(&endpoint, &valid_chat_request(), &mut rx, |delta| {
                    received_deltas.push(delta.to_string())
                })
                .await
                .expect("final NDJSON line should succeed");
            results.push(result);
            deltas.push(received_deltas);
        }

        assert_eq!(results[0].content, results[1].content);
        assert_eq!(results[0].model, results[1].model);
        assert_eq!(results[0].prompt_tokens, results[1].prompt_tokens);
        assert_eq!(results[0].completion_tokens, results[1].completion_tokens);
        assert_eq!(results[0].total_duration_ns, results[1].total_duration_ns);
        assert_eq!(results[0].done_reason, results[1].done_reason);
        assert_eq!(deltas[0], deltas[1]);
    }

    #[tokio::test]
    async fn stream_chat_validates_roles_and_request_limits_before_http() {
        for role in ["developer", "tool"] {
            let mut request = valid_chat_request();
            request.messages[0].role = role.into();
            assert_chat_request_rejected(request).await;
        }

        let mut request = valid_chat_request();
        request.messages[0].content = "x".repeat(MAX_MESSAGE_CONTENT_BYTES + 1);
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.messages = (0..=MAX_CHAT_MESSAGES)
            .map(|_| ChatMessage {
                role: "user".into(),
                content: String::new(),
            })
            .collect();
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.model = "m".repeat(MAX_MODEL_NAME_BYTES + 1);
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.messages = (0..4)
            .map(|_| ChatMessage {
                role: "user".into(),
                content: "x".repeat(MAX_MESSAGE_CONTENT_BYTES),
            })
            .collect();
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.options = Some(ChatOptions {
            temperature: Some(f32::NAN),
            num_ctx: None,
            top_p: None,
        });
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.options = Some(ChatOptions {
            temperature: None,
            num_ctx: None,
            top_p: Some(1.1),
        });
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.options = Some(ChatOptions {
            temperature: None,
            num_ctx: Some(0),
            top_p: None,
        });
        assert_chat_request_rejected(request).await;

        let mut request = valid_chat_request();
        request.options = Some(ChatOptions {
            temperature: None,
            num_ctx: Some(MAX_NUM_CTX + 1),
            top_p: None,
        });
        assert_chat_request_rejected(request).await;
    }

    #[tokio::test]
    async fn stream_chat_rejects_total_bytes_over_limit_even_with_empty_content_lines() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
            let mut body =
                br#"{"model":"qwen3:4b","message":{"content":""},"done":false}"#.to_vec();
            body.push(b'\n');
            body.resize(MAX_RESPONSE_BYTES + 1, b'\n');
            let _ = stream.write_all(headers.as_bytes()).await;
            let _ = stream.write_all(&body).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let err = mm
            .stream_chat(&endpoint, &valid_chat_request(), &mut rx, |_| {})
            .await
            .expect_err("total streamed bytes must be limited");
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert!(err.to_string().contains("8 MiB response limit"));
    }

    #[tokio::test]
    async fn stream_chat_sanitizes_oversized_ndjson_error_messages() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let error_message = format!(
                "prefix\n\t{}",
                "x".repeat(MAX_HTTP_ERROR_MESSAGE_CHARS + 100)
            );
            let mut body = serde_json::json!({ "error": error_message }).to_string();
            body.push('\n');
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let err = mm
            .stream_chat(&endpoint, &valid_chat_request(), &mut rx, |_| {})
            .await
            .expect_err("NDJSON error payload must fail");
        let diagnostic = err.to_string();
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert!(diagnostic.contains("prefix"));
        assert!(!diagnostic.contains('\n'));
        assert!(!diagnostic.contains('\t'));
        assert!(diagnostic.chars().count() <= MAX_HTTP_ERROR_MESSAGE_CHARS + 64);
    }

    #[tokio::test]
    async fn stream_chat_cancels_while_waiting_for_response_headers() {
        let (request_received_tx, request_received_rx) = tokio::sync::oneshot::channel();
        let endpoint = spawn_mock_server(move |mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let _ = request_received_tx.send(());
            tokio::time::sleep(Duration::from_secs(2)).await;
        })
        .await;

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        tokio::spawn(async move {
            let _ = request_received_rx.await;
            let _ = cancel_tx.send(true);
        });

        let err = ModelManager::new()
            .stream_chat(&endpoint, &valid_chat_request(), &mut cancel_rx, |_| {})
            .await
            .expect_err("cancellation must interrupt response-header wait");
        assert_eq!(err.code(), "CANCELLED");
    }

    #[tokio::test]
    async fn stream_chat_uses_one_deadline_for_headers_and_first_token() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            tokio::time::sleep(Duration::from_millis(90)).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            tokio::time::sleep(Duration::from_millis(90)).await;
            let line = "{\"message\":{\"content\":\"late\"},\"done\":true}\n";
            let _ = stream.write_all(line.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::with_timeouts(
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_millis(140),
            Duration::from_millis(200),
        );
        let (_tx, mut rx) = watch::channel(false);
        let err = mm
            .stream_chat(&endpoint, &valid_chat_request(), &mut rx, |_| {})
            .await
            .expect_err("headers and first token share a single deadline");
        assert_eq!(err.code(), "TIMEOUT");
    }

    #[tokio::test]
    async fn stream_chat_times_out_when_empty_lines_never_produce_a_token() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            loop {
                if stream.write_all(b"\n").await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;

        let mm = ModelManager::with_timeouts(
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_millis(100),
            Duration::from_millis(30),
        );
        let (_tx, mut rx) = watch::channel(false);
        let err = mm
            .stream_chat(&endpoint, &valid_chat_request(), &mut rx, |_| {})
            .await
            .expect_err("empty lines must not reset the first-token deadline");
        assert_eq!(err.code(), "TIMEOUT");
    }

    #[tokio::test]
    async fn stream_chat_rejects_malformed_ndjson() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{not-json}\n";
            let _ = stream.write_all(resp.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };

        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("malformed NDJSON must fail");
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert_eq!(
            err.to_string(),
            "Ollama connection error: Ollama stream contained invalid NDJSON."
        );
    }

    #[tokio::test]
    async fn stream_chat_rejects_unexpected_eof_without_done() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{\"message\":{\"content\":\"partial\"},\"done\":false}\n";
            let _ = stream.write_all(resp.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };

        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("EOF without done=true must fail");
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn stream_chat_handles_http_500_and_ollama_error_json() {
        let ep_500 = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let body = format!("internal\nboom\t{}", "x".repeat(400));
            let resp = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };

        let err = mm
            .stream_chat(&ep_500, &req, &mut rx, |_| {})
            .await
            .expect_err("HTTP 500 must fail");
        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        let diagnostic = err.to_string();
        assert!(diagnostic.contains("internal boom"));
        assert!(!diagnostic.contains('\n'));
        assert!(!diagnostic.contains('\t'));
        assert!(diagnostic.chars().count() < 400);

        let ep_err = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{\"error\":\"model out of memory\"}\n";
            let _ = stream.write_all(resp.as_bytes()).await;
        })
        .await;

        let err2 = mm
            .stream_chat(&ep_err, &req, &mut rx, |_| {})
            .await
            .expect_err("Ollama error payload must fail");
        assert_eq!(err2.code(), "OLLAMA_UNAVAILABLE");
    }

    #[tokio::test]
    async fn stream_chat_reports_missing_model_without_retry_or_download() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let response =
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
        })
        .await;
        let manager = ModelManager::new();
        let (_sender, mut cancel_rx) = watch::channel(false);

        let error = manager
            .stream_chat(&endpoint, &valid_chat_request(), &mut cancel_rx, |_| {})
            .await
            .expect_err("missing model must be reported to the caller");

        assert_eq!(error.code(), "NOT_FOUND");
        assert!(error.to_string().contains("qwen3:4b"));
        assert!(error.to_string().contains("local Ollama"));
    }

    #[tokio::test]
    async fn stream_chat_rejects_oversized_http_error_body() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let body = "x".repeat(MAX_HTTP_ERROR_BODY_BYTES + 1);
            let headers = "HTTP/1.1 500 Internal Server Error\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
            let frame = format!("{:X}\r\n{body}\r\n0\r\n\r\n", body.len());
            let _ = stream.write_all(headers.as_bytes()).await;
            let _ = stream.write_all(frame.as_bytes()).await;
        })
        .await;

        let mm = ModelManager::new();
        let (_tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };
        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("oversized HTTP error body must fail");

        assert_eq!(err.code(), "OLLAMA_UNAVAILABLE");
        assert!(err.to_string().contains("size limit"));
    }

    #[tokio::test]
    async fn stream_chat_cancels_while_reading_http_error_body() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 500 Internal Server Error\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nfirst\r\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            tokio::time::sleep(Duration::from_secs(1)).await;
        })
        .await;

        let mm = ModelManager::new();
        let (tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let _ = tx.send(true);
        });

        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("cancellation must interrupt error-body reading");
        assert_eq!(err.code(), "CANCELLED");
    }

    #[tokio::test]
    async fn stream_chat_cancels_in_flight_stream() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{\"message\":{\"content\":\"hi\"},\"done\":false}\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        })
        .await;

        let mm = ModelManager::new();
        let (tx, mut rx) = watch::channel(false);
        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Test".into(),
            }],
            options: None,
        };

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let _ = tx.send(true);
        });

        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("cancel must abort stream");
        assert_eq!(err.code(), "CANCELLED");
    }

    #[tokio::test]
    async fn stream_chat_enforces_idle_timeout_and_empty_model() {
        let endpoint = spawn_mock_server(|mut stream| async move {
            let _ = read_http_request(&mut stream).await;
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{\"message\":{\"content\":\"start\"},\"done\":false}\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        })
        .await;

        let mm = ModelManager::with_timeouts(
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_secs(2),
            Duration::from_millis(100),
        );
        let (_tx, mut rx) = watch::channel(false);

        let empty_req = ChatStreamRequest {
            model: "   ".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Hi".into(),
            }],
            options: None,
        };
        assert_eq!(
            mm.stream_chat(&endpoint, &empty_req, &mut rx, |_| {})
                .await
                .unwrap_err()
                .code(),
            "MODEL_NOT_SELECTED"
        );

        let req = ChatStreamRequest {
            model: "qwen3:4b".into(),
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "Hi".into(),
            }],
            options: None,
        };
        let err = mm
            .stream_chat(&endpoint, &req, &mut rx, |_| {})
            .await
            .expect_err("stalled stream must time out");
        assert_eq!(err.code(), "TIMEOUT");
    }
}
