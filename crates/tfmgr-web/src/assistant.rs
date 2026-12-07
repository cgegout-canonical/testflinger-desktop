//! Plain-text & optional LLM assistant for managing Testflinger in natural language.

use crate::server::WebState;
use serde::{Deserialize, Serialize};
use testflinger_api::SecretString;
use tfmgr_core::JobFilter;

/// In-memory LLM settings (API key is never persisted to disk or returned to the browser).
#[derive(Debug, Clone, Default)]
pub struct LlmSettings {
    /// OpenAI-compatible chat completions endpoint URL.
    pub endpoint_url: Option<String>,
    /// Model identifier (e.g., `gpt-4o-mini`, `o3-mini`, `smollm3-3b`).
    pub model: Option<String>,
    /// Optional reasoning effort (`low`, `medium`, `high`).
    pub reasoning_effort: Option<String>,
    /// Optional API key (redacted in `Debug`, never sent back to clients).
    pub api_key: Option<SecretString>,
}

impl LlmSettings {
    /// Initialize from environment variables if set.
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            endpoint_url: std::env::var("TFMGR_LLM_URL")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            model: std::env::var("TFMGR_LLM_MODEL")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            reasoning_effort: std::env::var("TFMGR_LLM_EFFORT")
                .ok()
                .filter(|s| !s.trim().is_empty()),
            api_key: std::env::var("TFMGR_LLM_API_KEY")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(SecretString::new),
        }
    }

    /// Safe view for `GET /api/settings/llm` — never exposes the API key.
    #[must_use]
    pub fn to_safe_view(&self) -> SafeLlmSettingsView {
        SafeLlmSettingsView {
            endpoint_url: self.endpoint_url.clone().unwrap_or_default(),
            model: self.model.clone().unwrap_or_default(),
            reasoning_effort: self.reasoning_effort.clone().unwrap_or_default(),
            has_api_key: self.api_key.as_ref().is_some_and(|k| !k.is_empty()),
        }
    }
}

/// Safe serialized view of [`LlmSettings`] (omits API key value).
#[derive(Debug, Clone, Serialize)]
pub struct SafeLlmSettingsView {
    /// Configured OpenAI-compatible endpoint URL.
    pub endpoint_url: String,
    /// Configured model name.
    pub model: String,
    /// Configured reasoning effort (`""`, `"low"`, `"medium"`, `"high"`).
    pub reasoning_effort: String,
    /// Whether an API key is currently loaded in memory.
    pub has_api_key: bool,
}

/// Update payload for `POST /api/settings/llm`.
#[derive(Debug, Deserialize)]
pub struct UpdateLlmSettingsRequest {
    /// OpenAI-compatible endpoint URL.
    pub endpoint_url: Option<String>,
    /// Model name.
    pub model: Option<String>,
    /// Reasoning effort (`low`, `medium`, `high`, or empty for default).
    pub reasoning_effort: Option<String>,
    /// New API key (leave empty/omitted to keep existing key unless `clear_api_key` is true).
    pub api_key: Option<String>,
    /// Explicitly clear the stored in-memory API key.
    #[serde(default)]
    pub clear_api_key: bool,
}

/// Request payload for `POST /api/settings/llm/test` (uses provided fields or saved settings).
#[derive(Debug, Default, Deserialize)]
pub struct TestLlmSettingsRequest {
    /// Optional unsaved endpoint URL override.
    pub endpoint_url: Option<String>,
    /// Optional unsaved model name override.
    pub model: Option<String>,
    /// Optional unsaved reasoning effort override.
    pub reasoning_effort: Option<String>,
    /// Optional unsaved API key override (falls back to saved in-memory key).
    pub api_key: Option<String>,
}

/// Response returned by `POST /api/settings/llm/test` (never includes API key).
#[derive(Debug, Serialize)]
pub struct TestLlmSettingsResponse {
    /// Whether the test call succeeded.
    pub ok: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Model name tested.
    pub model: String,
    /// Short preview of the model's reply when `ok` is true.
    pub reply_preview: Option<String>,
    /// Plain-English error message when `ok` is false.
    pub error: Option<String>,
}

