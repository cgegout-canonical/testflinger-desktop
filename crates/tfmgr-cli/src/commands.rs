//! Command execution logic for `tfmgr-cli`.

use crate::cli::{
    AdminCommand, AgentCommand, AuthCommand, Cli, Command, HealthCommand, JobCommand,
    PermissionsCommand, QueueCommand, ResultsFormat, SecretCommand, ServerCommand, TemplateCommand,
};
use crate::exit::{EXIT_JOB_CANCELLED, EXIT_JOB_FAILED, EXIT_OK};
use anyhow::{Context, Result, bail};
use chrono::Utc;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use testflinger_api::{
    ClientConfig, ClientPermissionsUpdate, JobSearchQuery, SecretString, SecretWriteRequest,
    TestflingerClient,
};
use tfmgr_core::{
    ExtractLimits, HealthThresholds, JobFilter, JobHealthClass, JobHealthInput, PollEvent,
    PollPolicy, PollingCoordinator, Storage, TrackedJob, build_failure_triage,
    default_artifacts_dir, default_db_path, download_job_artifacts, evaluate_job_health,
    export_results_json, export_results_markdown, export_results_text, extract_archive_safely,
    list_archive_contents, load_and_validate_job_file, resolve_server_url,
    strip_server_assigned_fields,
};
use tokio::sync::watch;

/// Execute a parsed [`Cli`] command, writing stdout to `out`.
pub async fn dispatch<W: Write>(cli: Cli, out: &mut W) -> Result<i32> {
    let db_path = cli.db.clone().unwrap_or_else(default_db_path);
    let storage = Storage::open(&db_path)?;
    let env_server = std::env::var("TESTFLINGER_SERVER").ok();
    let server_url = resolve_server_url(cli.server.as_deref(), env_server.as_deref(), &storage)?;

    let cfg = ClientConfig::new(&server_url)?;
    let client = match &cli.config_dir {
        Some(dir) => TestflingerClient::with_config_dir(cfg, dir)?,
        None => TestflingerClient::new(cfg)?,
    };

    let artifacts_root = cli
        .artifacts_dir
        .clone()
        .unwrap_or_else(default_artifacts_dir);

    match cli.command {
        Command::Auth { action } => handle_auth(action, &client, cli.json, out).await,
        Command::Server { action } => handle_server(action, &client, &storage, cli.json, out).await,
        Command::Queue { action } => handle_queue(action, &client, cli.json, out).await,
        Command::Agent { action } => handle_agent(action, &client, cli.json, out).await,
        Command::Job { action } => {
            handle_job(action, &client, &storage, &artifacts_root, cli.json, out).await
        }
        Command::Secret { action } => handle_secret(action, &client, cli.json, out).await,
        Command::Admin { action } => handle_admin(action, &client, cli.json, out).await,
        Command::Health { action } => handle_health(action, &client, &storage, cli.json, out).await,
        Command::Status { port } => {
            handle_status(
                port,
                &client,
                &storage,
                &db_path,
                &artifacts_root,
                cli.json,
                out,
            )
            .await
        }
        Command::Tui { no_auto_login } => {
            if !no_auto_login && io::stdin().is_terminal() && io::stdout().is_terminal() {
                ensure_tui_authenticated(&client, cli.json, out).await?;
            }
            tfmgr_tui::run_tui(client, storage, &artifacts_root).await?;
            Ok(EXIT_OK)
        }
        Command::Web {
            host,
            port,
            allow_remote,
        } => {
            let web_cfg = tfmgr_web::WebConfig {
                host,
                port,
                allow_remote,
                artifacts_root,
                session_token: None,
            };
            tfmgr_web::run_web_server(client, storage, web_cfg).await?;
            Ok(EXIT_OK)
        }
        Command::Mcp => {
            crate::mcp::run_mcp_stdio(client, storage).await?;
            Ok(EXIT_OK)
        }
    }
}

