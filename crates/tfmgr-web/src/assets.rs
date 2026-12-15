//! Embedded self-contained single-page dashboard HTML/CSS/JS (zero external CDN,
//! zero raw YAML/JSON shown to the user).

/// Embedded Canonical-branded SVG logo for browser tab favicon and header mark.
pub const FAVICON_SVG: &str = include_str!("../../../assets/logo.svg");

/// Embedded HTML for the local `tfmgr` web dashboard.
pub const INDEX_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Testflinger Desktop — Local Control Panel</title>
  <link rel="icon" type="image/svg+xml" href="/favicon.svg" />
  <link rel="alternate icon" type="image/svg+xml" href="/favicon.ico" />
  <style>
    :root {
      --bg: #f6f7f9;
      --surface: #ffffff;
      --surface-soft: #f0f2f5;
      --fg: #1b222c;
      --muted: #5a6573;
      --accent: #e95420;
      --accent-hover: #d14514;
      --accent-soft: #fff1eb;
      --ok: #1f7a3f;
      --ok-bg: #e7f6ec;
      --warn: #9a6700;
      --warn-bg: #fff8db;
      --err: #c62828;
      --err-bg: #fdecec;
      --info: #1565c0;
      --info-bg: #e8f1fc;
      --border: #dce1e7;
      --radius: 10px;
      --shadow: 0 2px 8px rgba(16, 24, 40, 0.06);
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      font-family: "Ubuntu", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      background: var(--bg);
      color: var(--fg);
      line-height: 1.5;
    }
    header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 14px 24px;
      background: #2c001e;
      color: #fff;
      flex-wrap: wrap;
      gap: 12px;
    }
    .brand { display: flex; align-items: center; gap: 10px; }
    .brand-dot { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); display: inline-block; }
    header h1 { margin: 0; font-size: 1.15rem; font-weight: 600; letter-spacing: 0.01em; }
    .header-meta { font-size: 0.88rem; color: #e2d8df; display: flex; align-items: center; gap: 10px; }
    nav {
      display: flex;
      gap: 6px;
      padding: 10px 24px;
      background: var(--surface);
      border-bottom: 1px solid var(--border);
      flex-wrap: wrap;
      position: sticky;
      top: 0;
      z-index: 10;
    }
    nav button {
      background: transparent;
      color: var(--muted);
      border: 1px solid transparent;
      padding: 8px 14px;
      border-radius: 8px;
      cursor: pointer;
      font-size: 0.92rem;
      font-weight: 500;
      transition: all 0.15s ease;
    }
    nav button:hover { background: var(--surface-soft); color: var(--fg); }
    nav button.active {
      background: var(--accent-soft);
      color: var(--accent);
      border-color: #f7c5b2;
      font-weight: 600;
    }
    main { padding: 24px; max-width: 1140px; margin: 0 auto; }
    section { display: none; }
    section.active { display: block; }
    .guide-banner {
      background: linear-gradient(135deg, #fff5f0 0%, #ffffff 100%);
      border: 1px solid #f5cbb9;
      border-radius: var(--radius);
      padding: 16px 20px;
      margin-bottom: 20px;
      display: flex;
      justify-content: space-between;
      align-items: flex-start;
      gap: 16px;
    }
    .guide-steps { display: flex; gap: 18px; flex-wrap: wrap; margin-top: 8px; font-size: 0.9rem; }
    .guide-step strong { color: var(--accent); }
    .grid-4 {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
      gap: 14px;
      margin-bottom: 20px;
    }
    .kpi {
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      padding: 16px;
      box-shadow: var(--shadow);
    }
    .kpi-label { font-size: 0.82rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }
    .kpi-value { font-size: 1.5rem; font-weight: 700; margin: 6px 0 4px; }
    .kpi-sub { font-size: 0.84rem; color: var(--muted); }
    .card {
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      padding: 20px;
      margin-bottom: 18px;
      box-shadow: var(--shadow);
    }
    .card-header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 12px;
      margin-bottom: 12px;
      flex-wrap: wrap;
    }
    .card h2, .card h3 { margin: 0; font-size: 1.08rem; }
    .muted { color: var(--muted); font-size: 0.88rem; }
    .pill {
      display: inline-block;
      padding: 3px 10px;
      border-radius: 999px;
      font-size: 0.78rem;
      font-weight: 600;
    }
    .pill-ok { background: var(--ok-bg); color: var(--ok); }
    .pill-warn { background: var(--warn-bg); color: var(--warn); }
    .pill-err { background: var(--err-bg); color: var(--err); }
    .pill-info { background: var(--info-bg); color: var(--info); }
    .pill-muted { background: var(--surface-soft); color: var(--muted); }
    .alert {
      padding: 12px 14px;
      border-radius: 8px;
      margin-bottom: 10px;
      font-size: 0.9rem;
      border: 1px solid transparent;
    }
    .alert-ok { background: var(--ok-bg); color: var(--ok); border-color: #b7e4c7; }
    .alert-warn { background: var(--warn-bg); color: var(--warn); border-color: #f3d98b; }
    .alert-err { background: var(--err-bg); color: var(--err); border-color: #f5b7b7; }
    .alert-info { background: var(--info-bg); color: var(--info); border-color: #bad4f5; }
    table { width: 100%; border-collapse: collapse; font-size: 0.9rem; }
    th, td { text-align: left; padding: 10px 12px; border-bottom: 1px solid var(--border); }
    th { font-size: 0.8rem; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); background: var(--surface-soft); }
    tr:hover td { background: #fafbfc; }
    .field { margin-bottom: 16px; min-width: 0; }
    .field label { display: block; font-weight: 600; font-size: 0.92rem; margin-bottom: 4px; }
    .field .help { font-size: 0.83rem; color: var(--muted); margin: 0 0 6px; overflow-wrap: anywhere; }
    code { overflow-wrap: anywhere; word-break: break-word; }
    input[type="text"], input[type="number"], input[type="password"], select, textarea {
      width: 100%;
      padding: 9px 12px;
      border: 1px solid var(--border);
      border-radius: 8px;
      font-size: 0.93rem;
      font-family: inherit;
      background: #fff;
      color: var(--fg);
    }
    textarea { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.88rem; }
    input:focus, select:focus, textarea:focus {
      outline: none;
      border-color: var(--accent);
      box-shadow: 0 0 0 3px rgba(233, 84, 32, 0.14);
    }
    .row-2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 16px; }
    .chips { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 8px; }
    .chip {
      background: var(--surface-soft);
      border: 1px solid var(--border);
      color: var(--fg);
      padding: 5px 11px;
      border-radius: 999px;
      font-size: 0.82rem;
      cursor: pointer;
    }
    .chip:hover { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
    .btn {
      background: var(--accent);
      color: #fff;
      border: none;
      padding: 10px 18px;
      border-radius: 8px;
      font-size: 0.93rem;
      font-weight: 600;
      cursor: pointer;
    }
    .btn:hover { background: var(--accent-hover); }
    .btn-sec {
      background: var(--surface);
      color: var(--fg);
      border: 1px solid var(--border);
      padding: 7px 12px;
      border-radius: 8px;
      font-size: 0.86rem;
      font-weight: 500;
      cursor: pointer;
    }
    .btn-sec:hover { background: var(--surface-soft); }
    .btn-danger {
      background: var(--err-bg);
      color: var(--err);
      border: 1px solid #f5b7b7;
      padding: 6px 10px;
      border-radius: 8px;
      font-size: 0.84rem;
      font-weight: 600;
      cursor: pointer;
    }
    details {
      border: 1px solid var(--border);
      border-radius: 8px;
      padding: 10px 14px;
      margin-bottom: 14px;
      background: #fafbfc;
    }
    details summary { cursor: pointer; font-weight: 600; font-size: 0.92rem; }
    .log-box {
      background: #161b22;
      color: #e6edf3;
      padding: 14px;
      border-radius: 8px;
      font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      font-size: 0.84rem;
      white-space: pre-wrap;
      max-height: 360px;
      overflow-y: auto;
    }
    .timeline { display: flex; gap: 8px; flex-wrap: wrap; margin: 12px 0; }
    .step-badge {
      padding: 6px 12px;
      border-radius: 8px;
      border: 1px solid var(--border);
      background: var(--surface-soft);
      font-size: 0.84rem;
      font-weight: 600;
      color: var(--muted);
    }
    .step-badge.done { background: var(--ok-bg); color: var(--ok); border-color: #b7e4c7; }
    .step-badge.active { background: var(--info-bg); color: var(--info); border-color: #bad4f5; }
    .step-badge.fail { background: var(--err-bg); color: var(--err); border-color: #f5b7b7; }
    .checkbox-row { display: flex; align-items: center; gap: 8px; margin: 8px 0; }
    .checkbox-row input { width: auto; }
    .hidden { display: none !important; }
    .empty-state { text-align: center; padding: 28px 16px; color: var(--muted); }
    .app-shell {
      display: flex;
      min-height: calc(100vh - 54px);
    }
    .assistant-pane {
      width: 360px;
      min-width: 320px;
      max-width: 420px;
      background: #161b22;
      color: #e6edf3;
      border-right: 1px solid #30363d;
      display: flex;
      flex-direction: column;
      height: calc(100vh - 54px);
      position: sticky;
      top: 0;
      flex-shrink: 0;
    }
    .assistant-header {
      padding: 12px 14px;
      border-bottom: 1px solid #30363d;
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 8px;
    }
    .assistant-header h2 { margin: 0; font-size: 0.96rem; color: #fff; }
    .assistant-settings {
      padding: 10px 14px;
      border-bottom: 1px solid #30363d;
      background: #0d1117;
      font-size: 0.82rem;
    }
    .assistant-settings input {
      background: #161b22;
      color: #e6edf3;
      border: 1px solid #30363d;
      padding: 6px 8px;
      font-size: 0.82rem;
      margin-bottom: 6px;
    }
    .assistant-chips {
      padding: 8px 12px;
      border-bottom: 1px solid #30363d;
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }
    .assistant-chip {
      background: #21262d;
      color: #c9d1d9;
      border: 1px solid #30363d;
      border-radius: 999px;
      padding: 4px 9px;
      font-size: 0.76rem;
      cursor: pointer;
    }
    .assistant-chip:hover { border-color: var(--accent); color: #fff; }
    .assistant-messages {
      flex: 1;
      overflow-y: auto;
      padding: 12px;
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      font-size: 0.83rem;
    }
    .msg {
      padding: 9px 11px;
      border-radius: 8px;
      white-space: pre-wrap;
      line-height: 1.45;
    }
    .msg-user { background: #2d1e1a; border: 1px solid #5c3123; color: #ffdcd0; align-self: flex-end; max-width: 92%; }
    .msg-bot { background: #0d1117; border: 1px solid #30363d; color: #e6edf3; align-self: flex-start; max-width: 96%; }
    .assistant-input {
      padding: 10px 12px;
      border-top: 1px solid #30363d;
      display: flex;
      gap: 8px;
      background: #0d1117;
    }
    .assistant-input input {
      flex: 1;
      background: #161b22;
      color: #e6edf3;
      border: 1px solid #30363d;
      border-radius: 6px;
      padding: 8px 10px;
      font-size: 0.86rem;
    }
    .workspace-area { flex: 1; min-width: 0; }
    .toggle-assistant-btn {
      background: #e95420;
      color: #fff;
      border: none;
      padding: 6px 12px;
      border-radius: 6px;
      cursor: pointer;
      font-size: 0.84rem;
      font-weight: 600;
    }
    .toggle-assistant-btn:hover { background: var(--accent-hover); }
    @media (max-width: 900px) {
      .app-shell { flex-direction: column; }
      .assistant-pane { width: 100%; max-width: none; height: 340px; position: static; }
    }
  </style>
</head>
<body>
  <header>
    <div class="brand">
      <button id="toggle-assistant-btn" class="toggle-assistant-btn" onclick="toggleAssistantPane()">Hide Assistant TUI</button>
      <img src="/favicon.svg" alt="Testflinger Desktop logo" width="28" height="28" style="border-radius:6px; display:block;" />
      <h1>Testflinger Desktop</h1>
    </div>
    <div id="auth-badge" class="header-meta">Connecting to server...</div>
  </header>
  <div id="auth-login-banner" class="hidden" style="background:#fff8db; border-bottom:1px solid #e6d08a; padding:10px 24px; font-size:0.9rem; display:flex; align-items:center; justify-content:space-between; gap:12px; flex-wrap:wrap; color:#1b222c;"></div>

  <div class="app-shell">
    <aside id="assistant-pane" class="assistant-pane">
      <div class="assistant-header">
        <div>
          <h2>Plain-Text / LLM Assistant</h2>
          <div style="font-size:0.74rem; color:#8b949e;">Available on every screen</div>
        </div>
        <button class="assistant-chip" onclick="showTab('settings')">Model Settings &rarr;</button>
      </div>
      <div class="assistant-settings" style="display:flex; gap:6px; align-items:center;">
        <select id="a-llm-model" title="Model (synced with Settings)" onchange="syncAssistantModelBar()" style="flex:1; background:#161b22; color:#e6edf3; border:1px solid #30363d; padding:5px 7px; font-size:0.78rem;">
          <option value="">Built-in / Default</option>
          <option value="gemini-2.5-flash">gemini-2.5-flash (Google Gemini)</option>
          <option value="gemini-2.5-pro">gemini-2.5-pro (Google Gemini)</option>
          <option value="google/gemini-2.5-flash">google/gemini-2.5-flash (OpenRouter)</option>
          <option value="openai/gpt-4o-mini">openai/gpt-4o-mini (OpenRouter)</option>
          <option value="gpt-4o-mini">gpt-4o-mini (OpenAI)</option>
          <option value="o3-mini">o3-mini (OpenAI)</option>
          <option value="smollm3-3b">smollm3-3b (SmolLM3 Inference Snap)</option>
        </select>
        <select id="a-llm-effort" title="Reasoning Effort (synced with Settings)" onchange="syncAssistantModelBar()" style="width:110px; background:#161b22; color:#e6edf3; border:1px solid #30363d; padding:5px 7px; font-size:0.78rem;">
          <option value="">Effort: Auto</option>
          <option value="low">Effort: Low</option>
          <option value="medium">Effort: Med</option>
          <option value="high">Effort: High</option>
        </select>
      </div>
      <div class="assistant-chips">
        <button class="assistant-chip" onclick="quickAsk('Check system health')">System health</button>
        <button class="assistant-chip" onclick="quickAsk('Find ready intel queues')">Ready Intel queues</button>
        <button class="assistant-chip" onclick="quickAsk('Prepare a noble job on mir-intel-noble')">New Noble job</button>
        <button class="assistant-chip" onclick="quickAsk('List my jobs')">My jobs</button>
      </div>
      <div id="assistant-messages" class="assistant-messages">
        <div class="msg msg-bot">Hi! Ask me in plain English to check system health, find available devices, prepare a test job, or inspect your jobs.</div>
      </div>
      <div class="assistant-input">
        <input id="assistant-text" type="text" placeholder="Ask in plain English..." onkeydown="if(event.key==='Enter') sendAssistantMsg()" />
        <button class="btn" style="padding:7px 12px; font-size:0.84rem;" onclick="sendAssistantMsg()">Send</button>
      </div>
    </aside>

    <div class="workspace-area">
  <nav>
    <button class="active" data-tab="tutorial" onclick="showTab('tutorial', this)">Start Here</button>
    <button data-tab="overview" onclick="showTab('overview', this)">Overview &amp; Health</button>
    <button data-tab="devices" onclick="showTab('devices', this)">Devices</button>
    <button data-tab="create" onclick="showTab('create', this)">+ New Test Job</button>
    <button data-tab="jobs" onclick="showTab('jobs', this)">My Jobs</button>
    <button data-tab="monitor" onclick="showTab('monitor', this)">Live Monitor</button>
    <button data-tab="results" onclick="showTab('results', this)">Results &amp; Files</button>
    <button data-tab="settings" onclick="showTab('settings', this)">Settings</button>
    <button data-tab="agents-mcp" onclick="showTab('agents-mcp', this)">Agents &amp; MCP</button>
  </nav>

  <main>
    <!-- TAB 0: START HERE / TUTORIAL -->
    <section id="tutorial" class="active">
      <div class="card" style="background: linear-gradient(135deg, #fff5f0 0%, #ffffff 100%); border-color: #f5cbb9;">
        <h2>Welcome to Testflinger Desktop — Quick Tutorial</h2>
        <p class="muted" style="font-size:0.95rem; color: var(--fg);">
          Testflinger Desktop lets you test software or reserve real lab hardware in minutes — using plain-English menus and buttons instead of configuration files.
        </p>
        <div class="timeline" style="margin-top:14px;">
          <button class="btn-sec" onclick="showTab('overview')">1. Check Lab Health &rarr;</button>
          <button class="btn-sec" onclick="showTab('devices')">2. Find an Available Device &rarr;</button>
          <button class="btn" style="padding:7px 14px; font-size:0.86rem;" onclick="showTab('create')">3. Start a Test Job &rarr;</button>
          <button class="btn-sec" onclick="showTab('results')">4. Inspect Results &amp; Files &rarr;</button>
        </div>
      </div>

      <div class="card">
        <h3>Tour of Every Panel</h3>
        <p class="muted">Click any button below to jump directly to that screen.</p>
        <div class="row-2" style="margin-top:14px;">
          <div class="kpi">
            <div class="kpi-label">Panel 1</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Overview &amp; Health</div>
            <p class="muted" style="margin:0 0 10px;">See at a glance if the Testflinger server is online, whether you are signed in, how many lab machines are ready right now, and any fleet warnings.</p>
            <button class="btn-sec" onclick="showTab('overview')">Open Overview &amp; Health &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 2</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Devices</div>
            <p class="muted" style="margin:0 0 10px;">Search all lab hardware by brand, GPU, CPU, touchscreen, or Ubuntu version. Check live availability and click <strong>Use This Device</strong> on any ready machine.</p>
            <button class="btn-sec" onclick="showTab('devices')">Open Devices &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 3</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">+ New Test Job</div>
            <p class="muted" style="margin:0 0 10px;">Fill in a guided form with clear explanations: pick a device queue, choose an Ubuntu version, select a starter command preset, optionally reserve for SSH, or attach a file bundle.</p>
            <button class="btn-sec" onclick="showTab('create')">Open + New Test Job &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 4</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">My Jobs</div>
            <p class="muted" style="margin:0 0 10px;">Track every job you started locally with plain-English stage badges (<em>Waiting in Queue</em>, <em>Installing OS</em>, <em>Running Tests</em>, <em>Completed</em>) and one-click Results or Cancel.</p>
            <button class="btn-sec" onclick="showTab('jobs')">Open My Jobs &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 5</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Live Monitor</div>
            <p class="muted" style="margin:0 0 10px;">Watch live updates streamed directly from the server as machines install the OS, run your commands, and finish cleanup.</p>
            <button class="btn-sec" onclick="showTab('monitor')">Open Live Monitor &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 6</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Results &amp; Files</div>
            <p class="muted" style="margin:0 0 10px;">Review step-by-step Pass/Fail cards, copy the SSH command if a device is reserved, and download or browse any artifact files produced by your job.</p>
            <button class="btn-sec" onclick="showTab('results')">Open Results &amp; Files &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 7</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Settings</div>
            <p class="muted" style="margin:0 0 10px;">Configure <strong>AI Model Settings</strong> (OpenAI-compatible endpoint, model, reasoning effort, session API key, and <em>Test Connection</em>) plus <strong>Secrets &amp; Permissions</strong>.</p>
            <button class="btn-sec" onclick="showTab('settings')">Open Settings &rarr;</button>
          </div>

          <div class="kpi">
            <div class="kpi-label">Panel 8</div>
            <div style="font-weight:700; font-size:1.02rem; margin:4px 0;">Agents &amp; MCP</div>
            <p class="muted" style="margin:0 0 10px;">Copy-paste setup instructions to connect local coding agents (<strong>Antigravity</strong>, <strong>Codex</strong>, <strong>Claude Code</strong>, <strong>OpenCode</strong>) via skills and the local <code>tfmgr mcp</code> server.</p>
            <button class="btn-sec" onclick="showTab('agents-mcp')">Open Agents &amp; MCP &rarr;</button>
          </div>
        </div>
      </div>

      <div class="card">
        <h3>Tip: Use the Left-Side Plain-Text / LLM Assistant Anytime</h3>
        <p class="muted">
          The dark panel on the left stays open across every screen (toggle it anytime with <strong>Hide / Open Assistant TUI</strong> in the top-left bar). Its Model and Reasoning Effort dropdowns stay automatically synchronized with <strong>Settings</strong> and the terminal UI (<code>tfmgr tui</code>).
        </p>
        <div class="chips" style="margin-top:10px;">
          <button type="button" class="chip" onclick="quickAsk('Check system health')">Try: "Check system health"</button>
          <button type="button" class="chip" onclick="quickAsk('Find ready intel queues')">Try: "Find ready intel queues"</button>
          <button type="button" class="chip" onclick="quickAsk('Prepare a noble job on mir-intel-noble')">Try: "Prepare a noble job on mir-intel-noble"</button>
        </div>
      </div>
    </section>

    <!-- TAB 1: OVERVIEW & HEALTH -->
    <section id="overview">
      <div class="grid-4">
        <div class="kpi">
          <div class="kpi-label">Server Connection</div>
          <div id="kpi-server" class="kpi-value">Checking...</div>
          <div id="kpi-server-sub" class="kpi-sub">Measuring response time</div>
        </div>
        <div class="kpi">
          <div class="kpi-label">Your Account</div>
          <div id="kpi-account" class="kpi-value">—</div>
          <div id="kpi-account-sub" class="kpi-sub">Checking sign-in status</div>
        </div>
        <div class="kpi">
          <div class="kpi-label">Devices Ready Now</div>
          <div id="kpi-ready" class="kpi-value">—</div>
          <div id="kpi-ready-sub" class="kpi-sub">Waiting for new jobs</div>
        </div>
        <div class="kpi">
          <div class="kpi-label">System Health</div>
          <div id="kpi-alerts" class="kpi-value">—</div>
          <div id="kpi-alerts-sub" class="kpi-sub">Active queue &amp; fleet notices</div>
        </div>
      </div>

      <div id="health-alerts"></div>

      <div class="card">
        <div class="card-header">
          <div>
            <h3>Available Device Queues</h3>
            <div class="muted">Each queue represents a group of test machines. Click <strong>Use This Device</strong> to start a test on it.</div>
          </div>
          <div style="display:flex; gap:8px; align-items:center;">
            <input id="queue-search" type="text" placeholder="Filter devices (e.g. intel, noble)..." style="width:240px;" oninput="renderQueuesTable()" />
            <button class="btn-sec" onclick="loadHealth()">Refresh</button>
          </div>
        </div>
        <div style="overflow-x:auto;">
          <table>
            <thead>
              <tr>
                <th>Device Queue</th>
                <th>Ready</th>
                <th>In Use</th>
                <th>Offline</th>
                <th>Waiting Jobs</th>
                <th>Status</th>
                <th>Action</th>
              </tr>
            </thead>
            <tbody id="queues-body">
              <tr><td colspan="7" class="empty-state">Loading available devices...</td></tr>
            </tbody>
          </table>
        </div>
      </div>

      <div id="offline-card" class="card hidden">
        <h3>Offline Devices</h3>
        <p class="muted">These machines are currently offline or under maintenance.</p>
        <table>
          <thead><tr><th>Device Name</th><th>Operator Note</th></tr></thead>
          <tbody id="offline-body"></tbody>
        </table>
      </div>
    </section>

    <!-- TAB 1B: DEVICES EXPLORER -->
    <section id="devices">
      <div class="card">
        <div class="card-header">
          <div>
            <h2>Lab Devices &amp; Capabilities Explorer</h2>
            <div class="muted">Search all lab machines by hardware feature, GPU, CPU, brand, OS queue, or location. Click <strong>Use This Device</strong> on any available machine to start a test on it.</div>
          </div>
          <button class="btn-sec" onclick="loadDevices()">Refresh Devices</button>
        </div>

        <div class="row-2" style="margin-bottom:10px;">
          <div class="field" style="margin-bottom:0;">
            <label for="dev-search">Search Features, Capabilities, or Device Name</label>
            <input id="dev-search" type="text" placeholder="e.g. nvidia gpu, intel noble, dell touchscreen, rpi..." oninput="resetDevicePageAndRender()" />
          </div>
          <div class="row-2" style="gap:10px;">
            <div class="field" style="margin-bottom:0;">
              <label for="dev-avail">Availability</label>
              <select id="dev-avail" onchange="resetDevicePageAndRender()">
                <option value="all">All Devices</option>
                <option value="available" selected>Available Now (Ready)</option>
                <option value="busy">Currently Busy</option>
                <option value="offline">Offline</option>
              </select>
            </div>
            <div class="field" style="margin-bottom:0;">
              <label for="dev-prov">Provisioning Type</label>
              <select id="dev-prov" onchange="resetDevicePageAndRender()">
                <option value="">All Types</option>
              </select>
            </div>
          </div>
        </div>

        <div class="chips" style="margin-bottom:12px;">
          <button type="button" class="chip" onclick="setDeviceFeature('')">All Features</button>
          <button type="button" class="chip" onclick="setDeviceFeature('intel')">Intel</button>
          <button type="button" class="chip" onclick="setDeviceFeature('amd')">AMD</button>
          <button type="button" class="chip" onclick="setDeviceFeature('nvidia')">NVIDIA / GPU</button>
          <button type="button" class="chip" onclick="setDeviceFeature('jetson')">Jetson / ARM</button>
          <button type="button" class="chip" onclick="setDeviceFeature('dell')">Dell</button>
          <button type="button" class="chip" onclick="setDeviceFeature('hp')">HP</button>
          <button type="button" class="chip" onclick="setDeviceFeature('touchscreen')">Touchscreen</button>
          <button type="button" class="chip" onclick="setDeviceFeature('noble')">Ubuntu Noble</button>
          <button type="button" class="chip" onclick="setDeviceFeature('confidential')">Confidential Computing</button>
        </div>

        <div id="dev-summary" class="muted" style="margin-bottom:10px;">Loading devices...</div>

        <div style="overflow-x:auto;">
          <table>
            <thead>
              <tr>
                <th>Device &amp; Info</th>
                <th>Capabilities &amp; Features</th>
                <th>Type</th>
                <th>Availability</th>
                <th>Action</th>
              </tr>
            </thead>
            <tbody id="devices-body">
              <tr><td colspan="5" class="empty-state">Loading lab devices...</td></tr>
            </tbody>
          </table>
        </div>
        <div id="dev-more-wrap" style="text-align:center; margin-top:14px;" class="hidden">
          <button class="btn-sec" onclick="showMoreDevices()">Show More Devices</button>
        </div>
      </div>
    </section>

    <!-- TAB 2: NEW TEST JOB -->
    <section id="create">
      <div class="card">
        <h2>Start a New Test Job</h2>
        <p class="muted">Fill in the plain-English parameters below. Testflinger will automatically reserve a matching machine, install the OS, run your commands, and collect the results.</p>

        <div id="submit-feedback"></div>

        <div class="row-2">
          <div class="field">
            <label for="f-label">Job Name</label>
            <p class="help">A friendly label to help you recognize this run later (for example: <em>Ubuntu 24.04 smoke test</em>).</p>
            <input id="f-label" type="text" placeholder="e.g. Ubuntu 24.04 smoke check" />
          </div>

          <div class="field">
            <label for="f-queue">Target Device Queue *</label>
            <p class="help">Which group of lab machines should run this test. Filter by keyword or pick directly from the dropdown.</p>
            <input id="f-queue-filter" type="text" placeholder="Filter queue list (e.g. intel, noble, dell)..." oninput="populateQueueDropdown()" style="margin-bottom:6px;" />
            <select id="f-queue" onchange="onQueueSelected()">
              <option value="">Loading available device queues...</option>
            </select>
          </div>
        </div>

        <div class="row-2">
          <div class="field">
            <label for="f-distro">Operating System to Install</label>
            <p class="help">The Ubuntu version installed cleanly on the machine before your test starts.</p>
            <select id="f-distro">
              <option value="noble">Ubuntu 24.04 LTS (Noble Numbat) — Recommended</option>
              <option value="jammy">Ubuntu 22.04 LTS (Jammy Jellyfish)</option>
              <option value="focal">Ubuntu 20.04 LTS (Focal Fossa)</option>
              <option value="">Use device default / no OS specified</option>
            </select>
            <div class="checkbox-row">
              <input id="f-skip-prov" type="checkbox" onchange="toggleProvisionSelect()" />
              <label for="f-skip-prov" style="margin:0; font-weight:400;">Skip OS reinstall (use whatever is currently on the device)</label>
            </div>
          </div>

          <div class="field">
            <label for="f-tags">Tags (Optional)</label>
            <p class="help">Short comma-separated keywords to group or search your runs later (e.g. <em>weekly, hardware, audio</em>).</p>
            <input id="f-tags" type="text" placeholder="e.g. smoke, weekly" />
          </div>
        </div>

        <div class="field">
          <label for="f-cmds">What Should Run on the Machine</label>
          <p class="help">Pick a quick starter template or type the commands you want executed on the test machine once it boots.</p>
          <div class="chips">
            <button type="button" class="chip" onclick="applyPreset('lsb')">Check Ubuntu Version</button>
            <button type="button" class="chip" onclick="applyPreset('hw')">Hardware Summary</button>
            <button type="button" class="chip" onclick="applyPreset('net')">Network Check</button>
            <button type="button" class="chip" onclick="applyPreset('reserve')">Reserve Only (No Commands)</button>
          </div>
          <textarea id="f-cmds" rows="4">ssh -t ubuntu@$DEVICE_IP lsb_release -a</textarea>
        </div>

        <details>
          <summary>Optional Settings: Reserve Machine for SSH &amp; Time Limits</summary>
          <div style="margin-top:12px;">
            <div class="checkbox-row">
              <input id="f-reserve" type="checkbox" onchange="toggleReserveFields()" />
              <label for="f-reserve" style="margin:0;">Keep the machine reserved after testing so I can connect over SSH</label>
            </div>
            <div id="reserve-fields" class="row-2 hidden" style="margin-top:10px;">
              <div class="field">
                <label for="f-ssh-keys">Launchpad or GitHub Username for SSH Access</label>
                <p class="help">Format: <code>lp:username</code> or <code>gh:username</code> (comma-separated for multiple users).</p>
                <input id="f-ssh-keys" type="text" placeholder="e.g. lp:yourname" />
              </div>
              <div class="field">
                <label for="f-reserve-mins">Reservation Duration (minutes)</label>
                <p class="help">How long the machine stays reserved for you before being released automatically.</p>
                <input id="f-reserve-mins" type="number" min="5" max="480" value="60" />
              </div>
            </div>
            <div class="row-2" style="margin-top:10px;">
              <div class="field">
                <label for="f-timeout-mins">Maximum Total Run Time (minutes)</label>
                <p class="help">Safety limit before Testflinger stops the job automatically. Leave blank for server default.</p>
                <input id="f-timeout-mins" type="number" min="5" max="1440" placeholder="Default (server setting)" />
              </div>
              <div class="field">
                <label for="f-att-file">Attach a Bundle of Test Files (Optional)</label>
                <p class="help">Optional <code>.tar.gz</code> archive uploaded right after the job is created.</p>
                <input id="f-att-file" type="file" accept=".gz,.tgz,.tar.gz" />
              </div>
            </div>
          </div>
        </details>

        <div style="display:flex; gap:10px; align-items:center;">
          <button class="btn" onclick="submitGuidedJob()">Start Test Job</button>
          <span id="submit-spinner" class="muted hidden">Submitting job to Testflinger...</span>
        </div>
      </div>
    </section>

    <!-- TAB 3: MY JOBS -->
    <section id="jobs">
      <div class="card">
        <div class="card-header">
          <div>
            <h3>My Tracked Jobs</h3>
            <div class="muted">Every job you submit or track is saved locally so you can return to its results anytime.</div>
          </div>
          <button class="btn-sec" onclick="loadJobs()">Refresh List</button>
        </div>
        <div style="overflow-x:auto;">
          <table>
            <thead>
              <tr>
                <th>Job Name / ID</th>
                <th>Device Queue</th>
                <th>Current Stage</th>
                <th>Assigned Machine</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody id="jobs-body">
              <tr><td colspan="5" class="empty-state">Loading your jobs...</td></tr>
            </tbody>
          </table>
        </div>
      </div>
    </section>

    <!-- TAB 4: LIVE MONITOR -->
    <section id="monitor">
      <div class="card">
        <div class="card-header">
          <div>
            <h3>Live Activity Monitor</h3>
            <div class="muted">Real-time updates streamed directly from the server as your test machines work.</div>
          </div>
          <span id="sse-pill" class="pill pill-info">Connecting...</span>
        </div>
        <div id="monitor-timeline" class="timeline">
          <span class="step-badge">1. Setup</span>
          <span class="step-badge">2. Install OS</span>
          <span class="step-badge">3. Run Tests</span>
          <span class="step-badge">4. Cleanup</span>
        </div>
        <div id="sse-log" class="log-box">Waiting for live job activity... Submit a job or refresh health to see live updates here.</div>
      </div>
    </section>

    <!-- TAB 5: RESULTS & FILES -->
    <section id="results">
      <div class="card">
        <h3>Inspect Job Results &amp; Saved Files</h3>
        <p class="muted">Select one of your tracked jobs (or paste any Testflinger Job ID) to view plain-English outcomes, logs, and downloaded files.</p>
        <div class="row-2">
          <div class="field">
            <label for="res-job-select">Choose a Tracked Job</label>
            <select id="res-job-select" onchange="document.getElementById('res-job-id').value = this.value; if(this.value) loadResults();">
              <option value="">— Select from your jobs —</option>
            </select>
          </div>
          <div class="field">
            <label for="res-job-id">Or Enter Any Job ID</label>
            <input id="res-job-id" type="text" placeholder="Paste a Testflinger Job UUID..." />
          </div>
        </div>
        <div style="display:flex; gap:10px; flex-wrap:wrap; margin-bottom:16px;">
          <button class="btn" onclick="loadResults()">View Results</button>
          <button class="btn-sec" onclick="loadArtifacts()">Download &amp; List Saved Files</button>
        </div>

        <div id="results-summary"></div>
        <div id="results-phases"></div>
        <div id="artifacts-panel"></div>
      </div>
    </section>

    <!-- TAB 6: SETTINGS (AI MODEL SETTINGS + SECRETS & PERMISSIONS) -->
    <section id="settings">
      <div class="card">
        <h2>AI Model Settings</h2>
        <p class="muted">Configure an optional OpenAI-compatible AI provider for the left-side Assistant panel. Click a provider preset below to fill in its endpoint and starter model, or leave blank to use the built-in Testflinger assistant.</p>
        <div class="chips" style="margin: 10px 0 14px;">
          <button type="button" class="chip" onclick="applyLlmPreset('gemini')">Use Google Gemini</button>
          <button type="button" class="chip" onclick="applyLlmPreset('openrouter')">Use OpenRouter</button>
          <button type="button" class="chip" onclick="applyLlmPreset('openai')">Use OpenAI</button>
          <button type="button" class="chip" onclick="applyLlmPreset('smollm3')">Use SmolLM3 Snap</button>
        </div>
        <div id="llm-feedback"></div>
        <div class="field">
          <label for="s-llm-url">OpenAI-Compatible Endpoint URL</label>
          <p class="help">
            Chat completions URL by provider:<br/>
            &bull; <strong>Google Gemini:</strong> <code>https://generativelanguage.googleapis.com/v1beta/openai/chat/completions</code><br/>
            &bull; <strong>OpenRouter:</strong> <code>https://openrouter.ai/api/v1/chat/completions</code><br/>
            &bull; <strong>OpenAI:</strong> <code>https://api.openai.com/v1/chat/completions</code><br/>
            &bull; <strong>SmolLM3 Inference Snap</strong> (<a href="https://snapcraft.io/smollm3" target="_blank" rel="noopener">snapcraft.io/smollm3</a>): <code>http://localhost:8366/v1/chat/completions</code>
          </p>
          <input id="s-llm-url" type="text" placeholder="Click a provider above or paste its chat completions URL..." />
        </div>
        <div class="row-2">
          <div class="field">
            <label for="s-llm-model">Model Name</label>
            <p class="help">
              Examples by provider:<br/>
              &bull; <strong>Google Gemini:</strong> <em>gemini-2.5-flash</em>, <em>gemini-2.5-pro</em><br/>
              &bull; <strong>OpenRouter:</strong> <em>google/gemini-2.5-flash</em>, <em>openai/gpt-4o-mini</em><br/>
              &bull; <strong>OpenAI:</strong> <em>gpt-4o-mini</em>, <em>o3-mini</em><br/>
              &bull; <strong>SmolLM3 Inference Snap:</strong> <em>smollm3-3b</em>
            </p>
            <input id="s-llm-model" type="text" placeholder="e.g. gemini-2.5-flash, google/gemini-2.5-flash, gpt-4o-mini..." />
          </div>
          <div class="field">
            <label for="s-llm-effort">Reasoning Effort</label>
            <p class="help">For reasoning models, controls how deeply the model thinks before replying.</p>
            <select id="s-llm-effort">
              <option value="">Default / Off</option>
              <option value="low">Low — fastest replies</option>
              <option value="medium">Medium — balanced</option>
              <option value="high">High — deepest reasoning</option>
            </select>
          </div>
        </div>
        <div class="field">
          <label for="s-llm-key">API Key (Session Memory Only)</label>
          <p class="help">Never saved to disk or shown back. Leave blank to keep the currently loaded key.</p>
          <input id="s-llm-key" type="password" placeholder="sk-... (optional for local SmolLM3 snap)" />
          <div id="llm-key-badge" class="muted" style="margin-top:4px;"></div>
        </div>
        <div style="display:flex; gap:10px; flex-wrap:wrap; align-items:center;">
          <button class="btn" onclick="saveLlmSettings(false)">Save Model Settings</button>
          <button class="btn-sec" id="test-llm-btn" onclick="testLlmSettings()">Test Connection</button>
          <button class="btn-sec" onclick="saveLlmSettings(true)">Clear Saved API Key</button>
        </div>
      </div>

      <h2 style="margin: 22px 0 12px; font-size: 1.12rem;">Secrets &amp; Permissions</h2>

      <div class="card">
        <h3>Save a Private Secret</h3>
        <p class="muted">Secrets let your test commands use passwords or API tokens without writing them inside a job. Secret values are sent securely to Testflinger and are <strong>never</strong> stored locally or shown back.</p>
        <div id="secret-feedback"></div>
        <div class="row-2">
          <div class="field">
            <label for="sec-path">Secret Name / Path</label>
            <p class="help">A short identifier you will reference in your test (e.g. <em>my-app/api-token</em>).</p>
            <input id="sec-path" type="text" placeholder="e.g. my-app/api-token" />
          </div>
          <div class="field">
            <label for="sec-val">Secret Value</label>
            <p class="help">Hidden while typing and never saved on your computer.</p>
            <input id="sec-val" type="password" placeholder="Enter secret value..." />
          </div>
        </div>
        <div class="row-2">
          <div class="field">
            <label for="sec-hours">Keep Secret For (Hours)</label>
            <p class="help">Automatic expiration time. Ignored if one-time ephemeral is checked.</p>
            <input id="sec-hours" type="number" min="1" value="24" />
          </div>
          <div class="field" style="display:flex; align-items:center; padding-top:24px;">
            <div class="checkbox-row">
              <input id="sec-ephemeral" type="checkbox" />
              <label for="sec-ephemeral" style="margin:0;">One-time ephemeral secret (expires after single use)</label>
            </div>
          </div>
        </div>
        <button class="btn" onclick="saveSecret()">Save Secret</button>
      </div>

      <div class="card">
        <div class="card-header">
          <div>
            <h3>Team Access &amp; Permissions</h3>
            <div class="muted">View who has access to restricted queues and administrative actions (requires Manager or Admin role).</div>
          </div>
          <button class="btn-sec" onclick="loadPermissions()">Load Team Permissions</button>
        </div>
        <div id="admin-feedback"></div>
        <div id="admin-table-wrap"></div>
      </div>
    </section>

    <!-- TAB 7: AGENTS & MCP -->
    <section id="agents-mcp">
      <div class="card">
        <h2>Connect Local Coding Agents (Skills &amp; Local MCP Server)</h2>
        <p class="muted">
          Let your favorite local coding assistant — <strong>Antigravity (agy)</strong>, <strong>Codex</strong>, <strong>Claude Code</strong>, or <strong>OpenCode</strong> — check lab health, submit jobs, inspect results, and manage Testflinger for you.
        </p>
        <div class="row-2" style="margin-top:12px;">
          <div class="alert alert-info" style="margin:0;">
            <strong>What are Skills?</strong><br/>
            Short playbooks stored in <code>.agents/skills/</code> that teach your coding agent the exact safe commands, workflows, and security rules for <code>tfmgr</code>.
          </div>
          <div class="alert alert-ok" style="margin:0;">
            <strong>What is the Local MCP Server?</strong><br/>
            <code>tfmgr mcp</code> runs privately on your machine over stdio so agents can query Testflinger health, queues, jobs, and results directly — without ever exposing tokens.
          </div>
        </div>
      </div>

      <div class="card">
        <h3>Choose Your Coding Agent for Step-by-Step Setup</h3>
        <p class="muted">Select the tool you use to see the exact two-step setup commands.</p>
        <div class="chips" style="margin: 10px 0 16px;">
          <button type="button" class="chip" id="agent-tab-agy" onclick="selectAgentGuide('agy')">Antigravity (agy)</button>
          <button type="button" class="chip" id="agent-tab-codex" onclick="selectAgentGuide('codex')">Codex</button>
          <button type="button" class="chip" id="agent-tab-claude" onclick="selectAgentGuide('claude')">Claude Code</button>
          <button type="button" class="chip" id="agent-tab-opencode" onclick="selectAgentGuide('opencode')">OpenCode</button>
        </div>

        <div id="agent-guide-box"></div>
      </div>

      <div class="card">
        <h3>5 Included Skills (in <code>.agents/skills/</code>)</h3>
        <p class="muted">Once installed, your agent automatically activates the right skill based on what you ask.</p>
        <table>
          <thead>
            <tr><th>Skill Name</th><th>What It Teaches Your Agent</th></tr>
          </thead>
          <tbody>
            <tr><td><strong>tfmgr-auth-and-health</strong></td><td>Signing in, switching Testflinger servers, and checking system, queue, and device health.</td></tr>
            <tr><td><strong>tfmgr-jobs</strong></td><td>Validating, submitting, tracking, monitoring live logs, cancelling, and resubmitting jobs.</td></tr>
            <tr><td><strong>tfmgr-results-artifacts</strong></td><td>Reading results, triaging failures, exporting reports, and safely extracting downloaded files.</td></tr>
            <tr><td><strong>tfmgr-admin-secrets</strong></td><td>Safely saving/deleting secrets via stdin and managing device states &amp; team permissions.</td></tr>
            <tr><td><strong>tfmgr-ui</strong></td><td>Launching and customizing the interactive TUI and this local Web Dashboard.</td></tr>
          </tbody>
        </table>
      </div>

      <div class="card">
        <h3>Local MCP Server Tools (<code>tfmgr mcp</code>)</h3>
        <p class="muted">These read-safe tools are exposed automatically when your agent launches <code>tfmgr mcp</code>.</p>
        <table>
          <thead>
            <tr><th>Tool Name</th><th>Plain-English Purpose</th></tr>
          </thead>
          <tbody>
            <tr><td><code>testflinger_server_version</code></td><td>Checks whether the Testflinger server is reachable and reports its version.</td></tr>
            <tr><td><code>testflinger_system_health</code></td><td>Returns live server latency, ready/busy/offline device counts, and queue health warnings.</td></tr>
            <tr><td><code>testflinger_list_queues</code></td><td>Lists available lab device queues and their descriptions.</td></tr>
            <tr><td><code>testflinger_list_tracked_jobs</code></td><td>Lists your locally tracked Testflinger jobs (with optional queue or state filter).</td></tr>
            <tr><td><code>testflinger_job_health</code></td><td>Evaluates current status and health classification (Passed, Failed, Degraded, Healthy) for a job.</td></tr>
            <tr><td><code>testflinger_job_results</code></td><td>Fetches per-phase exit codes, logs, and device info for a completed or running job.</td></tr>
          </tbody>
        </table>
      </div>
    </section>
  </main>
    </div>
  </div>

  <script>
    const token = new URLSearchParams(window.location.search).get('token') || '';
    const authHdr = () => ({ 'X-Session-Token': token });
    const jsonHdr = () => ({ 'X-Session-Token': token, 'Content-Type': 'application/json' });
    let cachedQueues = [];
    let cachedJobs = [];
    let cachedDevices = [];
    let deviceDisplayLimit = 60;

    function esc(s) {
      return String(s ?? '').replace(/[&<>"']/g, c => ({ '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;' }[c]));
    }

    function friendlyState(raw) {
      const map = {
        waiting: ['Waiting in Queue', 'pill-warn'],
        setup: ['Preparing Machine', 'pill-info'],
        provision: ['Installing OS', 'pill-info'],
        firmware_update: ['Updating Firmware', 'pill-info'],
        test: ['Running Tests', 'pill-info'],
        allocate: ['Allocating Devices', 'pill-info'],
        reserve: ['Reserved for SSH', 'pill-ok'],
        cleanup: ['Cleaning Up', 'pill-info'],
        complete: ['Completed', 'pill-ok'],
        completed: ['Completed', 'pill-ok'],
        cancelled: ['Cancelled', 'pill-muted'],
        failed: ['Failed', 'pill-err'],
      };
      const entry = map[(raw || '').toLowerCase()];
      if (entry) return `<span class="pill ${entry[1]}">${entry[0]}</span>`;
      return `<span class="pill pill-muted">${esc(raw || 'Pending')}</span>`;
    }

    function friendlyRole(role) {
      const map = {
        admin: 'Administrator (full access)',
        manager: 'Manager (can manage queues & agents)',
        contributor: 'Contributor (can run tests & save secrets)',
        orchestrator: 'Orchestrator',
      };
      return map[(role || '').toLowerCase()] || (role || 'Signed in');
    }

    function formatBytes(b) {
      if (b < 1024) return `${b} B`;
      if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
      return `${(b / (1024 * 1024)).toFixed(2)} MB`;
    }

    function showTab(id, btn) {
      document.querySelectorAll('main section').forEach(s => s.classList.remove('active'));
      document.querySelectorAll('nav button').forEach(b => b.classList.remove('active'));
      const sec = document.getElementById(id);
      if (sec) sec.classList.add('active');
      const targetBtn = btn || document.querySelector(`nav button[data-tab="${id}"]`);
      if (targetBtn) targetBtn.classList.add('active');
      if (id === 'jobs') loadJobs();
    }

    function pickQueueForNewJob(queueName) {
      const filterEl = document.getElementById('f-queue-filter');
      if (filterEl) filterEl.value = '';
      populateQueueDropdown(queueName);
      showTab('create');
      onQueueSelected();
    }

    async function loadAuth() {
      const r = await fetch('/api/auth/status', { headers: authHdr() });
      if (!r.ok) {
        document.getElementById('auth-badge').textContent = 'Session token required — open the URL printed by tfmgr web';
        document.getElementById('kpi-account').textContent = 'Locked';
        document.getElementById('kpi-account-sub').textContent = 'Missing session token in URL';
        return;
      }
      const d = await r.json();
      const who = d.client_id || 'Not signed in';
      const banner = document.getElementById('auth-login-banner');
      if (d.authenticated) {
        document.getElementById('auth-badge').innerHTML =
          `<span>${esc(d.server_url)}</span> <span class="pill pill-ok">${esc(who)}</span>`;
        if (banner) banner.classList.add('hidden');
      } else {
        document.getElementById('auth-badge').innerHTML =
          `<span>${esc(d.server_url)}</span> <button type="button" id="sign-in-btn" class="pill pill-warn" style="border:1px solid #d4a72c; cursor:pointer; font-weight:700;" onclick="startWebSignIn()">Sign in &rarr;</button>`;
        if (d.login_flow && d.login_flow.status === 'pending' && d.login_flow.verification_url) {
          showPendingLoginBanner(d.login_flow.user_code || '', d.login_flow.verification_url);
          ensureAuthPollLoop(300);
        }
      }
      document.getElementById('kpi-account').textContent = d.authenticated ? 'Signed In' : 'Not Signed In';
      document.getElementById('kpi-account-sub').innerHTML = d.authenticated
        ? esc(`${who} — ${friendlyRole(d.role)}`)
        : '<button type="button" onclick="startWebSignIn()" style="background:none; border:none; padding:0; color:var(--accent); font-weight:600; cursor:pointer; font-size:inherit;">Sign in with Canonical SSO (opens new tab) &rarr;</button>';
    }

    const VPN_GUIDE_URL = 'https://library.canonical.com/it/use-our-vpn';
    const VPN_HELP_HTML = `If devices or sign-in cannot be reached, your Canonical VPN is probably not active. See the <a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener" style="color:var(--accent); font-weight:700;">Canonical VPN guide</a>.`;

    function showPendingLoginBanner(userCode, verificationUrl) {
      const banner = document.getElementById('auth-login-banner');
      if (!banner) return;
      banner.classList.remove('hidden');
      banner.innerHTML =
        `<div style="display:flex; align-items:center; gap:8px; flex-wrap:wrap;">` +
        `<strong>Complete sign-in in the newly opened tab.</strong>` +
        `<span>Code: <code style="font-size:1rem; padding:2px 8px; background:#ffffff; border:1px solid #d4a72c; border-radius:4px;">${esc(userCode)}</code></span>` +
        `<button type="button" class="btn-sec" style="padding:3px 9px; font-size:0.8rem;" onclick="copyText('${esc(userCode)}', this)">Copy Code</button>` +
        `<a href="${esc(verificationUrl)}" target="_blank" rel="noopener" style="color:var(--accent); font-weight:700;">Open Sign-In Tab &rarr;</a>` +
        `</div>` +
        `<span class="muted">Waiting for Canonical SSO approval...</span>`;
    }

    let authPollTimer = null;
    function ensureAuthPollLoop(expiresInSecs) {
      if (authPollTimer) clearInterval(authPollTimer);
      const banner = document.getElementById('auth-login-banner');
      const deadline = Date.now() + ((expiresInSecs || 599) * 1000);
      authPollTimer = setInterval(async () => {
        if (Date.now() > deadline) {
          clearInterval(authPollTimer);
          authPollTimer = null;
          if (banner) {
            banner.innerHTML =
              `<span>Sign-in code expired.</span>` +
              `<button type="button" class="btn" style="padding:5px 12px; font-size:0.82rem;" onclick="startWebSignIn()">Retry Sign-In</button>`;
          }
          return;
        }
        try {
          const st = await fetch('/api/auth/status', { headers: authHdr() });
          if (st.ok) {
            const info = await st.json();
            if (info.authenticated) {
              clearInterval(authPollTimer);
              authPollTimer = null;
              await loadAuth();
              loadHealth();
              loadDevices();
              loadJobs();
              return;
            }
            if (info.login_flow && info.login_flow.status === 'failed') {
              clearInterval(authPollTimer);
              authPollTimer = null;
              if (banner) {
                banner.innerHTML =
                  `<div><span style="color:var(--err); font-weight:600;">Sign-in did not complete: ${esc(info.login_flow.error || 'unknown error')}</span> &mdash; ${VPN_HELP_HTML}</div>` +
                  `<button type="button" class="btn" style="padding:5px 12px; font-size:0.82rem;" onclick="startWebSignIn()">Retry Sign-In</button>`;
              }
            }
          }
        } catch (_) {}
      }, 2000);
    }

    async function startWebSignIn() {
      const banner = document.getElementById('auth-login-banner');
      // Open the new browser tab synchronously inside the click gesture so Chrome does not block it.
      const loginTab = window.open('about:blank', '_blank');
      if (banner) {
        banner.classList.remove('hidden');
        banner.innerHTML = '<span>Starting Canonical SSO sign-in with Testflinger...</span>';
      }
      try {
        const r = await fetch('/api/auth/login/start', {
          method: 'POST',
          headers: authHdr(),
        });
        const data = await r.json();
        if (!r.ok) {
          if (loginTab && !loginTab.closed) loginTab.close();
          if (banner) {
            banner.innerHTML =
              `<div><span style="color:var(--err); font-weight:600;">Could not start sign-in: ${esc(data.error || ('HTTP ' + r.status))}</span> &mdash; ${VPN_HELP_HTML}</div>` +
              `<div style="display:flex; gap:8px;"><button type="button" class="btn" style="padding:4px 10px; font-size:0.8rem;" onclick="startWebSignIn()">Retry</button><button type="button" class="btn-sec" style="padding:4px 10px; font-size:0.8rem;" onclick="document.getElementById('auth-login-banner').classList.add('hidden')">Dismiss</button></div>`;
          }
          return;
        }
        if (loginTab && !loginTab.closed) {
          loginTab.location.href = data.verification_url;
        }
        showPendingLoginBanner(data.user_code, data.verification_url);
        ensureAuthPollLoop(data.expires_in || 599);
      } catch (e) {
        if (loginTab && !loginTab.closed) loginTab.close();
        if (banner) {
          banner.innerHTML =
            `<div><span style="color:var(--err); font-weight:600;">Sign-in request failed: ${esc(e.message || String(e))}</span> &mdash; ${VPN_HELP_HTML}</div>` +
            `<button type="button" class="btn" style="padding:4px 10px; font-size:0.8rem;" onclick="startWebSignIn()">Retry</button>`;
        }
      }
    }

    async function loadHealth() {
      let r;
      try {
        r = await fetch('/api/health/system', { headers: authHdr() });
      } catch (_) {
        document.getElementById('kpi-server').innerHTML = '<span style="color:var(--err)">Unreachable</span>';
        document.getElementById('kpi-server-sub').innerHTML = VPN_HELP_HTML;
        document.getElementById('health-alerts').innerHTML = `<div class="alert alert-err">Cannot reach Testflinger. ${VPN_HELP_HTML}</div>`;
        return;
      }
      if (!r.ok) {
        document.getElementById('kpi-server').innerHTML = '<span style="color:var(--err)">Unreachable</span>';
        document.getElementById('kpi-server-sub').innerHTML = VPN_HELP_HTML;
        document.getElementById('health-alerts').innerHTML = `<div class="alert alert-err">Cannot read server health (HTTP ${r.status}). ${VPN_HELP_HTML}</div>`;
        return;
      }
      const h = await r.json();

      document.getElementById('kpi-server').innerHTML = h.reachable
        ? '<span style="color:var(--ok)">Online</span>'
        : '<span style="color:var(--err)">Unreachable</span>';
      document.getElementById('kpi-server-sub').innerHTML = h.reachable
        ? esc(`${h.server_version || 'Testflinger'} (${h.latency_ms ?? '?'} ms response)`)
        : `VPN may be disconnected &mdash; <a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener" style="color:var(--accent); font-weight:600;">Canonical VPN guide</a>`;

      const ready = (h.agent_state_counts && h.agent_state_counts.waiting) || 0;
      const offline = (h.offline_agents || []).length;
      const total = Object.values(h.agent_state_counts || {}).reduce((a, b) => a + b, 0);
      const busy = Math.max(0, total - ready - offline);
      document.getElementById('kpi-ready').textContent = `${ready} / ${total}`;
      document.getElementById('kpi-ready-sub').textContent = `${busy} busy, ${offline} offline`;

      const warnCount = (h.warnings || []).length;
      document.getElementById('kpi-alerts').innerHTML = warnCount === 0
        ? '<span style="color:var(--ok)">All Good</span>'
        : `<span style="color:var(--warn)">${warnCount} Notice${warnCount === 1 ? '' : 's'}</span>`;
      document.getElementById('kpi-alerts-sub').textContent = warnCount === 0
        ? 'No queue or fleet issues detected'
        : 'Review notices below before submitting';

      const alertsEl = document.getElementById('health-alerts');
      if (!h.reachable) {
        alertsEl.innerHTML = `<div class="alert alert-err"><strong>Cannot read devices from Testflinger.</strong> ${VPN_HELP_HTML}</div>`;
      } else if (warnCount === 0) {
        alertsEl.innerHTML = '<div class="alert alert-ok">Everything looks healthy. Devices are online and ready to accept test jobs.</div>';
      } else {
        alertsEl.innerHTML = h.warnings.slice(0, 6).map(w => `<div class="alert alert-warn">${esc(w)}</div>`).join('');
        if (warnCount > 6) {
          alertsEl.innerHTML += `<div class="muted" style="margin-bottom:12px;">+ ${warnCount - 6} additional queue notices (use the search box below to inspect specific devices).</div>`;
        }
      }

      cachedQueues = h.queues || [];
      populateQueueDropdown();
      renderQueuesTable();

      const offCard = document.getElementById('offline-card');
      const offBody = document.getElementById('offline-body');
      if (offline > 0) {
        offCard.classList.remove('hidden');
        offBody.innerHTML = h.offline_agents.map(a =>
          `<tr><td><strong>${esc(a.name)}</strong></td><td>${esc(a.comment || 'No note provided')}</td></tr>`
        ).join('');
      } else {
        offCard.classList.add('hidden');
      }
    }

    function populateQueueDropdown(preselect) {
      const sel = document.getElementById('f-queue');
      if (!sel) return;
      const current = preselect !== undefined ? preselect : sel.value;
      const term = ((document.getElementById('f-queue-filter') || {}).value || '').trim().toLowerCase();

      const matches = cachedQueues.filter(q => !term || q.queue.toLowerCase().includes(term));
      const ready = matches.filter(q => q.available_agents > 0).sort((a, b) => b.available_agents - a.available_agents);
      const other = matches.filter(q => q.available_agents === 0).sort((a, b) => a.queue.localeCompare(b.queue));

      if (matches.length === 0) {
        sel.innerHTML = '<option value="">No matching device queues found</option>';
        return;
      }

      let html = '<option value="">— Select a device queue —</option>';
      if (ready.length > 0) {
        html += '<optgroup label="Ready Now (Available Devices)">' +
          ready.map(q => `<option value="${esc(q.queue)}">${esc(q.queue)} — ${q.available_agents} ready</option>`).join('') +
          '</optgroup>';
      }
      if (other.length > 0) {
        html += '<optgroup label="Currently Busy or Offline">' +
          other.map(q => `<option value="${esc(q.queue)}">${esc(q.queue)} (${q.busy_agents} busy, ${q.offline_agents} offline)</option>`).join('') +
          '</optgroup>';
      }
      sel.innerHTML = html;

      if (current) {
        if (![...sel.options].some(o => o.value === current)) {
          const opt = document.createElement('option');
          opt.value = current;
          opt.textContent = current;
          sel.appendChild(opt);
        }
        sel.value = current;
      }
    }

    function renderQueuesTable() {
      const term = (document.getElementById('queue-search').value || '').trim().toLowerCase();
      const body = document.getElementById('queues-body');
      const filtered = cachedQueues
        .filter(q => !term || q.queue.toLowerCase().includes(term))
        .sort((a, b) => b.available_agents - a.available_agents)
        .slice(0, 50);

      if (filtered.length === 0) {
        body.innerHTML = '<tr><td colspan="7" class="empty-state">No matching device queues found.</td></tr>';
        return;
      }

      body.innerHTML = filtered.map(q => {
        const statusPill = q.available_agents > 0
          ? '<span class="pill pill-ok">Ready</span>'
          : (q.busy_agents > 0 ? '<span class="pill pill-warn">All Busy</span>' : '<span class="pill pill-err">Offline</span>');
        return `<tr>
          <td><strong>${esc(q.queue)}</strong></td>
          <td>${q.available_agents}</td>
          <td>${q.busy_agents}</td>
          <td>${q.offline_agents}</td>
          <td>${q.jobs_waiting}</td>
          <td>${statusPill}</td>
          <td><button class="btn-sec" onclick="pickQueueForNewJob('${esc(q.queue)}')">Use This Device &rarr;</button></td>
        </tr>`;
      }).join('');
    }

    async function onQueueSelected() {
      const q = document.getElementById('f-queue').value.trim();
      if (!q) return;
      const r = await fetch(`/api/queues/${encodeURIComponent(q)}/images`, { headers: authHdr() });
      if (!r.ok) return;
      const imgs = await r.json();
      const sel = document.getElementById('f-distro');
      const keys = Object.keys(imgs || {});
      if (keys.length > 0) {
        const defaults = [
          ['noble', 'Ubuntu 24.04 LTS (Noble Numbat) — Recommended'],
          ['jammy', 'Ubuntu 22.04 LTS (Jammy Jellyfish)'],
        ];
        sel.innerHTML = defaults.map(([v, l]) => `<option value="${v}">${l}</option>`).join('') +
          keys.map(k => `<option value="${esc(k)}">Queue image: ${esc(k)}</option>`).join('');
      }
    }

    function toggleProvisionSelect() {
      document.getElementById('f-distro').disabled = document.getElementById('f-skip-prov').checked;
    }

    function toggleReserveFields() {
      document.getElementById('reserve-fields').classList.toggle('hidden', !document.getElementById('f-reserve').checked);
    }

    function applyPreset(kind) {
      const box = document.getElementById('f-cmds');
      if (kind === 'lsb') box.value = 'ssh -t ubuntu@$DEVICE_IP lsb_release -a';
      else if (kind === 'hw') box.value = 'ssh -t ubuntu@$DEVICE_IP "uname -a && lscpu | head -n 15 && free -h"';
      else if (kind === 'net') box.value = 'ssh -t ubuntu@$DEVICE_IP "ip -br addr && ping -c 3 ubuntu.com"';
      else if (kind === 'reserve') {
        box.value = '';
        document.getElementById('f-reserve').checked = true;
        toggleReserveFields();
      }
    }

    async function submitGuidedJob() {
      const fb = document.getElementById('submit-feedback');
      const spinner = document.getElementById('submit-spinner');
      const queue = document.getElementById('f-queue').value.trim();
      if (!queue) {
        fb.innerHTML = '<div class="alert alert-err">Please pick a <strong>Target Device Queue</strong> before starting the test.</div>';
        return;
      }

      spinner.classList.remove('hidden');
      fb.innerHTML = '';

      const tagsRaw = document.getElementById('f-tags').value || '';
      const tags = tagsRaw.split(',').map(s => s.trim()).filter(Boolean);
      const wantReserve = document.getElementById('f-reserve').checked;
      const sshKeys = wantReserve
        ? (document.getElementById('f-ssh-keys').value || '').split(',').map(s => s.trim()).filter(Boolean)
        : null;
      const reserveMins = wantReserve ? parseInt(document.getElementById('f-reserve-mins').value || '60', 10) : null;
      const timeoutVal = document.getElementById('f-timeout-mins').value.trim();

      const payload = {
        job_queue: queue,
        label: document.getElementById('f-label').value.trim() || null,
        distro: document.getElementById('f-distro').value || null,
        skip_provision: document.getElementById('f-skip-prov').checked,
        test_cmds: document.getElementById('f-cmds').value,
        tags,
        reserve_ssh_keys: sshKeys,
        reserve_timeout_minutes: reserveMins,
        global_timeout_minutes: timeoutVal ? parseInt(timeoutVal, 10) : null,
      };

      const r = await fetch('/api/jobs', { method: 'POST', headers: jsonHdr(), body: JSON.stringify(payload) });
      const data = await r.json();
      spinner.classList.add('hidden');

      if (!r.ok) {
        fb.innerHTML = `<div class="alert alert-err">Could not submit job: ${esc(data.error || 'Unknown error')}</div>`;
        return;
      }

      const attInput = document.getElementById('f-att-file');
      let attMsg = '';
      if (attInput.files && attInput.files[0]) {
        const form = new FormData();
        form.append('file', attInput.files[0]);
        const up = await fetch(`/api/jobs/${encodeURIComponent(data.job_id)}/attachments`, {
          method: 'POST', headers: authHdr(), body: form,
        });
        attMsg = up.ok ? ' Attachment uploaded.' : ' (Job created, but attachment upload failed.)';
      }

      fb.innerHTML = `<div class="alert alert-ok">
        <strong>Job started!</strong> Assigned ID: <code>${esc(data.job_id)}</code> on queue <strong>${esc(data.job_queue)}</strong>.${attMsg}
        <div style="margin-top:8px;">
          <button class="btn-sec" onclick="openJobResults('${esc(data.job_id)}')">View Results</button>
          <button class="btn-sec" onclick="showTab('monitor')">Open Live Monitor</button>
        </div>
      </div>`;
      loadJobs();
    }

    async function loadJobs() {
      const r = await fetch('/api/jobs', { headers: authHdr() });
      if (!r.ok) return;
      cachedJobs = await r.json();
      const body = document.getElementById('jobs-body');
      const sel = document.getElementById('res-job-select');

      sel.innerHTML = '<option value="">— Select from your jobs —</option>' +
        cachedJobs.map(j => `<option value="${esc(j.job_id)}">${esc(j.label || j.job_queue)} (${esc(j.job_id.slice(0, 8))}…)</option>`).join('');

      if (cachedJobs.length === 0) {
        body.innerHTML = '<tr><td colspan="5" class="empty-state">You have not started any jobs yet. Click <strong>+ New Test Job</strong> above to run your first test!</td></tr>';
        return;
      }

      body.innerHTML = cachedJobs.map(j => `<tr>
        <td>
          <strong>${esc(j.label || 'Untitled Job')}</strong><br/>
          <span class="muted" style="font-family:monospace; font-size:0.8rem;">${esc(j.job_id)}</span>
        </td>
        <td>${esc(j.job_queue)}</td>
        <td>${friendlyState(j.last_state)}</td>
        <td>${esc(j.agent_name || 'Pending assignment')}</td>
        <td style="display:flex; gap:6px; flex-wrap:wrap;">
          <button class="btn-sec" onclick="openJobResults('${esc(j.job_id)}')">Results</button>
          <button class="btn-danger" onclick="cancelJob('${esc(j.job_id)}')">Cancel</button>
        </td>
      </tr>`).join('');
    }

    function openJobResults(jobId) {
      document.getElementById('res-job-id').value = jobId;
      showTab('results');
      loadResults();
    }

    async function cancelJob(id) {
      if (!confirm('Are you sure you want to cancel this job?')) return;
      await fetch(`/api/jobs/${encodeURIComponent(id)}/cancel`, { method: 'POST', headers: jsonHdr() });
      loadJobs();
    }

    async function loadResults() {
      const jid = document.getElementById('res-job-id').value.trim();
      const sumEl = document.getElementById('results-summary');
      const phasesEl = document.getElementById('results-phases');
      if (!jid) {
        sumEl.innerHTML = '<div class="alert alert-warn">Please select a job or enter a Job ID first.</div>';
        return;
      }
      sumEl.innerHTML = '<div class="muted">Loading results...</div>';
      phasesEl.innerHTML = '';

      const r = await fetch(`/api/jobs/${encodeURIComponent(jid)}/results`, { headers: authHdr() });
      const data = await r.json();
      if (!r.ok) {
        sumEl.innerHTML = `<div class="alert alert-warn">${esc(data.error || 'No results available yet for this job.')}</div>`;
        return;
      }

      const info = data.device_info || {};
      const sshHint = info.device_ip ? `<div style="margin-top:6px;">SSH Access: <code>ssh ubuntu@${esc(info.device_ip)}</code></div>` : '';
      sumEl.innerHTML = `<div class="alert alert-info">
        <strong>Overall Status:</strong> ${friendlyState(data.job_state)}
        ${info.agent_name ? ` &nbsp;|&nbsp; <strong>Machine:</strong> ${esc(info.agent_name)}` : ''}
        ${sshHint}
      </div>`;

      const phaseLabels = [
        ['setup', '1. Prepare Machine (Setup)'],
        ['provision', '2. Install Operating System'],
        ['firmware_update', '3. Firmware Update'],
        ['test', '4. Run Test Commands'],
        ['reserve', '5. Interactive Reservation'],
        ['cleanup', '6. Clean Up & Release Machine'],
      ];

      let html = '';
      for (const [key, title] of phaseLabels) {
        const code = data[`${key}_status`];
        const output = data[`${key}_output`];
        if (code === undefined && !output) continue;
        const badge = code === 0
          ? '<span class="pill pill-ok">Passed</span>'
          : (code === undefined || code === null ? '<span class="pill pill-info">In Progress</span>' : `<span class="pill pill-err">Failed (code ${code})</span>`);
        html += `<details ${key === 'test' || (code && code !== 0) ? 'open' : ''}>
          <summary>${title} &nbsp; ${badge}</summary>
          <div class="log-box" style="margin-top:10px;">${esc(output || 'No log output recorded for this step.')}</div>
        </details>`;
      }
      phasesEl.innerHTML = html || '<div class="empty-state">No phase logs recorded yet.</div>';
    }

    async function loadArtifacts() {
      const jid = document.getElementById('res-job-id').value.trim();
      const panel = document.getElementById('artifacts-panel');
      if (!jid) return;
      panel.innerHTML = '<div class="muted">Checking for saved files...</div>';
      const r = await fetch(`/api/jobs/${encodeURIComponent(jid)}/artifacts`, { headers: authHdr() });
      const data = await r.json();
      if (!r.ok) {
        panel.innerHTML = `<div class="alert alert-err">${esc(data.error || 'Could not download files.')}</div>`;
        return;
      }
      if (!data.record) {
        panel.innerHTML = '<div class="alert alert-info">This job did not save any downloadable artifact files.</div>';
        return;
      }
      const rows = (data.entries || []).map(e =>
        `<tr><td>${esc(e.path)}</td><td>${formatBytes(e.size_bytes)}</td></tr>`
      ).join('');
      panel.innerHTML = `<div class="card" style="margin-top:14px;">
        <h4>Saved Artifact Bundle (${formatBytes(data.record.size_bytes)})</h4>
        <div class="muted" style="margin-bottom:10px;">Saved locally at <code>${esc(data.record.archive_path)}</code></div>
        <table><thead><tr><th>File Inside Archive</th><th>Size</th></tr></thead><tbody>${rows || '<tr><td colspan="2" class="muted">Empty archive</td></tr>'}</tbody></table>
      </div>`;
    }

    async function saveSecret() {
      const fb = document.getElementById('secret-feedback');
      const path = document.getElementById('sec-path').value.trim();
      const value = document.getElementById('sec-val').value;
      const ephemeral = document.getElementById('sec-ephemeral').checked;
      const hours = parseInt(document.getElementById('sec-hours').value || '24', 10);
      if (!path || !value) {
        fb.innerHTML = '<div class="alert alert-err">Please enter both a secret name and a secret value.</div>';
        return;
      }
      const body = ephemeral ? { value, ephemeral: true } : { value, expire_after: hours * 3600, ephemeral: false };
      const r = await fetch(`/api/secrets/${encodeURI(path)}`, { method: 'PUT', headers: jsonHdr(), body: JSON.stringify(body) });
      const data = await r.json();
      document.getElementById('sec-val').value = '';
      if (!r.ok) {
        fb.innerHTML = `<div class="alert alert-err">${esc(data.error || 'Failed to save secret.')}</div>`;
        return;
      }
      fb.innerHTML = `<div class="alert alert-ok">Secret <strong>${esc(path)}</strong> saved securely on the server.</div>`;
    }

    async function loadPermissions() {
      const fb = document.getElementById('admin-feedback');
      const wrap = document.getElementById('admin-table-wrap');
      fb.innerHTML = '';
      const r = await fetch('/api/admin/permissions', { headers: authHdr() });
      const data = await r.json();
      if (!r.ok) {
        fb.innerHTML = '<div class="alert alert-warn">Team permissions can only be viewed by users with the <strong>Manager</strong> or <strong>Admin</strong> role.</div>';
        wrap.innerHTML = '';
        return;
      }
      const rows = (data || []).map(p => `<tr>
        <td><strong>${esc(p.client_id)}</strong></td>
        <td><span class="pill pill-info">${esc(p.role)}</span></td>
        <td>${esc((p.allowed_queues || []).join(', ') || 'Standard queues')}</td>
      </tr>`).join('');
      wrap.innerHTML = `<table><thead><tr><th>User / Client</th><th>Role</th><th>Allowed Queues</th></tr></thead><tbody>${rows}</tbody></table>`;
    }

    function connectSse() {
      if (!token) return;
      const pill = document.getElementById('sse-pill');
      const log = document.getElementById('sse-log');
      const es = new EventSource(`/api/events?token=${encodeURIComponent(token)}`);
      es.onopen = () => { pill.textContent = 'Live Connected'; pill.className = 'pill pill-ok'; };
      es.onerror = () => { pill.textContent = 'Reconnecting...'; pill.className = 'pill pill-warn'; };
      es.onmessage = (e) => {
        try {
          const ev = JSON.parse(e.data);
          if (ev.type === 'connected') return;
          if (ev.type === 'log_chunk') {
            log.textContent += `\n[${ev.phase}] ${ev.text}`;
          } else if (ev.type === 'job_status') {
            log.textContent += `\nJob ${ev.job_id}: stage changed to ${ev.status.job_state || 'updating'} (${ev.health.class})`;
          } else if (ev.type === 'job_finished') {
            log.textContent += `\nJob ${ev.job_id} finished: ${ev.health.class}`;
            loadJobs();
          } else if (ev.type === 'system_health') {
            log.textContent += `\nSystem health refreshed: ${ev.reachable ? 'server online' : 'server unreachable'}`;
          }
          log.scrollTop = log.scrollHeight;
        } catch (_) {}
      };
    }

    function toggleAssistantPane() {
      const pane = document.getElementById('assistant-pane');
      const btn = document.getElementById('toggle-assistant-btn');
      const isHidden = pane.classList.toggle('hidden');
      btn.textContent = isHidden ? 'Open Assistant TUI' : 'Hide Assistant TUI';
    }

    function appendChat(role, text, engine) {
      const box = document.getElementById('assistant-messages');
      const div = document.createElement('div');
      div.className = 'msg ' + (role === 'user' ? 'msg-user' : 'msg-bot');
      if (role !== 'user' && engine) {
        const tag = document.createElement('div');
        tag.style.cssText = 'font-size:0.7rem; color:#8b949e; margin-bottom:4px;';
        tag.textContent = engine.startsWith('llm:') ? `Model: ${engine.slice(4)}` : 'Built-in assistant';
        div.appendChild(tag);
        const body = document.createElement('div');
        body.textContent = text;
        div.appendChild(body);
      } else {
        div.textContent = text;
      }
      box.appendChild(div);
      box.scrollTop = box.scrollHeight;
    }

    function quickAsk(prompt) {
      document.getElementById('assistant-text').value = prompt;
      sendAssistantMsg();
    }

    function applyLlmPreset(provider) {
      const presets = {
        gemini: {
          url: 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions',
          model: 'gemini-2.5-flash',
          label: 'Google Gemini',
        },
        openrouter: {
          url: 'https://openrouter.ai/api/v1/chat/completions',
          model: 'google/gemini-2.5-flash',
          label: 'OpenRouter',
        },
        openai: {
          url: 'https://api.openai.com/v1/chat/completions',
          model: 'gpt-4o-mini',
          label: 'OpenAI',
        },
        smollm3: {
          url: 'http://localhost:8366/v1/chat/completions',
          model: 'smollm3-3b',
          label: 'SmolLM3 Inference Snap',
        },
      };
      const p = presets[provider];
      if (!p) return;
      document.getElementById('s-llm-url').value = p.url;
      document.getElementById('s-llm-model').value = p.model;
      document.getElementById('llm-feedback').innerHTML =
        `<div class="alert alert-info">Filled in <strong>${esc(p.label)}</strong> endpoint and starter model. Add your API key (if required), then click <strong>Test Connection</strong> or <strong>Save Model Settings</strong>.</div>`;
    }

    async function loadLlmSettings() {
      const r = await fetch('/api/settings/llm', { headers: authHdr() });
      if (!r.ok) return;
      const d = await r.json();
      document.getElementById('s-llm-url').value = d.endpoint_url || '';
      document.getElementById('s-llm-model').value = d.model || '';
      document.getElementById('s-llm-effort').value = d.reasoning_effort || '';
      const aModel = document.getElementById('a-llm-model');
      const aEffort = document.getElementById('a-llm-effort');
      if (aModel) {
        if (d.model && ![...aModel.options].some(o => o.value === d.model)) {
          const opt = document.createElement('option');
          opt.value = d.model;
          opt.textContent = d.model;
          aModel.appendChild(opt);
        }
        aModel.value = d.model || '';
      }
      if (aEffort) aEffort.value = d.reasoning_effort || '';
      document.getElementById('llm-key-badge').innerHTML = d.has_api_key
        ? '<span class="pill pill-ok">API key loaded in memory for this session</span>'
        : 'No API key loaded.';
    }

    async function syncAssistantModelBar() {
      const aModel = document.getElementById('a-llm-model');
      const aEffort = document.getElementById('a-llm-effort');
      document.getElementById('s-llm-model').value = aModel ? aModel.value : '';
      document.getElementById('s-llm-effort').value = aEffort ? aEffort.value : '';
      await saveLlmSettings(false);
    }

    async function saveLlmSettings(clearKey) {
      const fb = document.getElementById('llm-feedback');
      const payload = {
        endpoint_url: document.getElementById('s-llm-url').value.trim() || null,
        model: document.getElementById('s-llm-model').value.trim() || null,
        reasoning_effort: document.getElementById('s-llm-effort').value || null,
        api_key: clearKey ? null : (document.getElementById('s-llm-key').value.trim() || null),
        clear_api_key: !!clearKey,
      };
      const r = await fetch('/api/settings/llm', {
        method: 'POST',
        headers: jsonHdr(),
        body: JSON.stringify(payload),
      });
      document.getElementById('s-llm-key').value = '';
      if (!r.ok) {
        fb.innerHTML = '<div class="alert alert-err">Could not save AI model settings.</div>';
        return;
      }
      fb.innerHTML = '<div class="alert alert-ok">AI model settings saved for this session.</div>';
      loadLlmSettings();
    }

    async function testLlmSettings() {
      const fb = document.getElementById('llm-feedback');
      const btn = document.getElementById('test-llm-btn');
      if (btn) { btn.disabled = true; btn.textContent = 'Testing...'; }
      fb.innerHTML = '<div class="alert alert-info">Testing connection to your AI model endpoint...</div>';

      const payload = {
        endpoint_url: document.getElementById('s-llm-url').value.trim() || null,
        model: document.getElementById('s-llm-model').value.trim() || null,
        reasoning_effort: document.getElementById('s-llm-effort').value || null,
        api_key: document.getElementById('s-llm-key').value.trim() || null,
      };

      try {
        const r = await fetch('/api/settings/llm/test', {
          method: 'POST',
          headers: jsonHdr(),
          body: JSON.stringify(payload),
        });
        const data = await r.json();
        if (data.ok) {
          fb.innerHTML = `<div class="alert alert-ok"><strong>Connection successful!</strong> Model <strong>${esc(data.model)}</strong> replied in ${data.latency_ms} ms: "${esc(data.reply_preview)}"</div>`;
        } else {
          fb.innerHTML = `<div class="alert alert-err"><strong>Connection test failed:</strong> ${esc(data.error || 'Unknown error')}</div>`;
        }
      } catch (err) {
        fb.innerHTML = '<div class="alert alert-err">Could not reach the local server to run the test.</div>';
      } finally {
        if (btn) { btn.disabled = false; btn.textContent = 'Test Connection'; }
      }
    }

    async function sendAssistantMsg() {
      const input = document.getElementById('assistant-text');
      const msg = input.value.trim();
      if (!msg) return;
      input.value = '';
      appendChat('user', msg);

      try {
        const r = await fetch('/api/assistant/chat', {
          method: 'POST',
          headers: jsonHdr(),
          body: JSON.stringify({ message: msg }),
        });
        const data = await r.json();
        appendChat('bot', data.reply || 'Done.', data.engine);

        if (data.action) {
          if (data.action.type === 'switch_tab') {
            showTab(data.action.tab);
          } else if (data.action.type === 'refresh_health') {
            loadHealth();
          } else if (data.action.type === 'refresh_jobs') {
            loadJobs();
          } else if (data.action.type === 'prefill_job') {
            document.getElementById('f-label').value = data.action.label || '';
            document.getElementById('f-distro').value = data.action.distro || 'noble';
            document.getElementById('f-cmds').value = data.action.test_cmds || '';
            pickQueueForNewJob(data.action.job_queue || '');
          }
        }
      } catch (err) {
        appendChat('bot', 'Could not reach the local assistant endpoint.');
      }
    }

    const agentGuides = {
      agy: {
        name: 'Antigravity (agy)',
        skillsNote: 'Antigravity automatically discovers skills inside this repository (.agents/skills/) and globally in ~/.agents/skills/.',
        skillsCmd: 'mkdir -p ~/.agents/skills && ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.agents/skills/',
        mcpNote: 'Register `tfmgr mcp` as a local stdio MCP server in your Antigravity MCP config (~/.gemini/antigravity-cli/mcp_config.json):',
        mcpCmd: 'Command: tfmgr   |   Args: ["mcp"]   |   Transport: stdio\n\nOr add to mcp_config.json:\n"tfmgr": { "command": "tfmgr", "args": ["mcp"] }',
      },
      codex: {
        name: 'OpenAI Codex CLI',
        skillsNote: 'Codex automatically reads project skills in .agents/skills/ and global skills in ~/.agents/skills/.',
        skillsCmd: 'mkdir -p ~/.agents/skills && ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.agents/skills/',
        mcpNote: 'Register the local MCP server with a single Codex command (or in ~/.codex/config.toml):',
        mcpCmd: 'codex mcp add tfmgr -- tfmgr mcp',
      },
      claude: {
        name: 'Claude Code',
        skillsNote: 'Link the included skills into ~/.claude/skills/ so Claude Code can use them in any directory:',
        skillsCmd: 'mkdir -p ~/.claude/skills && ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.claude/skills/',
        mcpNote: 'Register the local MCP server directly via Claude Code CLI:',
        mcpCmd: 'claude mcp add tfmgr -- tfmgr mcp',
      },
      opencode: {
        name: 'OpenCode',
        skillsNote: 'OpenCode reads standard skills from .agents/skills/ in this repo or globally from ~/.agents/skills/:',
        skillsCmd: 'mkdir -p ~/.agents/skills && ln -s "$(pwd)/.agents/skills/"tfmgr-* ~/.agents/skills/',
        mcpNote: 'Add `tfmgr` as a local stdio MCP server in your opencode.json config:',
        mcpCmd: 'Type: local   |   Command: ["tfmgr", "mcp"]\n\nIn opencode.json -> "mcp":\n"tfmgr": { "type": "local", "command": ["tfmgr", "mcp"], "enabled": true }',
      },
    };

    function copyText(text, btn) {
      if (navigator.clipboard) {
        navigator.clipboard.writeText(text).then(() => {
          const prev = btn.textContent;
          btn.textContent = 'Copied!';
          setTimeout(() => { btn.textContent = prev; }, 1400);
        });
      }
    }

    function selectAgentGuide(id) {
      const g = agentGuides[id] || agentGuides.agy;
      for (const k of Object.keys(agentGuides)) {
        const b = document.getElementById('agent-tab-' + k);
        if (b) {
          b.style.borderColor = k === id ? 'var(--accent)' : '';
          b.style.color = k === id ? 'var(--accent)' : '';
          b.style.background = k === id ? 'var(--accent-soft)' : '';
        }
      }
      const box = document.getElementById('agent-guide-box');
      if (!box) return;
      box.innerHTML = `
        <div style="margin-bottom:14px;">
          <div style="display:flex; justify-content:space-between; align-items:center; gap:8px;">
            <strong>Step 1 — Install Skills for ${esc(g.name)}</strong>
            <button class="btn-sec" onclick="copyText(agentGuides['${id}'].skillsCmd, this)">Copy Command</button>
          </div>
          <p class="muted" style="margin:4px 0 8px;">${esc(g.skillsNote)}</p>
          <div class="log-box" style="max-height:110px;">${esc(g.skillsCmd)}</div>
        </div>
        <div>
          <div style="display:flex; justify-content:space-between; align-items:center; gap:8px;">
            <strong>Step 2 — Connect the Local MCP Server (<code>tfmgr mcp</code>)</strong>
            <button class="btn-sec" onclick="copyText(agentGuides['${id}'].mcpCmd, this)">Copy Setup</button>
          </div>
          <p class="muted" style="margin:4px 0 8px;">${esc(g.mcpNote)}</p>
          <div class="log-box" style="max-height:140px;">${esc(g.mcpCmd)}</div>
        </div>
      `;
    }

    async function loadDevices() {
      const sum = document.getElementById('dev-summary');
      const body = document.getElementById('devices-body');
      if (sum) sum.textContent = 'Loading lab devices...';
      let r;
      try {
        r = await fetch('/api/agents', { headers: authHdr() });
      } catch (_) {
        const msg = `<div class="alert alert-err"><strong>Could not read devices from Testflinger.</strong> Your Canonical VPN is probably not activated. Connect to the VPN and click <strong>Refresh Devices</strong>. Documentation: <a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener" style="color:var(--accent); font-weight:700;">${VPN_GUIDE_URL}</a></div>`;
        if (sum) sum.innerHTML = msg;
        if (body) body.innerHTML = `<tr><td colspan="5" class="muted">Unable to load devices — check that your Canonical VPN is active (<a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener">VPN guide</a>).</td></tr>`;
        return;
      }
      if (!r.ok) {
        const msg = `<div class="alert alert-err"><strong>Could not read devices from Testflinger (HTTP ${r.status}).</strong> Your Canonical VPN is probably not activated. Connect to the VPN and click <strong>Refresh Devices</strong>. Documentation: <a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener" style="color:var(--accent); font-weight:700;">${VPN_GUIDE_URL}</a></div>`;
        if (sum) sum.innerHTML = msg;
        if (body) body.innerHTML = `<tr><td colspan="5" class="muted">Unable to load devices — check that your Canonical VPN is active (<a href="${VPN_GUIDE_URL}" target="_blank" rel="noopener">VPN guide</a>).</td></tr>`;
        return;
      }
      cachedDevices = await r.json();

      // Populate Provisioning Type filter dynamically.
      const provSel = document.getElementById('dev-prov');
      if (provSel) {
        const current = provSel.value;
        const types = [...new Set(cachedDevices.map(d => d.provision_type).filter(Boolean))].sort();
        provSel.innerHTML = '<option value="">All Types</option>' +
          types.map(t => `<option value="${esc(t)}">${esc(t)}</option>`).join('');
        provSel.value = current;
      }
      renderDevicesTable();
    }

    function setDeviceFeature(term) {
      const el = document.getElementById('dev-search');
      if (el) el.value = term;
      resetDevicePageAndRender();
    }

    function resetDevicePageAndRender() {
      deviceDisplayLimit = 60;
      renderDevicesTable();
    }

    function showMoreDevices() {
      deviceDisplayLimit += 60;
      renderDevicesTable();
    }

    function renderDevicesTable() {
      const body = document.getElementById('devices-body');
      const sum = document.getElementById('dev-summary');
      const moreWrap = document.getElementById('dev-more-wrap');
      if (!body) return;

      const rawSearch = ((document.getElementById('dev-search') || {}).value || '').trim().toLowerCase();
      const terms = rawSearch ? rawSearch.split(/\s+/).filter(Boolean) : [];
      const availFilter = (document.getElementById('dev-avail') || {}).value || 'all';
      const provFilter = (document.getElementById('dev-prov') || {}).value || '';

      let availCount = 0, busyCount = 0, offCount = 0;

      const filtered = cachedDevices.filter(d => {
        const st = (d.state || 'unknown').toLowerCase();
        const isAvail = st === 'waiting';
        const isOff = st === 'offline';

        if (provFilter && d.provision_type !== provFilter) return false;

        if (terms.length > 0) {
          const hay = [
            d.name || '',
            d.location || '',
            d.provision_type || '',
            d.comment || '',
            ...(d.queues || []),
          ].join(' ').toLowerCase();
          if (!terms.every(t => hay.includes(t))) return false;
        }

        if (isAvail) availCount++;
        else if (isOff) offCount++;
        else busyCount++;

        if (availFilter === 'available' && !isAvail) return false;
        if (availFilter === 'offline' && !isOff) return false;
        if (availFilter === 'busy' && (isAvail || isOff)) return false;
        return true;
      });

      filtered.sort((a, b) => {
        const aAvail = (a.state || '').toLowerCase() === 'waiting' ? 0 : 1;
        const bAvail = (b.state || '').toLowerCase() === 'waiting' ? 0 : 1;
        if (aAvail !== bAvail) return aAvail - bAvail;
        return (a.name || '').localeCompare(b.name || '');
      });

      const visible = filtered.slice(0, deviceDisplayLimit);
      if (sum) {
        sum.innerHTML = `Showing <strong>${visible.length}</strong> of <strong>${filtered.length}</strong> matching devices (${cachedDevices.length} total in lab) &mdash; <span class="pill pill-ok">${availCount} Available</span> <span class="pill pill-warn">${busyCount} Busy</span> <span class="pill pill-err">${offCount} Offline</span>`;
      }

      if (moreWrap) {
        moreWrap.classList.toggle('hidden', filtered.length <= deviceDisplayLimit);
      }

      if (visible.length === 0) {
        body.innerHTML = '<tr><td colspan="5" class="empty-state">No devices matched your search filters. Try clearing a keyword or switching Availability to <strong>All Devices</strong>.</td></tr>';
        return;
      }

      body.innerHTML = visible.map(d => {
        const st = (d.state || 'unknown').toLowerCase();
        const isAvail = st === 'waiting';
        const isOff = st === 'offline';

        const availBadge = isAvail
          ? '<span class="pill pill-ok">Available Now</span>'
          : (isOff
            ? '<span class="pill pill-err">Offline</span>'
            : `<span class="pill pill-warn">Busy (${esc(d.state)})</span>`);

        const features = (d.queues || [])
          .filter(q => q !== d.name)
          .slice(0, 8)
          .map(q => `<span class="pill pill-muted" style="margin:2px 3px 2px 0; font-weight:500;">${esc(q)}</span>`)
          .join('');
        const extraFeatures = Math.max(0, (d.queues || []).filter(q => q !== d.name).length - 8);

        const linksHtml = (d.links || [])
          .filter(l => l.url && (l.url.startsWith('https://') || l.url.startsWith('http://')))
          .slice(0, 3)
          .map(l => `<a href="${esc(l.url)}" target="_blank" rel="noopener" style="font-size:0.78rem; color:var(--info); margin-right:8px;">${esc(l.label)} ↗</a>`)
          .join('');

        const targetQueue = (d.queues && d.queues.includes(d.name))
          ? d.name
          : ((d.queues && d.queues[0]) || d.name);

        const actionBtn = isAvail
          ? `<button class="btn" style="padding:6px 12px; font-size:0.84rem;" onclick="pickQueueForNewJob('${esc(targetQueue)}')">Use This Device &rarr;</button>`
          : `<button class="btn-sec" disabled style="opacity:0.55; cursor:not-allowed;" title="Device is currently ${esc(d.state || 'unavailable')}">Unavailable</button>`;

        return `<tr>
          <td>
            <strong>${esc(d.name)}</strong>
            ${d.location ? `<div class="muted" style="font-size:0.8rem;">Location: ${esc(d.location)}</div>` : ''}
            ${d.comment ? `<div class="muted" style="font-size:0.8rem;">Note: ${esc(d.comment)}</div>` : ''}
            ${linksHtml ? `<div style="margin-top:3px;">${linksHtml}</div>` : ''}
          </td>
          <td>${features || '<span class="muted">Standard device</span>'}${extraFeatures > 0 ? `<span class="muted" style="font-size:0.78rem;"> +${extraFeatures} more</span>` : ''}</td>
          <td><span class="pill pill-info">${esc(d.provision_type || 'standard')}</span></td>
          <td>${availBadge}</td>
          <td>${actionBtn}</td>
        </tr>`;
      }).join('');
    }

    loadAuth();
    loadHealth();
    loadDevices();
    loadJobs();
    loadLlmSettings();
    selectAgentGuide('agy');
    connectSse();
  </script>
</body>
</html>
"#;