/// Test connectivity to the configured (or form-supplied) OpenAI-compatible LLM endpoint.
pub async fn test_llm_connection(
    saved: &LlmSettings,
    req: TestLlmSettingsRequest,
) -> TestLlmSettingsResponse {
    let endpoint = req
        .endpoint_url
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| saved.endpoint_url.clone());

    let model = req
        .model
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| saved.model.clone())
        .unwrap_or_else(|| "smollm3-3b".to_owned());

    let effort = req
        .reasoning_effort
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| saved.reasoning_effort.clone());

    let api_key = req
        .api_key
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(SecretString::new)
        .or_else(|| saved.api_key.clone());

    let Some(url) = endpoint else {
        return TestLlmSettingsResponse {
            ok: false,
            latency_ms: 0,
            model,
            reply_preview: None,
            error: Some("Please enter an OpenAI-compatible Endpoint URL first.".to_owned()),
        };
    };

    let mut payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "user", "content": "Reply with the single word OK." }
        ],
        "max_tokens": 16
    });
    if let Some(eff) = effort
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "reasoning_effort".to_owned(),
            serde_json::Value::String(eff),
        );
    }

    let started = std::time::Instant::now();
    let http = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return TestLlmSettingsResponse {
                ok: false,
                latency_ms: 0,
                model,
                reply_preview: None,
                error: Some(format!("HTTP client error: {err}")),
            };
        }
    };

    let mut builder = http.post(&url).json(&payload);
    if let Some(key) = api_key.as_ref().filter(|k| !k.is_empty()) {
        builder = builder.bearer_auth(key.expose());
    }

    match builder.send().await {
        Ok(resp) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            let status = resp.status();
            if status.is_success() {
                let parsed: serde_json::Value = resp.json().await.unwrap_or_default();
                let preview = parsed
                    .get("choices")
                    .and_then(|c| c.get(0))
                    .and_then(|m| m.get("message"))
                    .and_then(|m| m.get("content"))
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().chars().take(120).collect::<String>())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Connected (empty reply)".to_owned());
                TestLlmSettingsResponse {
                    ok: true,
                    latency_ms,
                    model,
                    reply_preview: Some(preview),
                    error: None,
                }
            } else {
                let detail = resp.text().await.unwrap_or_default();
                let hint = match status.as_u16() {
                    401 => "Authentication failed (HTTP 401) — check your API key.".to_owned(),
                    404 => "Endpoint or model not found (HTTP 404) — check the URL and model name."
                        .to_owned(),
                    _ => format!(
                        "Endpoint returned HTTP {status}: {}",
                        detail.chars().take(160).collect::<String>()
                    ),
                };
                TestLlmSettingsResponse {
                    ok: false,
                    latency_ms,
                    model,
                    reply_preview: None,
                    error: Some(hint),
                }
            }
        }
        Err(err) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            TestLlmSettingsResponse {
                ok: false,
                latency_ms,
                model,
                reply_preview: None,
                error: Some(format!("Could not reach endpoint: {err}")),
            }
        }
    }
}

/// Incoming chat request from the left-side Assistant panel.
#[derive(Debug, Deserialize)]
pub struct AssistantChatRequest {
    /// User's plain-English prompt or command.
    pub message: String,
}

/// Optional UI hint returned alongside the assistant's reply.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantAction {
    /// Switch the Web UI to a specific tab.
    SwitchTab {
        /// Tab ID (`overview`, `create`, `jobs`, `monitor`, `results`, `settings`).
        tab: String,
    },
    /// Pre-fill the guided New Test Job form and open it.
    PrefillJob {
        /// Target device queue.
        job_queue: String,
        /// Friendly job label.
        label: String,
        /// Ubuntu distro name.
        distro: String,
        /// Command to run.
        test_cmds: String,
    },
    /// Trigger a refresh of the tracked jobs list.
    RefreshJobs,
    /// Trigger a refresh of system health.
    RefreshHealth,
}

/// Response returned by `POST /api/assistant/chat`.
#[derive(Debug, Serialize)]
pub struct AssistantChatResponse {
    /// Plain-English reply shown in the left-side panel.
    pub reply: String,
    /// Which engine answered (`built-in` or `llm:<model>`).
    pub engine: String,
    /// Optional UI side-effect action.
    pub action: Option<AssistantAction>,
}