/// Run `auth login` automatically when launching the TUI without an active sign-in.
///
/// Returns `Ok(true)` if interactive OIDC login was executed, or `Ok(false)` if already signed in.
pub async fn ensure_tui_authenticated<W: Write>(
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<bool> {
    let status = client.auth().status().await?;
    if status.authenticated {
        return Ok(false);
    }
    eprintln!(
        "Not signed in to {}. Starting `auth login`...",
        client.server_url()
    );
    handle_auth(
        AuthCommand::Login {
            client_id: None,
            secret_stdin: false,
        },
        client,
        json,
        out,
    )
    .await?;
    Ok(true)
}

async fn handle_auth<W: Write>(
    action: AuthCommand,
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        AuthCommand::Login {
            client_id,
            secret_stdin,
        } => {
            if let Some(cid) = client_id {
                let secret = read_secret_input("Client secret: ", secret_stdin)?;
                let claims = client.auth().login_with_credentials(&cid, &secret).await?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&claims)?)?;
                } else {
                    writeln!(out, "Authenticated as {cid} (role: {})", claims.role)?;
                }
            } else {
                let init = client.auth().start_oidc_login().await?;
                if let Some(complete_uri) = &init.verification_uri_complete {
                    eprintln!("Open {complete_uri} to sign in (code: {})", init.user_code);
                } else {
                    eprintln!(
                        "Visit {} and enter code: {}",
                        init.verification_uri, init.user_code
                    );
                }
                let claims = client.auth().poll_oidc_login(&init).await?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&claims)?)?;
                } else {
                    writeln!(
                        out,
                        "Authenticated as {} (role: {})",
                        claims.client_id.as_deref().unwrap_or("unknown"),
                        claims.role
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        AuthCommand::Logout => {
            client.auth().logout().await?;
            if json {
                writeln!(out, "{}", serde_json::json!({"logged_out": true}))?;
            } else {
                writeln!(out, "Logged out and removed local refresh token.")?;
            }
            Ok(EXIT_OK)
        }
        AuthCommand::Status => {
            let status = client.auth().status().await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&status)?)?;
            } else {
                writeln!(out, "Server:        {}", client.server_url())?;
                writeln!(out, "Authenticated: {}", status.authenticated)?;
                if let Some(cid) = &status.client_id {
                    writeln!(out, "Client ID:     {cid}")?;
                }
                if let Some(claims) = &status.claims {
                    writeln!(out, "Role:          {}", claims.role)?;
                }
                writeln!(out, "Auth file:     {}", status.auth_file)?;
            }
            Ok(EXIT_OK)
        }
    }
}

async fn handle_server<W: Write>(
    action: ServerCommand,
    client: &TestflingerClient,
    storage: &Storage,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        ServerCommand::List => {
            let profiles = storage.list_server_profiles()?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&profiles)?)?;
            } else if profiles.is_empty() {
                writeln!(
                    out,
                    "No saved profiles (using default {}).",
                    client.server_url()
                )?;
            } else {
                for p in profiles {
                    let marker = if p.is_active { "*" } else { " " };
                    writeln!(out, "{marker} {:<16} {}", p.name, p.url)?;
                }
            }
            Ok(EXIT_OK)
        }
        ServerCommand::Add {
            name,
            url,
            activate,
        } => {
            let _ = url::Url::parse(&url).context("invalid server URL")?;
            storage.upsert_server_profile(&name, &url, activate)?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"name": name, "url": url, "active": activate})
                )?;
            } else {
                writeln!(out, "Saved server profile '{name}' -> {url}")?;
            }
            Ok(EXIT_OK)
        }
        ServerCommand::Use { name } => {
            storage.set_active_server_profile(&name)?;
            if json {
                writeln!(out, "{}", serde_json::json!({"active_profile": name}))?;
            } else {
                writeln!(out, "Active server profile set to '{name}'.")?;
            }
            Ok(EXIT_OK)
        }
        ServerCommand::Version => {
            let version = client.get_version().await?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"server": client.server_url().as_str(), "version": version})
                )?;
            } else {
                writeln!(out, "{version}")?;
            }
            Ok(EXIT_OK)
        }
    }
}

