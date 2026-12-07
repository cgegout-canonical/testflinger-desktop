//! Export job results and logs as JSON, plain text, or Markdown summary.

use crate::error::CoreResult;
use testflinger_api::{JobResultsResponse, TestPhase};

/// Export job results as pretty-printed JSON.
pub fn export_results_json(results: &JobResultsResponse) -> CoreResult<String> {
    Ok(serde_json::to_string_pretty(results)?)
}

/// Export job results as human-readable plain text.
#[must_use]
pub fn export_results_text(job_id: &str, results: &JobResultsResponse) -> String {
    let mut out = String::new();
    let state = results.job_state.as_ref().map_or("unknown", |s| s.as_str());
    out.push_str(&format!("Job ID: {job_id}\nState:  {state}\n"));
    if let Some(info) = &results.device_info {
        if let Some(agent) = &info.agent_name {
            out.push_str(&format!("Agent:  {agent}\n"));
        }
        if let Some(ip) = &info.device_ip {
            out.push_str(&format!("Device: {ip}\n"));
        }
    }
    out.push('\n');

    let codes = results.as_status().phase_exit_codes();
    for phase in TestPhase::ALL {
        let code = codes.get(&phase);
        let text = results.output_for_phase(phase);
        if code.is_none() && text.is_none() {
            continue;
        }
        let code_str = code.map_or_else(|| "n/a".to_owned(), ToString::to_string);
        out.push_str(&format!(
            "=== Phase: {} (exit: {code_str}) ===\n",
            phase.as_str()
        ));
        if let Some(body) = text {
            out.push_str(body);
            if !body.ends_with('\n') {
                out.push('\n');
            }
        }
        out.push('\n');
    }
    out
}

/// Export job results as a Markdown summary.
#[must_use]
pub fn export_results_markdown(job_id: &str, results: &JobResultsResponse) -> String {
    let mut out = String::new();
    let state = results.job_state.as_ref().map_or("unknown", |s| s.as_str());
    out.push_str(&format!("# Testflinger Job `{job_id}`\n\n"));
    out.push_str(&format!("- **State:** `{state}`\n"));
    if let Some(info) = &results.device_info {
        if let Some(agent) = &info.agent_name {
            out.push_str(&format!("- **Agent:** `{agent}`\n"));
        }
        if let Some(ip) = &info.device_ip {
            out.push_str(&format!("- **Device IP:** `{ip}`\n"));
        }
    }
    out.push_str("\n## Phases\n\n| Phase | Exit Code |\n|---|---|\n");
    let codes = results.as_status().phase_exit_codes();
    for phase in TestPhase::ALL {
        if let Some(code) = codes.get(&phase) {
            out.push_str(&format!("| `{}` | `{code}` |\n", phase.as_str()));
        }
    }
    for phase in TestPhase::ALL {
        if let Some(body) = results.output_for_phase(phase) {
            out.push_str(&format!(
                "\n### `{}` output\n\n```text\n{}\n```\n",
                phase.as_str(),
                body.trim_end()
            ));
        }
    }
    out
}