/// Handle a plain-text message using built-in Testflinger actions and/or configured LLM settings.
pub async fn handle_chat(state: &WebState, req: AssistantChatRequest) -> AssistantChatResponse {
    let text = req.message.trim();
    if text.is_empty() {
        return AssistantChatResponse {
            reply: "Ask me anything in plain English — for example:\n• \"Check system health\"\n• \"Find ready intel queues\"\n• \"List my jobs\"\n• \"Prepare a noble job on mir-intel-noble\"".to_owned(),
            engine: "built-in".to_owned(),
            action: None,
        };
    }

    let lower = text.to_ascii_lowercase();
    let llm_cfg = state.llm_settings.read().await.clone();

    // 1. Explicit, unambiguous Testflinger UI actions (never hijack unrelated questions).
    let asks_about_ai = lower.contains("ai model")
        || lower.contains("llm")
        || lower.contains("which model")
        || lower.contains("what model")
        || (lower.contains("model") && lower.contains("chat"));

    if !asks_about_ai
        && (lower.contains("system health")
            || lower == "health"
            || lower == "check health"
            || (lower.contains("health")
                && (lower.contains("server") || lower.contains("lab") || lower.contains("check"))))
    {
        return match state.coordinator.poll_system_health_once().await {
            Ok(h) => {
                let ready = h.agent_state_counts.get("waiting").copied().unwrap_or(0);
                let total: usize = h.agent_state_counts.values().sum();
                let offline = h.offline_agents.len();
                let busy = total.saturating_sub(ready).saturating_sub(offline);
                let reply = format!(
                    "System Health ({})\n• Server: {} ({} ms)\n• Devices: {} ready, {} busy, {} offline ({} total)\n• Queues: {}\n• Notices: {}",
                    h.server_url,
                    if h.reachable { "Online" } else { "Unreachable" },
                    h.latency_ms.unwrap_or(0),
                    ready,
                    busy,
                    offline,
                    total,
                    h.queues.len(),
                    h.warnings.len(),
                );
                AssistantChatResponse {
                    reply,
                    engine: "built-in".to_owned(),
                    action: Some(AssistantAction::RefreshHealth),
                }
            }
            Err(err) => AssistantChatResponse {
                reply: format!("Could not check system health right now: {err}"),
                engine: "built-in".to_owned(),
                action: None,
            },
        };
    }

    let asks_about_devices = !asks_about_ai
        && (lower.contains("queue")
            || lower.contains("device")
            || lower.contains("machine")
            || lower.contains("agent")
            || lower.contains("hardware"));

    if asks_about_devices
        && (lower.contains("ready")
            || lower.contains("available")
            || lower.contains("find")
            || lower.contains("list")
            || lower.contains("show"))
    {
        if let Ok(agents) = state.client.get_all_agents().await {
            let filter_kw = extract_keyword(
                &lower,
                &[
                    "intel", "amd", "nvidia", "arm", "noble", "jammy", "dell", "hp", "rpi",
                ],
            );
            let mut counts: std::collections::BTreeMap<String, usize> =
                std::collections::BTreeMap::new();
            for a in &agents {
                if a.state.as_deref() == Some("waiting") {
                    for q in &a.queues {
                        if filter_kw.is_none_or(|kw| q.to_ascii_lowercase().contains(kw)) {
                            *counts.entry(q.clone()).or_insert(0) += 1;
                        }
                    }
                }
            }
            let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top: Vec<String> = ranked
                .into_iter()
                .take(8)
                .map(|(q, n)| format!("• {q} ({n} ready)"))
                .collect();
            let reply = if top.is_empty() {
                "No waiting devices matched that filter right now.".to_owned()
            } else {
                format!(
                    "Ready device queues right now:\n{}\n\nTell me \"prepare a job on <queue>\" and I will fill out the New Test Job form for you.",
                    top.join("\n")
                )
            };
            return AssistantChatResponse {
                reply,
                engine: "built-in".to_owned(),
                action: Some(AssistantAction::SwitchTab {
                    tab: "devices".to_owned(),
                }),
            };
        }
    }

    if !asks_about_ai && (lower.contains("my job") || lower.contains("list job") || lower == "jobs")
    {
        let jobs = state
            .storage
            .list_jobs(&JobFilter {
                server_url: Some(state.client.server_url().to_string()),
                ..Default::default()
            })
            .unwrap_or_default();
        let reply = if jobs.is_empty() {
            "You have no tracked jobs yet. Say \"prepare a job on mir-intel-noble\" to create one!"
                .to_owned()
        } else {
            let lines: Vec<String> = jobs
                .iter()
                .take(8)
                .map(|j| {
                    format!(
                        "• {} — {} [{}]",
                        j.label.as_deref().unwrap_or(&j.job_id),
                        j.job_queue,
                        j.last_state.as_deref().unwrap_or("pending")
                    )
                })
                .collect();
            format!("Your recent tracked jobs:\n{}", lines.join("\n"))
        };
        return AssistantChatResponse {
            reply,
            engine: "built-in".to_owned(),
            action: Some(AssistantAction::SwitchTab {
                tab: "jobs".to_owned(),
            }),
        };
    }

    if !asks_about_ai
        && lower.contains("job")
        && (lower.contains("prepare")
            || lower.contains("create")
            || lower.contains("new ")
            || lower.contains("run "))
    {
        let queue = extract_queue_name(text).unwrap_or_else(|| "mir-intel-noble".to_owned());
        let distro = if lower.contains("jammy") || lower.contains("22.04") {
            "jammy"
        } else if lower.contains("focal") || lower.contains("20.04") {
            "focal"
        } else {
            "noble"
        };
        let cmd = if lower.contains("hardware") || lower.contains("cpu") {
            "ssh -t ubuntu@$DEVICE_IP \"uname -a && lscpu | head -n 15 && free -h\""
        } else if lower.contains("network") || lower.contains("ping") {
            "ssh -t ubuntu@$DEVICE_IP \"ip -br addr && ping -c 3 ubuntu.com\""
        } else {
            "ssh -t ubuntu@$DEVICE_IP lsb_release -a"
        };
        let label = format!("Ubuntu {distro} check on {queue}");
        return AssistantChatResponse {
            reply: format!(
                "I pre-filled the New Test Job form for you:\n• Device Queue: {queue}\n• OS: Ubuntu ({distro})\n• Command: {cmd}\n\nReview the parameters on the right and click \"Start Test Job\" whenever you are ready."
            ),
            engine: "built-in".to_owned(),
            action: Some(AssistantAction::PrefillJob {
                job_queue: queue,
                label,
                distro: distro.to_owned(),
                test_cmds: cmd.to_owned(),
            }),
        };
    }

    if !asks_about_ai
        && (lower.contains("who am i") || lower == "auth" || lower.contains("my account"))
    {
        if let Ok(st) = state.client.auth().status().await {
            let reply = format!(
                "Account Status:\n• Server: {}\n• Signed in: {}\n• Account: {}\n• Role: {}",
                state.client.server_url(),
                if st.authenticated { "Yes" } else { "No" },
                st.client_id.as_deref().unwrap_or("None"),
                st.claims
                    .map_or_else(|| "Unknown".to_owned(), |c| c.role.to_string())
            );
            return AssistantChatResponse {
                reply,
                engine: "built-in".to_owned(),
                action: None,
            };
        }
    }

    // 2. If LLM settings are configured in Settings (or env), forward with live context.
    if let Some(url) = llm_cfg.endpoint_url.as_deref() {
        let model = llm_cfg.model.as_deref().unwrap_or("smollm3-3b");
        return call_openai_compatible_llm(
            state,
            url,
            model,
            llm_cfg.reasoning_effort.as_deref(),
            llm_cfg.api_key.as_ref(),
            text,
        )
        .await;
    }

    // 3. Built-in answer for AI model questions when no external LLM endpoint is saved yet.
    if asks_about_ai {
        let active_model = llm_cfg
            .model
            .as_deref()
            .unwrap_or("Built-in Testflinger Assistant");
        return AssistantChatResponse {
            reply: format!(
                "Current setting: {active_model} (no external endpoint URL saved yet).\n\nSupported OpenAI-compatible providers in Settings → AI Model Settings:\n• Google Gemini: gemini-2.5-flash, gemini-2.5-pro\n• OpenRouter: google/gemini-2.5-flash, openai/gpt-4o-mini (or any OpenRouter model)\n• OpenAI: gpt-4o-mini, o3-mini\n• SmolLM3 Inference Snap (https://snapcraft.io/smollm3): smollm3-3b at http://localhost:8366/v1/chat/completions\n\nOpen Settings → AI Model Settings, pick a provider preset, enter your API key (if needed), and click Save Model Settings."
            ),
            engine: "built-in".to_owned(),
            action: Some(AssistantAction::SwitchTab {
                tab: "settings".to_owned(),
            }),
        };
    }

    // 4. Helpful built-in guidance when no external LLM is configured.
    AssistantChatResponse {
        reply: "I can help you manage Testflinger directly! Try asking:\n• \"Check system health\"\n• \"Find ready intel queues\"\n• \"Prepare a noble job on mir-intel-noble\"\n• \"List my jobs\"\n• \"Who am I?\"\n\nTip: To connect an OpenAI-compatible LLM (Google Gemini, OpenRouter, OpenAI, or the local SmolLM3 inference snap) for free-form chat, open the Settings tab → AI Model Settings.".to_owned(),
        engine: "built-in".to_owned(),
        action: None,
    }
}