async fn handle_queue<W: Write>(
    action: QueueCommand,
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        QueueCommand::List => {
            let queues = client.get_queues().await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&queues)?)?;
            } else {
                for (name, desc) in queues {
                    writeln!(out, "{name:<36} {desc}")?;
                }
            }
            Ok(EXIT_OK)
        }
        QueueCommand::Status { queue } => {
            let agents = client.get_agents_on_queue(&queue).await?;
            let jobs = client.get_jobs_on_queue(&queue).await?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "queue": queue,
                        "agents": agents,
                        "jobs": jobs,
                    }))?
                )?;
            } else {
                let avail = agents
                    .iter()
                    .filter(|a| a.state.as_deref() == Some("waiting"))
                    .count();
                let offline = agents
                    .iter()
                    .filter(|a| a.state.as_deref() == Some("offline"))
                    .count();
                writeln!(
                    out,
                    "Queue: {queue} | Agents: {} (available: {avail}, offline: {offline}) | Jobs: {}",
                    agents.len(),
                    jobs.len()
                )?;
            }
            Ok(EXIT_OK)
        }
        QueueCommand::Images { queue } => {
            let images = client.get_images(&queue).await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&images)?)?;
            } else {
                for (img, data) in images {
                    writeln!(out, "{img:<30} {data}")?;
                }
            }
            Ok(EXIT_OK)
        }
        QueueCommand::Restricted => {
            let restricted = client.get_restricted_queues().await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&restricted)?)?;
            } else {
                for rq in restricted {
                    writeln!(out, "{:<30} owners: {}", rq.queue, rq.owners.join(", "))?;
                }
            }
            Ok(EXIT_OK)
        }
        QueueCommand::WaitTimes { queues } => {
            let wt = client.get_queue_wait_times(&queues).await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&wt)?)?;
            } else {
                for (q, vals) in wt {
                    writeln!(out, "{q:<30} {vals}")?;
                }
            }
            Ok(EXIT_OK)
        }
    }
}

async fn handle_agent<W: Write>(
    action: AgentCommand,
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        AgentCommand::List {
            state,
            provision_type,
            queue,
        } => {
            let agents: Vec<_> = client
                .get_all_agents()
                .await?
                .into_iter()
                .filter(|a| {
                    if let Some(ref st) = state
                        && a.state.as_deref() != Some(st.as_str())
                    {
                        return false;
                    }
                    if let Some(ref pt) = provision_type
                        && a.provision_type.as_deref() != Some(pt.as_str())
                    {
                        return false;
                    }
                    if let Some(ref q) = queue
                        && !a.queues.iter().any(|aq| aq.contains(q.as_str()))
                    {
                        return false;
                    }
                    true
                })
                .collect();

            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&agents)?)?;
            } else {
                for a in agents {
                    writeln!(
                        out,
                        "{:<36} {:<12} {}",
                        a.name,
                        a.state.as_deref().unwrap_or("unknown"),
                        a.queues.join(", ")
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        AgentCommand::Show { name } => {
            let agent = client.get_agent(&name).await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&agent)?)?;
            } else {
                writeln!(out, "Agent:   {}", agent.name)?;
                writeln!(
                    out,
                    "State:   {}",
                    agent.state.as_deref().unwrap_or("unknown")
                )?;
                writeln!(out, "Queues:  {}", agent.queues.join(", "))?;
                if let Some(c) = &agent.comment {
                    writeln!(out, "Comment: {c}")?;
                }
            }
            Ok(EXIT_OK)
        }
        AgentCommand::SetStatus {
            name,
            state,
            comment,
            yes,
        } => {
            confirm_action(&format!("Set agent '{name}' state to '{state}'?"), yes)?;
            client.set_agent_state(&name, &state, &comment).await?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"agent": name, "state": state, "comment": comment})
                )?;
            } else {
                writeln!(out, "Updated agent '{name}' to state '{state}'.")?;
            }
            Ok(EXIT_OK)
        }
    }
}

