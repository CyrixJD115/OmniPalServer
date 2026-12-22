//! `GET /api-docs` — a zero-dependency human page: links the OpenAPI
//! document and the route list, and renders the routes client-side from
//! `{prefix}` so the page can never drift from the served API. Public, like
//! the machine-readable endpoints it links.
use axum::{
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};

use super::state::AppState;

const TEMPLATE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>OmniPal Panel API</title>
<style>
  :root { color-scheme: light dark; }
  body { font: 14px/1.5 system-ui, sans-serif; max-width: 78rem; margin: 2rem auto; padding: 0 1rem; }
  h1 { font-size: 1.3rem; } h2 { font-size: 1.05rem; margin-top: 2rem; }
  code { background: color-mix(in srgb, currentColor 8%, transparent); padding: .1rem .35rem; border-radius: .3rem; }
  table { border-collapse: collapse; width: 100%; }
  td, th { text-align: left; padding: .3rem .6rem; border-bottom: 1px solid color-mix(in srgb, currentColor 15%, transparent); vertical-align: top; }
  td.method { font-family: ui-monospace, monospace; font-weight: 600; white-space: nowrap; }
  td.path { font-family: ui-monospace, monospace; }
  td { overflow-wrap: anywhere; min-width: 7rem; }
  td.method { min-width: 4rem; }
  input { width: min(100%,32rem); border: 1px solid #888; border-radius: .4rem; padding: .6rem; font: inherit; }
  pre, .scroll { overflow: auto; }
  .muted { opacity: .65; }
</style>
</head>
<body>
<h1>OmniPal Panel API</h1>
<p>Use <code>Authorization: Bearer &lt;token&gt;</code> with a personal key from <a href="/settings/security">Settings → Security</a> or a login JWT.
Read-only keys allow GET requests. Check <code>GET __PREFIX__/auth/me</code> for key scope and <code>GET __PREFIX__/instances</code>
for IDs and per-instance permissions. Set <code>X-Instance</code> explicitly where indicated.</p>
<p>Inspect HTTP status and <code>ok</code> on JSON objects. A diagnostic can return <code>ok=false</code> on HTTP 200.
Lists remain arrays. Report <code>X-Request-Id</code> with any error. For WebSockets mint a short-lived token
with <code>POST __PREFIX__/auth/download-token</code> and pass it in <code>?dt=</code>.</p>
<h2>Agents and scripts</h2>
<ul>
  <li>Download the <a href="/skills/omnipal/SKILL.md" download>OmniPal skill</a> or the optional <a href="/skills/omnipal/scripts/omnipal_mcp.py" download>stdio MCP server</a>.</li>
  <li>Import <a href="/openapi.json">OpenAPI 3.0</a> or search the <a href="__PREFIX__?q=paldefender">JSON route list</a>. Append <code>format=text</code> for plain text.</li>
  <li>Look up <a href="/health">panel health</a> without credentials.</li>
</ul>
<p>To preview a PalDefender grant, POST the following body to <code>__PREFIX__/paldefender/command/preview</code> with a full key and <code>MODS_VIEW</code>. This does not contact the game.</p>
<pre><code>{"name":"give","args":{"player":"steam_1","item":"Gold Coin","amount":10}}</code></pre>
<h2>Routes</h2>
<input id="search" type="search" placeholder="Filter by method, path, permission or field" aria-label="Search routes">
<p id="count" role="status">Loading routes…</p>
<div class="scroll">
<table id="routes">
  <thead><tr><th>Method</th><th>Path</th><th>Permission</th><th>Inputs</th><th>Summary</th></tr></thead>
  <tbody></tbody>
</table>
</div>
<script>
const count = document.querySelector('#count');
const filter = document.querySelector('#search');
fetch('__PREFIX__', {headers: {'Accept': 'application/json'}})
  .then(r => r.json())
  .then(routes => {
    const body = document.querySelector('#routes tbody');
    const rows = routes.map(r => {
      const row = body.insertRow();
      const inputs = [r.instance_scoped && 'X-Instance', r.query.length && 'Query · ' + r.query.join(', '),
                      r.body.length && 'Body · ' + r.body.join(', ')].filter(Boolean).join(' / ');
      [r.websocket ? 'WS' : r.method, r.path, r.permission, inputs || '—', r.summary].forEach((v, i) => {
        const cell = row.insertCell();
        cell.className = ['method', 'path'][i] || '';
        cell.textContent = v;
      });
      return row;
    });
    function update() {
      const q = filter.value.trim().toLowerCase();
      let visible = 0;
      for (const row of rows) {
        row.hidden = !row.textContent.toLowerCase().includes(q);
        if (!row.hidden) visible++;
      }
      count.textContent = visible + ' of ' + rows.length + ' routes';
    }
    filter.addEventListener('input', update);
    update();
  })
  .catch(() => { count.textContent = 'Could not load the route list.'; });
</script>
</body>
</html>
"#;

pub(super) async fn api_docs(State(state): State<AppState>) -> Response {
    let html = TEMPLATE.replace("__PREFIX__", &state.config.api_prefix);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}
