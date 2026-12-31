use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::error::{AuraError, AuraResult};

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
pub struct OllamaStatus {
    pub endpoint: String,
    pub reachable: bool,
    pub version: Option<String>,
    pub models: Vec<OllamaModel>,
    pub error: Option<String>,
    pub checked_at: String,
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
struct RawModelDetails {
    parameter_size: Option<String>,
    quantization_level: Option<String>,
}

#[derive(Debug, Deserialize)]
struct VersionResponse {
    version: Option<String>,
}

pub struct ModelManager {
    client: Client,
}

impl Default for ModelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelManager {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(3))
            .connect_timeout(Duration::from_secs(2))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }

    /// Only allow loopback HTTP endpoints in Milestone 1 to guarantee local-first privacy.
    pub fn validate_local_endpoint(endpoint: &str) -> AuraResult<String> {
        let trimmed = endpoint.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(AuraError::Validation("Ollama endpoint cannot be empty.".into()));
        }

        let lower = trimmed.to_ascii_lowercase();
        let allowed_prefix = lower.starts_with("http://127.0.0.1")
            || lower.starts_with("http://localhost")
            || lower.starts_with("http://[::1]");

        if !allowed_prefix {
            return Err(AuraError::Validation(
                "Only local loopback Ollama endpoints (http://127.0.0.1 or http://localhost) are permitted."
                    .into(),
            ));
        }

        Ok(trimmed.to_string())
    }

    pub async fn check_status(&self, endpoint: &str) -> OllamaStatus {
        let checked_at = Utc::now().to_rfc3339();
        let normalized = match Self::validate_local_endpoint(endpoint) {
            Ok(url) => url,
            Err(err) => {
                return OllamaStatus {
                    endpoint: endpoint.to_string(),
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    error: Some(err.to_string()),
                    checked_at,
                };
            }
        };

        let tags_url = format!("{normalized}/api/tags");
        let tags_resp = match self.client.get(&tags_url).send().await {
            Ok(resp) => resp,
            Err(err) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: false,
                    version: None,
                    models: Vec::new(),
                    error: Some(format!(
                        "Ollama is not reachable on {endpoint} ({err}). Install or start Ollama locally — no cloud fallback is used."
                    )),
                    checked_at,
                };
            }
        };

        if !tags_resp.status().is_success() {
            return OllamaStatus {
                endpoint: normalized,
                reachable: false,
                version: None,
                models: Vec::new(),
                error: Some(format!(
                    "Ollama returned HTTP {}.",
                    tags_resp.status().as_u16()
                )),
                checked_at,
            };
        }

        let models = match tags_resp.json::<TagsResponse>().await {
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
            Err(err) => {
                return OllamaStatus {
                    endpoint: normalized,
                    reachable: true,
                    version: None,
                    models: Vec::new(),
                    error: Some(format!("Failed to parse Ollama model list: {err}")),
                    checked_at,
                };
            }
        };

        let version_url = format!("{normalized}/api/version");
        let version = match self.client.get(&version_url).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .json::<VersionResponse>()
                .await
                .ok()
                .and_then(|v| v.version),
            _ => None,
        };

        OllamaStatus {
            endpoint: normalized,
            reachable: true,
            version,
            models,
            error: None,
            checked_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_loopback_endpoints() {
        assert!(ModelManager::validate_local_endpoint("http://127.0.0.1:11434").is_ok());
        assert!(ModelManager::validate_local_endpoint("http://localhost:11434/").is_ok());
    }

    #[test]
    fn rejects_remote_endpoints() {
        assert!(ModelManager::validate_local_endpoint("https://api.openai.com").is_err());
        assert!(ModelManager::validate_local_endpoint("http://192.168.1.5:11434").is_err());
    }
}