async fn handle_job<W: Write>(
    action: JobCommand,
    client: &TestflingerClient,
    storage: &Storage,
    artifacts_root: &Path,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        JobCommand::Validate { file, attachment } => {
            let att_refs: Vec<&std::path::Path> = attachment.as_deref().into_iter().collect();
            let report = load_and_validate_job_file(&file, &att_refs)?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
            } else {
                writeln!(out, "Valid job definition (queue: {})", report.job_queue)?;
                for w in &report.warnings {
                    eprintln!("warning: {w}");
                }
            }
            Ok(EXIT_OK)
        }
        JobCommand::Submit {
            file,
            attachment,
            label,
            attachment_timeout,
        } => {
            let att_refs: Vec<&std::path::Path> = attachment.as_deref().into_iter().collect();
            let report = load_and_validate_job_file(&file, &att_refs)?;
            for w in &report.warnings {
                eprintln!("warning: {w}");
            }
            let job_id = client.submit_job(&report.job_json).await?;
            if let Some(att_path) = &attachment {
                client
                    .upload_attachments(&job_id, att_path, Duration::from_secs(attachment_timeout))
                    .await?;
            }
            let now = Utc::now().to_rfc3339();
            storage.upsert_job(&TrackedJob {
                job_id: job_id.clone(),
                server_url: client.server_url().to_string(),
                job_queue: report.job_queue.clone(),
                label,
                tags: report.tags,
                created_at: now.clone(),
                last_state: Some("waiting".to_owned()),
                last_state_changed_at: Some(now.clone()),
                agent_name: None,
                artifact_dir: None,
                definition_json: Some(serde_json::to_string(&report.job_json)?),
                updated_at: now,
            })?;

            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"job_id": job_id, "job_queue": report.job_queue})
                )?;
            } else {
                writeln!(out, "Job submitted: {job_id}")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::List {
            state,
            queue,
            agent,
        } => {
            let jobs = storage.list_jobs(&JobFilter {
                server_url: Some(client.server_url().to_string()),
                state,
                queue,
                agent,
                ..Default::default()
            })?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&jobs)?)?;
            } else {
                for j in jobs {
                    writeln!(
                        out,
                        "{} {:<12} {:<24} {}",
                        j.job_id,
                        j.last_state.as_deref().unwrap_or("unknown"),
                        j.job_queue,
                        j.label.as_deref().unwrap_or("")
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        JobCommand::Track { job_id, label } => {
            let def = client.get_job(&job_id).await?;
            let queue = def
                .as_ref()
                .and_then(|d| d.get("job_queue"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_owned();
            let now = Utc::now().to_rfc3339();
            storage.upsert_job(&TrackedJob {
                job_id: job_id.clone(),
                server_url: client.server_url().to_string(),
                job_queue: queue.clone(),
                label,
                tags: Vec::new(),
                created_at: now.clone(),
                last_state: None,
                last_state_changed_at: None,
                agent_name: None,
                artifact_dir: None,
                definition_json: def.map(|d| d.to_string()),
                updated_at: now,
            })?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"tracked": job_id, "job_queue": queue})
                )?;
            } else {
                writeln!(out, "Now tracking job {job_id} (queue: {queue}).")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::Search {
            tags,
            match_mode,
            states,
        } => {
            let found = client
                .search_jobs(&JobSearchQuery {
                    tags,
                    match_mode,
                    states,
                })
                .await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&found)?)?;
            } else {
                for item in found {
                    writeln!(
                        out,
                        "{} {:<12} {}",
                        item.job_id,
                        item.job_state.as_ref().map_or("unknown", |s| s.as_str()),
                        item.created_at.as_deref().unwrap_or("")
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        JobCommand::Show { job_id } => {
            let def = client.get_job(&job_id).await?;
            writeln!(out, "{}", serde_json::to_string_pretty(&def)?)?;
            Ok(EXIT_OK)
        }
        JobCommand::Position { job_id } => {
            let pos = client.get_job_position(&job_id).await?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"job_id": job_id, "position": pos})
                )?;
            } else if let Some(p) = pos {
                writeln!(out, "Queue position: {p}")?;
            } else {
                writeln!(out, "Job already started or not found in queue.")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::Cancel { job_id, yes } => {
            confirm_action(&format!("Cancel job {job_id}?"), yes)?;
            client.cancel_job(&job_id).await?;
            let _ = storage.update_job_state(&job_id, "cancelled", None, None);
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"job_id": job_id, "cancelled": true})
                )?;
            } else {
                writeln!(out, "Cancelled job {job_id}.")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::Resubmit {
            job_id,
            queue,
            label,
        } => {
            let mut def = match client.get_job(&job_id).await? {
                Some(d) => d,
                None => bail!("job '{job_id}' definition not found on server"),
            };
            strip_server_assigned_fields(&mut def);
            if let Some(q) = queue
                && let Some(obj) = def.as_object_mut()
            {
                obj.insert("job_queue".to_owned(), serde_json::Value::String(q));
            }
            let report = tfmgr_core::validate_job_value(def, &[])?;
            let new_id = client.submit_job(&report.job_json).await?;
            let now = Utc::now().to_rfc3339();
            storage.upsert_job(&TrackedJob {
                job_id: new_id.clone(),
                server_url: client.server_url().to_string(),
                job_queue: report.job_queue.clone(),
                label,
                tags: report.tags,
                created_at: now.clone(),
                last_state: Some("waiting".to_owned()),
                last_state_changed_at: Some(now.clone()),
                agent_name: None,
                artifact_dir: None,
                definition_json: Some(serde_json::to_string(&report.job_json)?),
                updated_at: now,
            })?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"source_job_id": job_id, "job_id": new_id})
                )?;
            } else {
                writeln!(out, "Resubmitted {job_id} as {new_id}")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::Monitor {
            job_id,
            serial,
            interval_ms,
        } => {
            let mut policy = PollPolicy::default();
            if let Some(ms) = interval_ms {
                policy.active_interval = Duration::from_millis(ms);
                policy.waiting_interval = Duration::from_millis(ms);
            }
            let coordinator = PollingCoordinator::new(
                client.clone(),
                storage.clone(),
                policy,
                HealthThresholds::default(),
            );
            let mut rx_events = coordinator.subscribe();
            let (shutdown_tx, shutdown_rx) = watch::channel(false);

            let log_task = tokio::spawn(async move {
                while let Ok(ev) = rx_events.recv().await {
                    if let PollEvent::LogChunk(chunk) = ev {
                        eprint!("{}", chunk.text);
                    }
                }
            });

            let health = tokio::select! {
                res = coordinator.monitor_job_until_terminal(&job_id, serial, shutdown_rx) => res?,
                _ = tokio::signal::ctrl_c() => {
                    let _ = shutdown_tx.send(true);
                    bail!("monitoring interrupted by Ctrl-C");
                }
            };
            log_task.abort();

            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "job_id": job_id,
                        "health": health,
                    }))?
                )?;
            } else {
                writeln!(out, "Job {job_id} finished: {}", health.class.as_str())?;
            }

            Ok(match health.class {
                JobHealthClass::Failed => EXIT_JOB_FAILED,
                JobHealthClass::Cancelled => EXIT_JOB_CANCELLED,
                _ => EXIT_OK,
            })
        }
        JobCommand::Results {
            job_id,
            format,
            save,
        } => {
            let results = match client.get_job_results(&job_id).await? {
                Some(r) => {
                    let _ = storage.cache_results(&job_id, &r);
                    r
                }
                None => match storage.get_cached_results(&job_id)? {
                    Some(r) => r,
                    None => bail!("no results available for job '{job_id}'"),
                },
            };

            let rendered = if json {
                export_results_json(&results)?
            } else {
                match format {
                    ResultsFormat::Json => export_results_json(&results)?,
                    ResultsFormat::Text => export_results_text(&job_id, &results),
                    ResultsFormat::Markdown => export_results_markdown(&job_id, &results),
                }
            };

            if let Some(save_path) = save {
                std::fs::write(&save_path, &rendered)?;
                eprintln!("Saved results to {}", save_path.display());
            } else {
                writeln!(out, "{rendered}")?;
            }
            Ok(EXIT_OK)
        }
        JobCommand::Artifacts {
            job_id,
            download,
            list,
            extract,
        } => {
            let record = if download || storage.get_artifact(&job_id)?.is_none() {
                download_job_artifacts(client, storage, &job_id, artifacts_root).await?
            } else {
                storage.get_artifact(&job_id)?
            };

            let Some(rec) = record else {
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({"job_id": job_id, "artifacts": null})
                    )?;
                } else {
                    writeln!(out, "No artifacts found for job {job_id}.")?;
                }
                return Ok(EXIT_OK);
            };

            let archive_path = PathBuf::from(&rec.archive_path);
            let entries = if list {
                Some(list_archive_contents(&archive_path)?)
            } else {
                None
            };
            let extracted = if let Some(dest) = extract {
                Some(extract_archive_safely(
                    &archive_path,
                    &dest,
                    &ExtractLimits::default(),
                )?)
            } else {
                None
            };

            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "record": rec,
                        "entries": entries,
                        "extracted": extracted,
                    }))?
                )?;
            } else {
                writeln!(
                    out,
                    "Archive: {} ({} bytes, sha256: {})",
                    rec.archive_path, rec.size_bytes, rec.sha256
                )?;
                if let Some(list_entries) = entries {
                    for e in list_entries {
                        writeln!(out, "  {:>10}  {}", e.size_bytes, e.path)?;
                    }
                }
                if let Some(files) = extracted {
                    writeln!(out, "Extracted {} file(s).", files.len())?;
                }
            }
            Ok(EXIT_OK)
        }
        JobCommand::Events { job_id } => {
            let events = client.get_job_events(&job_id).await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&events)?)?;
            } else {
                for ev in events.events {
                    writeln!(
                        out,
                        "{} {:<24} phase={:<12} exit={}",
                        ev.timestamp,
                        ev.event_name,
                        ev.phase.as_deref().unwrap_or("-"),
                        ev.exit_code
                            .map_or_else(|| "-".to_owned(), |c| c.to_string())
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        JobCommand::Template { action } => match action {
            TemplateCommand::List => {
                let list = storage.list_templates()?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&list)?)?;
                } else {
                    for t in list {
                        writeln!(out, "{:<24} {}", t.name, t.description)?;
                    }
                }
                Ok(EXIT_OK)
            }
            TemplateCommand::Save {
                name,
                file,
                description,
            } => {
                let body = std::fs::read_to_string(&file)?;
                let _ = tfmgr_core::parse_and_validate_job(&body, &[])?;
                storage.upsert_template(&name, &description, &body)?;
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({"template": name, "saved": true})
                    )?;
                } else {
                    writeln!(out, "Saved template '{name}'.")?;
                }
                Ok(EXIT_OK)
            }
            TemplateCommand::Show { name } => {
                let tpl = storage
                    .get_template(&name)?
                    .with_context(|| format!("template '{name}' not found"))?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&tpl)?)?;
                } else {
                    writeln!(out, "{}", tpl.body_yaml)?;
                }
                Ok(EXIT_OK)
            }
            TemplateCommand::Delete { name } => {
                let deleted = storage.delete_template(&name)?;
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({"template": name, "deleted": deleted})
                    )?;
                } else {
                    writeln!(out, "Deleted template '{name}': {deleted}")?;
                }
                Ok(EXIT_OK)
            }
        },
    }
}

