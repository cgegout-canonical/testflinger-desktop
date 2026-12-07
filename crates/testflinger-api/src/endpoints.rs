//! Typed REST endpoint methods on [`TestflingerClient`].

use crate::auth::map_reqwest_err;
use crate::client::{TestflingerClient, check_response};
use crate::error::{ApiError, ApiResult};
use crate::types::{
    AgentData, ArtifactStream, ClientPermissions, ClientPermissionsUpdate, JobEventsResponse,
    JobIdResponse, JobResultsResponse, JobSearchQuery, JobSearchResult, JobStatusResponse,
    LogGetResponse, LogQuery, LogType, QueueJobSummary, RestrictedQueue, SecretWriteRequest,
    SecretWriteResponse,
};
use reqwest::multipart::{Form, Part};
use reqwest::{Body, Method, StatusCode};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use tokio_util::io::ReaderStream;

impl TestflingerClient {
    /// Submit a job definition (`POST /v1/job`). Never auto-retried.
    pub async fn submit_job(&self, job_json: &serde_json::Value) -> ApiResult<String> {
        let resp = self
            .send_authenticated(Method::POST, |http, base| {
                Ok(http.post(base.join("/v1/job")?).json(job_json))
            })
            .await?;
        let parsed: JobIdResponse = resp.json().await.map_err(map_reqwest_err)?;
        Ok(parsed.job_id)
    }

