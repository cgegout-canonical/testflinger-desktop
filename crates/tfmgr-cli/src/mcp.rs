//! Local stdio MCP (Model Context Protocol) server for `tfmgr` (`tfmgr mcp`).
//!
//! Exposes read-safe Testflinger tools over JSON-RPC 2.0 stdio so local coding agents
//! (Antigravity `agy`, Codex, Claude Code, OpenCode) can inspect health, queues,
//! agents, jobs, and results directly.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use testflinger_api::TestflingerClient;
use tfmgr_core::{
    HealthThresholds, JobFilter, PollPolicy, PollingCoordinator, Storage, evaluate_job_health,
};

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

/// Return the MCP tool manifest advertised by `tfmgr mcp`.
#[must_use]
pub fn mcp_tools_manifest() -> Value {
    json!({
        "tools": [
            {
                "name": "testflinger_server_version",
                "description": "Check Testflinger server reachability and version string.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "testflinger_system_health",
                "description": "Get Testflinger system health: server reachability, latency, agent counts, and queue availability.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "testflinger_list_queues",
                "description": "List advertised Testflinger device queues and descriptions.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "testflinger_list_tracked_jobs",
                "description": "List locally tracked Testflinger jobs from SQLite.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "queue": { "type": "string", "description": "Optional queue filter" },
                        "state": { "type": "string", "description": "Optional state filter" }
                    }
                }
            },
            {
                "name": "testflinger_job_health",
                "description": "Fetch current status and evaluated health class for a Testflinger job ID.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "job_id": { "type": "string", "description": "Testflinger job UUID" }
                    },
                    "required": ["job_id"]
                }
            },
            {
                "name": "testflinger_job_results",
                "description": "Fetch full results and per-phase exit codes for a Testflinger job ID.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "job_id": { "type": "string", "description": "Testflinger job UUID" }
                    },
                    "required": ["job_id"]
                }
            }
        ]
    })
}

/// Process a single JSON-RPC 2.0 MCP request line and return an optional response.
pub async fn handle_mcp_line(
    line: &str,
    client: &TestflingerClient,
    storage: &Storage,
) -> Option<Value> {
    let req: JsonRpcRequest = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(err) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("parse error: {err}") }
            }));
        }
    };

    // Notifications (no id) require no response.
    let id = req.id?;

    let resp = match req.method.as_str() {
        "initialize" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "tfmgr-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            error: None,
        },
        "ping" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({})),
            error: None,
        },
        "tools/list" => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(mcp_tools_manifest()),
            error: None,
        },
        "tools/call" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match execute_tool(name, &args, client, storage).await {
                Ok(text) => JsonRpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: Some(json!({
                        "content": [{ "type": "text", "text": text }]
                    })),
                    error: None,
                },
                Err(err) => JsonRpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: Some(json!({
                        "isError": true,
                        "content": [{ "type": "text", "text": err }]
                    })),
                    error: None,
                },
            }
        }
        other => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({
                "code": -32601,
                "message": format!("method not found: {other}")
            })),
        },
    };

    serde_json::to_value(resp).ok()
}

async fn execute_tool(
    name: &str,
    args: &Value,
    client: &TestflingerClient,
    storage: &Storage,
) -> Result<String, String> {
    match name {
        "testflinger_server_version" => client.get_version().await.map_err(|e| e.to_string()),
        "testflinger_system_health" => {
            let coordinator = PollingCoordinator::new(
                client.clone(),
                storage.clone(),
                PollPolicy::default(),
                HealthThresholds::default(),
            );
            let rep = coordinator
                .poll_system_health_once()
                .await
                .map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&rep).map_err(|e| e.to_string())
        }
        "testflinger_list_queues" => {
            let queues = client.get_queues().await.map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&queues).map_err(|e| e.to_string())
        }
        "testflinger_list_tracked_jobs" => {
            let jobs = storage
                .list_jobs(&JobFilter {
                    server_url: Some(client.server_url().to_string()),
                    queue: args
                        .get("queue")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    state: args
                        .get("state")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    ..Default::default()
                })
                .map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&jobs).map_err(|e| e.to_string())
        }
        "testflinger_job_health" => {
            let job_id = args
                .get("job_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `job_id`".to_owned())?;
            let status = client
                .get_job_status(job_id)
                .await
                .map_err(|e| e.to_string())?;
            let health = evaluate_job_health(
                &tfmgr_core::JobHealthInput {
                    status,
                    ..Default::default()
                },
                &HealthThresholds::default(),
            );
            serde_json::to_string_pretty(&health).map_err(|e| e.to_string())
        }
        "testflinger_job_results" => {
            let job_id = args
                .get("job_id")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `job_id`".to_owned())?;
            let results = client
                .get_job_results(job_id)
                .await
                .map_err(|e| e.to_string())?;
            serde_json::to_string_pretty(&results).map_err(|e| e.to_string())
        }
        unknown => Err(format!("unknown tool: {unknown}")),
    }
}

/// Run the stdio MCP loop reading JSON-RPC lines from stdin and writing responses to stdout.
pub async fn run_mcp_stdio(client: TestflingerClient, storage: Storage) -> Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_mcp_line(trimmed, &client, &storage).await {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