async fn handle_secret<W: Write>(
    action: SecretCommand,
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    let status = client.auth().status().await?;
    match action {
        SecretCommand::Write {
            path,
            client_id,
            expire_after,
            ephemeral,
            stdin,
        } => {
            let cid = client_id
                .or(status.client_id)
                .context("client_id required (log in or pass --client-id)")?;
            let value = read_secret_input("Secret value: ", stdin)?;
            let resp = client
                .put_secret(
                    &cid,
                    &path,
                    &SecretWriteRequest {
                        value,
                        expire_after,
                        ephemeral,
                    },
                )
                .await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&resp)?)?;
            } else {
                writeln!(out, "Stored secret '{cid}/{path}'.")?;
            }
            Ok(EXIT_OK)
        }
        SecretCommand::Delete {
            path,
            client_id,
            yes,
        } => {
            let cid = client_id
                .or(status.client_id)
                .context("client_id required (log in or pass --client-id)")?;
            confirm_action(&format!("Delete secret '{cid}/{path}'?"), yes)?;
            client.delete_secret(&cid, &path).await?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"client_id": cid, "path": path, "deleted": true})
                )?;
            } else {
                writeln!(out, "Deleted secret '{cid}/{path}'.")?;
            }
            Ok(EXIT_OK)
        }
    }
}