    /// Retrieve a job definition (`GET /v1/job/{job_id}`). Returns `None` on HTTP 204.
    pub async fn get_job(&self, job_id: &str) -> ApiResult<Option<serde_json::Value>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/job/{job_id}"))?))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let body: serde_json::Value = resp.json().await.map_err(map_reqwest_err)?;
        Ok(Some(body))
    }

    /// Stream an attachment archive from disk to `POST /v1/job/{job_id}/attachments`.
    ///
    /// Never buffers the file in memory and never auto-retries.
    pub async fn upload_attachments(
        &self,
        job_id: &str,
        archive_path: &Path,
        timeout: Duration,
    ) -> ApiResult<()> {
        let filename = archive_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("attachments.tar.gz")
            .to_owned();

        let (token, epoch) = self.auth().get_access_token().await?;
        let resp = self
            .send_attachment_once(job_id, archive_path, &filename, timeout, token.as_ref())
            .await?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            let _ = resp.bytes().await;
            let (fresh_token, _) = self.auth().refresh_if_stale(epoch).await?;
            let replay = self
                .send_attachment_once(job_id, archive_path, &filename, timeout, Some(&fresh_token))
                .await?;
            check_response(replay).await?;
            return Ok(());
        }

        check_response(resp).await?;
        Ok(())
    }

    async fn send_attachment_once(
        &self,
        job_id: &str,
        archive_path: &Path,
        filename: &str,
        timeout: Duration,
        token: Option<&crate::secret::SecretString>,
    ) -> ApiResult<reqwest::Response> {
        let file = tokio::fs::File::open(archive_path).await?;
        let file_len = file.metadata().await?.len();
        let stream = ReaderStream::new(file);
        let body = Body::wrap_stream(stream);
        let part = Part::stream_with_length(body, file_len)
            .file_name(filename.to_owned())
            .mime_str("application/x-gzip")
            .map_err(map_reqwest_err)?;
        let form = Form::new().part("file", part);

        let url = self
            .server_url()
            .join(&format!("/v1/job/{job_id}/attachments"))?;
        let mut req = self
            .http_client()
            .post(url)
            .multipart(form)
            .timeout(timeout);
        if let Some(tok) = token {
            req = req.bearer_auth(tok.expose());
        }
        req.send().await.map_err(map_reqwest_err)
    }

    /// Return a job's position in its queue (`GET /v1/job/{job_id}/position`).
    ///
    /// Returns `Ok(None)` when the server responds `410 Gone` (already started or not found).
    pub async fn get_job_position(&self, job_id: &str) -> ApiResult<Option<usize>> {
        let res = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/job/{job_id}/position"))?))
            })
            .await;

        match res {
            Ok(resp) => {
                let text = resp.text().await.map_err(map_reqwest_err)?;
                let pos = text.trim().parse::<usize>().map_err(|err| ApiError::Http {
                    status: 200,
                    message: format!("invalid queue position '{text}': {err}"),
                    error_code: None,
                    validation_details: Vec::new(),
                })?;
                Ok(Some(pos))
            }
            Err(ApiError::Http { status: 410, .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Cancel a job (`POST /v1/job/{job_id}/action` with `{"action": "cancel"}`).
    pub async fn cancel_job(&self, job_id: &str) -> ApiResult<()> {
        self.send_authenticated(Method::POST, |http, base| {
            Ok(http
                .post(base.join(&format!("/v1/job/{job_id}/action"))?)
                .json(&serde_json::json!({ "action": "cancel" })))
        })
        .await?;
        Ok(())
    }

    /// Search jobs by tags, match mode, and state (`GET /v1/job/search`).
    pub async fn search_jobs(&self, query: &JobSearchQuery) -> ApiResult<Vec<JobSearchResult>> {
        let mut pairs: Vec<(&str, String)> = Vec::new();
        for tag in &query.tags {
            pairs.push(("tags", tag.clone()));
        }
        if let Some(mode) = &query.match_mode {
            pairs.push(("match", mode.clone()));
        }
        for state in &query.states {
            pairs.push(("state", state.clone()));
        }

        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/job/search")?).query(&pairs))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(Vec::new());
        }
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Fetch lightweight job status and per-phase exit codes (`GET /v1/result/{job_id}/status`).
    pub async fn get_job_status(&self, job_id: &str) -> ApiResult<Option<JobStatusResponse>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/result/{job_id}/status"))?))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let body: JobStatusResponse = resp.json().await.map_err(map_reqwest_err)?;
        Ok(Some(body))
    }

    /// Fetch full job results including logs and exit codes (`GET /v1/result/{job_id}`).
    pub async fn get_job_results(&self, job_id: &str) -> ApiResult<Option<JobResultsResponse>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/result/{job_id}"))?))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let body: JobResultsResponse = resp.json().await.map_err(map_reqwest_err)?;
        Ok(Some(body))
    }

    /// Fetch incremental logs (`GET /v1/result/{job_id}/log/{output|serial}`).
    pub async fn get_job_logs(
        &self,
        job_id: &str,
        log_type: LogType,
        query: &LogQuery,
    ) -> ApiResult<LogGetResponse> {
        let mut pairs: Vec<(&str, String)> = Vec::new();
        if let Some(sf) = query.start_fragment {
            pairs.push(("start_fragment", sf.to_string()));
        }
        if let Some(ts) = &query.start_timestamp {
            pairs.push(("start_timestamp", ts.clone()));
        }
        if let Some(phase) = query.phase {
            pairs.push(("phase", phase.as_str().to_owned()));
        }

        let endpoint = format!("/v1/result/{job_id}/log/{}", log_type.as_str());
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&endpoint)?).query(&pairs))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Open a streaming download for job artifacts (`GET /v1/result/{job_id}/artifact`).
    ///
    /// Returns `Ok(None)` when the server responds `404 Not Found` (job has no artifacts).
    pub async fn download_artifact_stream(
        &self,
        job_id: &str,
    ) -> ApiResult<Option<ArtifactStream>> {
        let res = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/result/{job_id}/artifact"))?))
            })
            .await;

        match res {
            Ok(response) => {
                let content_length = response.content_length();
                Ok(Some(ArtifactStream {
                    content_length,
                    response,
                }))
            }
            Err(ApiError::NotFound(_)) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Retrieve structured events for a job (`GET /v1/events/job/{job_id}`).
    pub async fn get_job_events(&self, job_id: &str) -> ApiResult<JobEventsResponse> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/events/job/{job_id}"))?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List advertised queues and descriptions (`GET /v1/agents/queues`).
    pub async fn get_queues(&self) -> ApiResult<BTreeMap<String, String>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/agents/queues")?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List advertised images for a queue (`GET /v1/agents/images/{queue}`).
    pub async fn get_images(&self, queue: &str) -> ApiResult<BTreeMap<String, String>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/agents/images/{queue}"))?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List all agents and their metadata (`GET /v1/agents/data`).
    pub async fn get_all_agents(&self) -> ApiResult<Vec<AgentData>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/agents/data")?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Fetch data for a single agent (`GET /v1/agents/data/{agent}`).
    pub async fn get_agent(&self, agent_name: &str) -> ApiResult<AgentData> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/agents/data/{agent_name}"))?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Set an agent's state and operator comment (`POST /v1/agents/data/{agent}`).
    pub async fn set_agent_state(
        &self,
        agent_name: &str,
        state: &str,
        comment: &str,
    ) -> ApiResult<()> {
        self.send_authenticated(Method::POST, |http, base| {
            Ok(http
                .post(base.join(&format!("/v1/agents/data/{agent_name}"))?)
                .json(&serde_json::json!({
                    "state": state,
                    "comment": comment,
                })))
        })
        .await?;
        Ok(())
    }

    /// Fetch queue wait-time percentiles (`GET /v1/queues/wait_times`).
    pub async fn get_queue_wait_times(
        &self,
        queues: &[String],
    ) -> ApiResult<BTreeMap<String, serde_json::Value>> {
        let pairs: Vec<(&str, &str)> = queues.iter().map(|q| ("queue", q.as_str())).collect();
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/queues/wait_times")?).query(&pairs))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List agents servicing a specific queue (`GET /v1/queues/{queue}/agents`).
    pub async fn get_agents_on_queue(&self, queue: &str) -> ApiResult<Vec<AgentData>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/queues/{queue}/agents"))?))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(Vec::new());
        }
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List jobs assigned to a queue (`GET /v1/queues/{queue}/jobs`).
    pub async fn get_jobs_on_queue(&self, queue: &str) -> ApiResult<Vec<QueueJobSummary>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/queues/{queue}/jobs"))?))
            })
            .await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(Vec::new());
        }
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List restricted queues and their owners (`GET /v1/restricted-queues`).
    pub async fn get_restricted_queues(&self) -> ApiResult<Vec<RestrictedQueue>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/restricted-queues")?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// List all client permissions (`GET /v1/client-permissions`).
    pub async fn get_all_client_permissions(&self) -> ApiResult<Vec<ClientPermissions>> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join("/v1/client-permissions")?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Fetch permissions for a specific client (`GET /v1/client-permissions/{client_id}`).
    pub async fn get_client_permissions(&self, client_id: &str) -> ApiResult<ClientPermissions> {
        let resp = self
            .send_authenticated(Method::GET, |http, base| {
                Ok(http.get(base.join(&format!("/v1/client-permissions/{client_id}"))?))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Create or update client permissions (`PUT /v1/client-permissions/{client_id}`).
    pub async fn set_client_permissions(
        &self,
        client_id: &str,
        update: &ClientPermissionsUpdate,
    ) -> ApiResult<()> {
        self.send_authenticated(Method::PUT, |http, base| {
            Ok(http
                .put(base.join(&format!("/v1/client-permissions/{client_id}"))?)
                .json(update))
        })
        .await?;
        Ok(())
    }

    /// Delete a client permissions record (`DELETE /v1/client-permissions/{client_id}`).
    pub async fn delete_client_permissions(&self, client_id: &str) -> ApiResult<()> {
        self.send_authenticated(Method::DELETE, |http, base| {
            Ok(http.delete(base.join(&format!("/v1/client-permissions/{client_id}"))?))
        })
        .await?;
        Ok(())
    }

    /// Write a secret (`PUT /v1/secrets/{client_id}/{path}`).
    ///
    /// Never logs the request body.
    pub async fn put_secret(
        &self,
        client_id: &str,
        secret_path: &str,
        req: &SecretWriteRequest,
    ) -> ApiResult<SecretWriteResponse> {
        let mut payload = serde_json::Map::new();
        payload.insert(
            "value".to_owned(),
            serde_json::Value::String(req.value.expose().to_owned()),
        );
        if req.ephemeral {
            payload.insert("ephemeral".to_owned(), serde_json::Value::Bool(true));
        } else if let Some(ttl) = req.expire_after {
            payload.insert(
                "expire_after".to_owned(),
                serde_json::Value::Number(ttl.into()),
            );
        }
        let body = serde_json::Value::Object(payload);
        let trimmed = secret_path.trim_start_matches('/');
        let endpoint = format!("/v1/secrets/{client_id}/{trimmed}");

        let resp = self
            .send_authenticated(Method::PUT, |http, base| {
                Ok(http.put(base.join(&endpoint)?).json(&body))
            })
            .await?;
        resp.json().await.map_err(map_reqwest_err)
    }

    /// Delete a secret (`DELETE /v1/secrets/{client_id}/{path}`).
    pub async fn delete_secret(&self, client_id: &str, secret_path: &str) -> ApiResult<()> {
        let trimmed = secret_path.trim_start_matches('/');
        let endpoint = format!("/v1/secrets/{client_id}/{trimmed}");
        self.send_authenticated(Method::DELETE, |http, base| {
            Ok(http.delete(base.join(&endpoint)?))
        })
        .await?;
        Ok(())
    }
}
