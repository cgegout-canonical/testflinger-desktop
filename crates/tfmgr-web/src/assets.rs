//! Embedded self-contained single-page dashboard HTML/CSS/JS (zero external CDN).

/// Embedded HTML for the local `tfmgr` web dashboard.
pub const INDEX_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>tfmgr — Local Testflinger Dashboard</title>
  <style>
    :root { --bg: #11161d; --panel: #1a222d; --fg: #e6edf3; --muted: #8b949e; --accent: #e95420; --ok: #2ea043; --warn: #d29922; --err: #f85149; --border: #30363d; }
    * { box-sizing: border-box; }
    body { margin: 0; font-family: ui-sans-serif, system-ui, sans-serif; background: var(--bg); color: var(--fg); }
    header { display: flex; justify-content: space-between; align-items: center; padding: 12px 20px; background: var(--panel); border-bottom: 1px solid var(--border); }
    header h1 { margin: 0; font-size: 1.1rem; color: var(--accent); }
    nav { display: flex; gap: 8px; padding: 10px 20px; background: #151b23; border-bottom: 1px solid var(--border); flex-wrap: wrap; }
    nav button { background: var(--panel); color: var(--fg); border: 1px solid var(--border); padding: 6px 12px; border-radius: 6px; cursor: pointer; }
    nav button.active { border-color: var(--accent); color: #fff; background: #2d1e1a; }
    main { padding: 20px; max-width: 1200px; margin: 0 auto; }
    section { display: none; }
    section.active { display: block; }
    .card { background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 16px; margin-bottom: 16px; }
    pre { background: #0d1117; padding: 12px; border-radius: 6px; overflow: auto; max-height: 360px; font-size: 0.85rem; }
    table { width: 100%; border-collapse: collapse; font-size: 0.9rem; }
    th, td { text-align: left; padding: 8px; border-bottom: 1px solid var(--border); }
    textarea, input { width: 100%; background: #0d1117; color: var(--fg); border: 1px solid var(--border); border-radius: 6px; padding: 8px; margin: 6px 0; font-family: ui-monospace, monospace; }
    .btn { background: var(--accent); color: #fff; border: none; padding: 8px 14px; border-radius: 6px; cursor: pointer; }
    .btn-sec { background: var(--panel); color: var(--fg); border: 1px solid var(--border); padding: 6px 10px; border-radius: 6px; cursor: pointer; }
    .muted { color: var(--muted); font-size: 0.85rem; }
  </style>
</head>
<body>
  <header>
    <h1>tfmgr — Local Testflinger Dashboard</h1>
    <div id="auth-badge" class="muted">Connecting...</div>
  </header>
  <nav>
    <button class="active" onclick="showTab('overview', this)">Overview &amp; Health</button>
    <button onclick="showTab('jobs', this)">Jobs</button>
    <button onclick="showTab('create', this)">Create Job</button>
    <button onclick="showTab('monitor', this)">Live Monitor (SSE)</button>
    <button onclick="showTab('results', this)">Results &amp; Artifacts</button>
    <button onclick="showTab('admin', this)">Admin &amp; Secrets</button>
  </nav>
  <main>
    <section id="overview" class="active">
      <div class="card">
        <h3>System Health</h3>
        <button class="btn-sec" onclick="loadHealth()">Refresh Health</button>
        <pre id="health-json">Loading...</pre>
      </div>
    </section>
    <section id="jobs">
      <div class="card">
        <h3>Tracked Jobs</h3>
        <button class="btn-sec" onclick="loadJobs()">Refresh Jobs</button>
        <table><thead><tr><th>Job ID</th><th>Queue</th><th>State</th><th>Actions</th></tr></thead><tbody id="jobs-body"></tbody></table>
      </div>
    </section>
    <section id="create">
      <div class="card">
        <h3>Submit New Job (YAML/JSON)</h3>
        <textarea id="job-yaml" rows="10">job_queue: mir-intel-noble
provision_data:
  distro: noble
test_data:
  test_cmds: |
    ssh -t ubuntu@$DEVICE_IP lsb_release -a</textarea>
        <input id="job-label" placeholder="Optional local label" />
        <button class="btn" onclick="submitJob()">Submit Job</button>
        <pre id="submit-result"></pre>
      </div>
      <div class="card">
        <h3>Upload Attachment Archive</h3>
        <input id="att-job-id" placeholder="Job UUID" />
        <input id="att-file" type="file" />
        <button class="btn-sec" onclick="uploadAttachment()">Upload Attachment</button>
        <pre id="att-result"></pre>
      </div>
    </section>
    <section id="monitor">
      <div class="card">
        <h3>Live Event Stream (SSE)</h3>
        <pre id="sse-log">Waiting for events...</pre>
      </div>
    </section>
    <section id="results">
      <div class="card">
        <h3>Job Results &amp; Artifacts</h3>
        <input id="res-job-id" placeholder="Job UUID" />
        <button class="btn-sec" onclick="loadResults()">Load Results</button>
        <button class="btn-sec" onclick="loadArtifacts()">Download / List Artifacts</button>
        <pre id="results-out"></pre>
      </div>
    </section>
    <section id="admin">
      <div class="card">
        <h3>Agent State &amp; Client Permissions</h3>
        <button class="btn-sec" onclick="loadPermissions()">Load Client Permissions</button>
        <pre id="admin-out"></pre>
      </div>
    </section>
  </main>
  <script>
    const token = new URLSearchParams(window.location.search).get('token') || '';
    const apiHeaders = () => ({ 'X-Session-Token': token, 'Content-Type': 'application/json' });
    function showTab(id, btn) {
      document.querySelectorAll('main section').forEach(s => s.classList.remove('active'));
      document.querySelectorAll('nav button').forEach(b => b.classList.remove('active'));
      document.getElementById(id).classList.add('active');
      if (btn) btn.classList.add('active');
    }
    async function loadAuth() {
      const r = await fetch('/api/auth/status', { headers: { 'X-Session-Token': token } });
      if (!r.ok) { document.getElementById('auth-badge').textContent = 'Session token missing/invalid'; return; }
      const d = await r.json();
      document.getElementById('auth-badge').textContent = `${d.server_url} | ${d.client_id || 'unauthenticated'} (${d.role || 'none'})`;
    }
    async function loadHealth() {
      const r = await fetch('/api/health/system', { headers: { 'X-Session-Token': token } });
      document.getElementById('health-json').textContent = JSON.stringify(await r.json(), null, 2);
    }
    async function loadJobs() {
      const r = await fetch('/api/jobs', { headers: { 'X-Session-Token': token } });
      const jobs = await r.json();
      const body = document.getElementById('jobs-body');
      body.innerHTML = '';
      for (const j of jobs) {
        const tr = document.createElement('tr');
        tr.innerHTML = `<td>${j.job_id}</td><td>${j.job_queue}</td><td>${j.last_state || 'unknown'}</td><td><button class="btn-sec" onclick="cancelJob('${j.job_id}')">Cancel</button></td>`;
        body.appendChild(tr);
      }
    }
    async function submitJob() {
      const yaml = document.getElementById('job-yaml').value;
      const label = document.getElementById('job-label').value || null;
      const r = await fetch('/api/jobs', { method: 'POST', headers: apiHeaders(), body: JSON.stringify({ yaml, label }) });
      document.getElementById('submit-result').textContent = JSON.stringify(await r.json(), null, 2);
      loadJobs();
    }
    async function uploadAttachment() {
      const jid = document.getElementById('att-job-id').value.trim();
      const file = document.getElementById('att-file').files[0];
      const form = new FormData();
      form.append('file', file);
      const r = await fetch(`/api/jobs/${encodeURIComponent(jid)}/attachments`, { method: 'POST', headers: { 'X-Session-Token': token }, body: form });
      document.getElementById('att-result').textContent = await r.text();
    }
    async function cancelJob(id) {
      if (!confirm('Cancel job ' + id + '?')) return;
      await fetch(`/api/jobs/${encodeURIComponent(id)}/cancel`, { method: 'POST', headers: apiHeaders() });
      loadJobs();
    }
    async function loadResults() {
      const jid = document.getElementById('res-job-id').value.trim();
      const r = await fetch(`/api/jobs/${encodeURIComponent(jid)}/results`, { headers: { 'X-Session-Token': token } });
      document.getElementById('results-out').textContent = JSON.stringify(await r.json(), null, 2);
    }
    async function loadArtifacts() {
      const jid = document.getElementById('res-job-id').value.trim();
      const r = await fetch(`/api/jobs/${encodeURIComponent(jid)}/artifacts`, { headers: { 'X-Session-Token': token } });
      document.getElementById('results-out').textContent = JSON.stringify(await r.json(), null, 2);
    }
    async function loadPermissions() {
      const r = await fetch('/api/admin/permissions', { headers: { 'X-Session-Token': token } });
      document.getElementById('admin-out').textContent = JSON.stringify(await r.json(), null, 2);
    }
    function connectSse() {
      if (!token) return;
      const es = new EventSource(`/api/events?token=${encodeURIComponent(token)}`);
      es.onmessage = (e) => {
        const pre = document.getElementById('sse-log');
        pre.textContent += '\n' + e.data;
      };
    }
    loadAuth(); loadHealth(); loadJobs(); connectSse();
  </script>
</body>
</html>
"#;