async fn handle_admin<W: Write>(
    action: AdminCommand,
    client: &TestflingerClient,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        AdminCommand::Permissions { action } => match action {
            PermissionsCommand::List => {
                let perms = client.get_all_client_permissions().await?;
                if json {
                    writeln!(out, "{}", serde_json::to_string_pretty(&perms)?)?;
                } else {
                    for p in perms {
                        writeln!(out, "{:<32} role={}", p.client_id, p.role)?;
                    }
                }
                Ok(EXIT_OK)
            }
            PermissionsCommand::Get { client_id } => {
                let perm = client.get_client_permissions(&client_id).await?;
                writeln!(out, "{}", serde_json::to_string_pretty(&perm)?)?;
                Ok(EXIT_OK)
            }
            PermissionsCommand::Set {
                client_id,
                role,
                email,
            } => {
                client
                    .set_client_permissions(
                        &client_id,
                        &ClientPermissionsUpdate {
                            role,
                            email,
                            ..Default::default()
                        },
                    )
                    .await?;
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({"client_id": client_id, "updated": true})
                    )?;
                } else {
                    writeln!(out, "Updated permissions for '{client_id}'.")?;
                }
                Ok(EXIT_OK)
            }
            PermissionsCommand::Delete { client_id, yes } => {
                confirm_action(
                    &format!("Delete client permissions for '{client_id}'?"),
                    yes,
                )?;
                client.delete_client_permissions(&client_id).await?;
                if json {
                    writeln!(
                        out,
                        "{}",
                        serde_json::json!({"client_id": client_id, "deleted": true})
                    )?;
                } else {
                    writeln!(out, "Deleted permissions for '{client_id}'.")?;
                }
                Ok(EXIT_OK)
            }
        },
    }
}