async fn call_openai_compatible_llm(
    state: &WebState,
    url: &str,
    model: &str,
    reasoning_effort: Option<&str>,
    api_key: Option<&SecretString>,
    user_message: &str,
) -> AssistantChatResponse {
    let tracked = state
        .storage
        .list_jobs(&JobFilter {
            server_url: Some(state.client.server_url().to_string()),
            ..Default::default()
        })
        .unwrap_or_default();
    let context = format!(
        "You are the friendly Testflinger Desktop assistant helping a non-technical user manage Testflinger at {}. They currently have {} tracked job(s). You are currently running on model '{}' via '{}'. Testflinger Desktop supports any OpenAI-compatible endpoint (Google Gemini, OpenRouter, OpenAI, and the local SmolLM3 inference snap from https://snapcraft.io/smollm3) configured in Settings -> AI Model Settings, with presets including gemini-2.5-flash, gemini-2.5-pro, google/gemini-2.5-flash, openai/gpt-4o-mini, gpt-4o-mini, o3-mini, and smollm3-3b. Answer concisely in plain English without dumping raw YAML or JSON.",
        state.client.server_url(),
        tracked.len(),
        model,
        url,
    );

    let mut payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": context },
            { "role": "user", "content": user_message }
        ]
    });
    if let Some(effort) = reasoning_effort.filter(|s| !s.trim().is_empty())
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "reasoning_effort".to_owned(),
            serde_json::Value::String(effort.to_owned()),
        );
    }

    let http = reqwest::Client::new();
    let mut req_builder = http.post(url).json(&payload);

    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        req_builder = req_builder.bearer_auth(key.expose());
    }

    match req_builder.send().await {
        Ok(resp) if resp.status().is_success() => {
            let parsed: serde_json::Value = resp.json().await.unwrap_or_default();
            let content = parsed
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|m| m.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("The LLM returned an empty response.")
                .to_owned();
            AssistantChatResponse {
                reply: content,
                engine: format!("llm:{model}"),
                action: None,
            }
        }
        Ok(resp) => AssistantChatResponse {
            reply: format!(
                "LLM endpoint returned HTTP {}. Check Settings → AI Model Settings.",
                resp.status()
            ),
            engine: "built-in".to_owned(),
            action: None,
        },
        Err(err) => AssistantChatResponse {
            reply: format!(
                "Could not reach LLM endpoint ({err}). Built-in Testflinger commands still work!"
            ),
            engine: "built-in".to_owned(),
            action: None,
        },
    }
}

fn extract_keyword<'a>(text: &str, keywords: &[&'a str]) -> Option<&'a str> {
    keywords.iter().copied().find(|kw| text.contains(kw))
}

fn extract_queue_name(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    for (i, w) in words.iter().enumerate() {
        if matches!(w.to_ascii_lowercase().as_str(), "on" | "queue")
            && let Some(next) = words.get(i + 1)
        {
            let cleaned =
                next.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
            if !cleaned.is_empty() {
                return Some(cleaned.to_owned());
            }
        }
    }
    None
}