async fn handle_health<W: Write>(
    action: HealthCommand,
    client: &TestflingerClient,
    storage: &Storage,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    match action {
        HealthCommand::System => {
            let coordinator = PollingCoordinator::new(
                client.clone(),
                storage.clone(),
                PollPolicy::default(),
                HealthThresholds::default(),
            );
            let report = coordinator.poll_system_health_once().await?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
            } else {
                writeln!(
                    out,
                    "Server: {} | Reachable: {} | Latency: {}ms | Auth: {}",
                    report.server_url,
                    report.reachable,
                    report.latency_ms.unwrap_or(-1),
                    report.auth_valid
                )?;
                writeln!(out, "Agents by state: {:?}", report.agent_state_counts)?;
                for w in &report.warnings {
                    writeln!(out, "  WARNING: {w}")?;
                }
            }
            Ok(EXIT_OK)
        }
        HealthCommand::Job { job_id } => {
            let status = client.get_job_status(&job_id).await?;
            let health = evaluate_job_health(
                &JobHealthInput {
                    status,
                    ..Default::default()
                },
                &HealthThresholds::default(),
            );
            let triage = if health.class == JobHealthClass::Failed {
                let results = client.get_job_results(&job_id).await?;
                let events = client
                    .get_job_events(&job_id)
                    .await
                    .map(|e| e.events)
                    .unwrap_or_default();
                results
                    .as_ref()
                    .and_then(|r| build_failure_triage(r, &events))
            } else {
                None
            };

            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "job_id": job_id,
                        "health": health,
                        "triage": triage,
                    }))?
                )?;
            } else {
                writeln!(out, "Job {job_id}: {}", health.class.as_str())?;
                for r in &health.reasons {
                    writeln!(out, "  - {r}")?;
                }
                if let Some(t) = triage {
                    writeln!(
                        out,
                        "Failing phase: {} (exit {}), {} tail line(s)",
                        t.phase,
                        t.exit_code,
                        t.tail_lines.len()
                    )?;
                }
            }
            Ok(EXIT_OK)
        }
        HealthCommand::Overview => {
            let coordinator = PollingCoordinator::new(
                client.clone(),
                storage.clone(),
                PollPolicy::default(),
                HealthThresholds::default(),
            );
            let system = coordinator.poll_system_health_once().await?;
            let jobs = storage.list_jobs(&JobFilter {
                server_url: Some(client.server_url().to_string()),
                ..Default::default()
            })?;
            if json {
                writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "system": system,
                        "tracked_jobs": jobs,
                    }))?
                )?;
            } else {
                writeln!(
                    out,
                    "System reachable={} | Queues={} | Tracked jobs={}",
                    system.reachable,
                    system.queues.len(),
                    jobs.len()
                )?;
            }
            Ok(EXIT_OK)
        }
    }
}

fn confirm_action(prompt: &str, yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        bail!("destructive action requires `--yes` in non-interactive mode");
    }
    eprint!("{prompt} [y/N]: ");
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        bail!("aborted by user");
    }
}

fn read_secret_input(prompt: &str, from_stdin: bool) -> Result<SecretString> {
    let raw = if from_stdin || !io::stdin().is_terminal() {
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line)?;
        line.trim_end_matches(&['\r', '\n'][..]).to_owned()
    } else {
        rpassword::prompt_password(prompt)?
    };
    if raw.is_empty() {
        bail!("secret value must not be empty");
    }
    Ok(SecretString::new(raw))
}

async fn tcp_probe(host: &str, port: u16) -> bool {
    let addr = format!("{host}:{port}");
    matches!(
        tokio::time::timeout(
            Duration::from_millis(300),
            tokio::net::TcpStream::connect(&addr)
        )
        .await,
        Ok(Ok(_))
    )
}

fn parse_local_endpoint_host_port(endpoint_url: &str) -> Option<(String, u16)> {
    let parsed = url::Url::parse(endpoint_url).ok()?;
    let host = parsed.host_str()?;
    if host != "localhost" && host != "127.0.0.1" && host != "::1" {
        return None;
    }
    let port = parsed.port_or_known_default()?;
    Some((host.to_owned(), port))
}

async fn handle_status<W: Write>(
    default_port: u16,
    client: &TestflingerClient,
    storage: &Storage,
    db_path: &Path,
    artifacts_root: &Path,
    json: bool,
    out: &mut W,
) -> Result<i32> {
    let runtime_path = tfmgr_web::default_runtime_state_path(artifacts_root);
    let recorded = tfmgr_web::read_web_runtime_record(&runtime_path);

    let (web_running, web_host, web_port, web_pid, web_started_at, web_note) = match recorded {
        Some(rec) if tcp_probe(&rec.host, rec.port).await => (
            true,
            rec.host,
            rec.port,
            Some(rec.pid),
            Some(rec.started_at),
            "managed by this installation".to_owned(),
        ),
        _ => {
            if tcp_probe("127.0.0.1", default_port).await {
                (
                    true,
                    "127.0.0.1".to_owned(),
                    default_port,
                    None,
                    None,
                    "port active (external or another instance)".to_owned(),
                )
            } else {
                (
                    false,
                    "127.0.0.1".to_owned(),
                    default_port,
                    None,
                    None,
                    format!("not running (port {default_port} available)"),
                )
            }
        }
    };

    let auth_status = client.auth().status().await.ok();
    let llm_prefs = storage.get_llm_preferences().unwrap_or_default();
    let local_llm_reachable = match llm_prefs.endpoint_url.as_deref() {
        Some(url) => match parse_local_endpoint_host_port(url) {
            Some((h, p)) => Some(tcp_probe(&h, p).await),
            None => None,
        },
        None => None,
    };

    let jobs = storage
        .list_jobs(&JobFilter {
            server_url: Some(client.server_url().to_string()),
            ..Default::default()
        })
        .unwrap_or_default();
    let active_jobs = jobs
        .iter()
        .filter(|j| {
            !matches!(
                j.last_state
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("complete" | "completed" | "cancelled" | "canceled" | "failed")
            )
        })
        .count();

    if json {
        let payload = serde_json::json!({
            "web_dashboard": {
                "running": web_running,
                "url": format!("http://{web_host}:{web_port}"),
                "host": web_host,
                "port": web_port,
                "pid": web_pid,
                "started_at": web_started_at,
                "note": web_note,
            },
            "server": {
                "url": client.server_url(),
                "authenticated": auth_status.as_ref().map(|a| a.authenticated).unwrap_or(false),
                "client_id": auth_status.as_ref().and_then(|a| a.client_id.clone()),
                "role": auth_status.as_ref().and_then(|a| a.claims.as_ref().map(|c| c.role.to_string())),
            },
            "ai_model": {
                "endpoint_url": llm_prefs.endpoint_url,
                "model": llm_prefs.model,
                "reasoning_effort": llm_prefs.reasoning_effort,
                "local_endpoint_reachable": local_llm_reachable,
            },
            "tracked_jobs": {
                "total": jobs.len(),
                "active": active_jobs,
            },
            "paths": {
                "database": db_path.display().to_string(),
                "artifacts": artifacts_root.display().to_string(),
            }
        });
        writeln!(out, "{}", serde_json::to_string_pretty(&payload)?)?;
        return Ok(EXIT_OK);
    }

    writeln!(out, "Testflinger Desktop Status")?;
    writeln!(out, "--------------------------")?;
    if web_running {
        let pid_str = web_pid.map(|p| format!(", pid {p}")).unwrap_or_default();
        writeln!(
            out,
            "Web Dashboard : running at http://{web_host}:{web_port}{pid_str} ({web_note})"
        )?;
    } else {
        writeln!(out, "Web Dashboard : stopped ({web_note})")?;
    }
    writeln!(
        out,
        "TUI / MCP     : on-demand (run `testflinger-desktop tui` or `testflinger-desktop mcp`)"
    )?;
    match &auth_status {
        Some(a) if a.authenticated => {
            let who = a.client_id.as_deref().unwrap_or("authenticated");
            let role = a
                .claims
                .as_ref()
                .map(|c| format!(" ({})", c.role))
                .unwrap_or_default();
            writeln!(
                out,
                "Server & Auth : {} — signed in as {who}{role}",
                client.server_url()
            )?;
        }
        _ => {
            writeln!(
                out,
                "Server & Auth : {} — not signed in",
                client.server_url()
            )?;
        }
    }
    let model_label = llm_prefs.model.as_deref().unwrap_or("Built-in assistant");
    let effort_label = llm_prefs.reasoning_effort.as_deref().unwrap_or("default");
    let llm_reach = match local_llm_reachable {
        Some(true) => " [local endpoint reachable]",
        Some(false) => " [local endpoint not running]",
        None => "",
    };
    if let Some(url) = llm_prefs.endpoint_url.as_deref() {
        writeln!(
            out,
            "AI Model      : {model_label} (effort: {effort_label}) via {url}{llm_reach}"
        )?;
    } else {
        writeln!(
            out,
            "AI Model      : {model_label} (effort: {effort_label})"
        )?;
    }
    writeln!(
        out,
        "Tracked Jobs  : {} total ({} active)",
        jobs.len(),
        active_jobs
    )?;
    writeln!(out, "Database      : {}", db_path.display())?;
    Ok(EXIT_OK)
}
