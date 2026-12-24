(function () {
  "use strict";
  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.__nebulaChrome) return;
  window.__nebulaChrome = true;

  var THEMES = [
    { id: "nebula", name: "Nebula", blurb: "Deep violet with a soft glow", bg: "#0d0a1f", panel: "#15112e", accent: "#a78bfa", text: "#ede9ff", muted: "#8b82b5", hue: 258, tint: 55, accentHue: 262 },
    { id: "midnight", name: "Midnight", blurb: "Cold blue, crisp edges", bg: "#05080f", panel: "#0a1322", accent: "#38bdf8", text: "#dbeafe", muted: "#64748b", hue: 212, tint: 50, accentHue: 198 },
    { id: "ember", name: "Ember", blurb: "Warm dark with orange heat", bg: "#140a08", panel: "#22120d", accent: "#fb923c", text: "#ffedd5", muted: "#9a6b57", hue: 22, tint: 48, accentHue: 24 },
    { id: "aurora", name: "Aurora", blurb: "Teal green, cool and calm", bg: "#07130f", panel: "#0c1d18", accent: "#34d399", text: "#d9fbeb", muted: "#7aa893", hue: 165, tint: 50, accentHue: 160 },
    { id: "rose", name: "Rose", blurb: "Soft pink on deep plum", bg: "#170a12", panel: "#251020", accent: "#f472b6", text: "#ffe4f1", muted: "#b38a9e", hue: 330, tint: 50, accentHue: 330 },
    { id: "forest", name: "Forest", blurb: "Moss green, earthy and quiet", bg: "#09120a", panel: "#0f1d12", accent: "#84cc16", text: "#e6f5d9", muted: "#86a374", hue: 105, tint: 45, accentHue: 100 },
    { id: "solar", name: "Solar", blurb: "Gold on warm charcoal", bg: "#15110a", panel: "#221b0e", accent: "#fbbf24", text: "#fef3c7", muted: "#b5a074", hue: 42, tint: 50, accentHue: 40 },
    { id: "graphite", name: "Graphite", blurb: "Neutral grey, no colour cast", bg: "#0b0c0f", panel: "#16181d", accent: "#94a3b8", text: "#e2e8f0", muted: "#7b8594", hue: 215, tint: 8, accentHue: 215 }
  ];

  function themeRule(t) {
    return '[data-nb-theme="' + t.id + '"] { --nb-bg:' + t.bg + "; --nb-panel:" + t.panel + "; --nb-accent:" + t.accent +
      "; --nb-text:" + t.text + "; --nb-muted:" + t.muted + "; --nb-glow:" + t.accent + '59; }';
  }
  var THEME_CSS = THEMES.map(themeRule);

  var prefs = window.__nebulaPrefs || {};
  var savedCustom = prefs.custom || null;

  var STYLE = [
    ":root { --nb-bg:#0d0a1f; --nb-panel:#15112e; --nb-accent:#a78bfa; --nb-text:#ede9ff; --nb-muted:#8b82b5; --nb-glow:#a78bfa59; }"
  ].concat(THEME_CSS, [
    "#nb-titlebar { position:fixed; top:0; left:0; right:0; height:32px; z-index:2147483647; display:flex; align-items:center;",
    "  background:var(--nb-panel); border-bottom:1px solid var(--nb-glow); color:var(--nb-text); user-select:none; font:600 12px/1 'Segoe UI Variable','Segoe UI',sans-serif; }",
    "#nb-titlebar .nb-brand { display:flex; align-items:center; gap:8px; padding:0 12px; height:100%; letter-spacing:.14em; text-transform:uppercase; font-size:10.5px; }",
    "#nb-titlebar .nb-dot { width:7px; height:7px; border-radius:50%; background:var(--nb-accent); box-shadow:0 0 8px var(--nb-accent); }",
    "#nb-titlebar .nb-spacer { flex:1; height:100%; }",
    "#nb-titlebar button { all:unset; box-sizing:border-box; height:32px; display:grid; place-items:center; color:var(--nb-muted); cursor:default; transition:background-color .1s, color .1s; }",
    "#nb-titlebar button:focus-visible { outline:2px solid var(--nb-accent); outline-offset:-2px; }",
    "#nb-titlebar button.nb-settings, #nb-titlebar button.nb-account { width:40px; }",
    "#nb-titlebar button:hover { background:rgba(255,255,255,.08); color:var(--nb-text); }",
    "#nb-titlebar button:active { background:rgba(255,255,255,.04); }",
    "#nb-titlebar button.nb-settings[aria-expanded=\"true\"] { background:rgba(255,255,255,.10); color:var(--nb-text); }",
    "#nb-titlebar .nb-sep { width:1px; height:14px; margin:0 3px; background:rgba(255,255,255,.12); }",
    "#nb-titlebar button.nb-wc { width:46px; }",
    "#nb-titlebar button.nb-wc.nb-close:hover { background:#c42b1c; color:#fff; }",
    "#nb-titlebar button.nb-wc.nb-close:active { background:#d9473a; color:#fff; }",
    "#nb-titlebar svg { width:10px; height:10px; fill:none; stroke:currentColor; stroke-width:1; stroke-linecap:square; stroke-linejoin:miter; }",
    "#nb-titlebar .nb-settings svg { width:15px; height:15px; stroke-width:1.4; stroke-linecap:round; stroke-linejoin:round; }",
    "html body #app-mount { padding-top:32px !important; box-sizing:border-box !important; }",
    "@keyframes nb-in { from { opacity:0; transform:translateY(-4px); } to { opacity:1; transform:none; } }",
    "body.nb-cursor-on, body.nb-cursor-on * { cursor:none !important; }",
    "#nb-cursor { position:fixed; left:0; top:0; width:32px; height:32px; margin:-16px 0 0 -16px; z-index:2147483647; display:none; pointer-events:none; color:#fff; mix-blend-mode:difference; }",
    "body.nb-cursor-on #nb-cursor.nb-show { display:block; }",
    "#nb-cursor svg { display:block; width:32px; height:32px; overflow:visible; fill:none; stroke:currentColor; stroke-width:2; stroke-linecap:square; }",
    "#nb-menu, #nb-accounts { position:fixed; top:36px; z-index:2147483646; display:none; flex-direction:column; background:var(--nb-panel); color:var(--nb-text); border-radius:12px; border:1px solid var(--nb-glow); box-shadow:0 12px 32px rgba(0,0,0,.5); font:13px/1.4 'Segoe UI Variable','Segoe UI',sans-serif; overflow:hidden; }",
    "#nb-menu { left:8px; width:264px; max-height:calc(100vh - 56px); overflow-y:auto; scrollbar-width:thin; }",
    "#nb-menu .nb-m-custom { display:flex; flex-wrap:wrap; align-items:center; gap:8px 12px; padding:4px 14px 2px; }",
    "#nb-menu .nb-pick { display:flex; align-items:center; gap:6px; color:var(--nb-muted); font-size:12px; }",
    "#nb-menu .nb-color { appearance:none; -webkit-appearance:none; width:30px; height:24px; padding:0; margin:0; border:1px solid rgba(255,255,255,.16); border-radius:7px; background:none; cursor:pointer; }",
    "#nb-menu .nb-color::-webkit-color-swatch-wrapper { padding:2px; }",
    "#nb-menu .nb-color::-webkit-color-swatch { border:0; border-radius:5px; }",
    "#nb-menu .nb-save { all:unset; box-sizing:border-box; cursor:pointer; flex:1 0 100%; text-align:center; padding:7px 12px; border-radius:8px; background:var(--nb-accent); color:#0b0716; font-weight:700; font-size:12px; }",
    "#nb-menu .nb-save:hover { filter:brightness(1.1); }",
    "#nb-accounts { right:8px; width:280px; }",
    "#nb-menu.open, #nb-accounts.open { display:flex; animation:nb-in .12s ease-out; }",
    "#nb-menu .nb-m-head, #nb-accounts .nb-acc-head { padding:12px 14px 6px; font-weight:700; font-size:11px; letter-spacing:.08em; text-transform:uppercase; color:var(--nb-muted); }",
    "#nb-menu .nb-m-list { display:flex; flex-direction:column; padding:0 6px 6px; }",
    "#nb-menu .nb-opt { all:unset; cursor:pointer; display:flex; align-items:center; gap:10px; padding:7px 8px; border-radius:8px; }",
    "#nb-menu .nb-opt:hover { background:rgba(255,255,255,.08); }",
    "#nb-menu .nb-swatch { width:22px; height:22px; flex:none; border-radius:7px; background:var(--sw-bg); box-shadow:inset 0 0 0 2px var(--sw-accent); }",
    "#nb-menu .nb-opt-text { flex:1; min-width:0; }",
    "#nb-menu .nb-opt-name { display:block; font-weight:600; }",
    "#nb-menu .nb-opt-blurb { display:block; color:var(--nb-muted); font-size:11.5px; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }",
    "#nb-menu .nb-tick { width:16px; color:var(--sw-accent); font-weight:800; text-align:center; visibility:hidden; }",
    "#nb-menu .nb-opt.active .nb-tick { visibility:visible; }",
    "#nb-menu .nb-m-sep { height:1px; background:rgba(255,255,255,.07); margin:2px 0 0; }",
    "#nb-menu .nb-m-row { display:flex; align-items:center; justify-content:space-between; gap:12px; padding:12px 14px 4px; cursor:pointer; }",
    "#nb-menu .nb-m-hint { margin:0; padding:0 14px 12px; color:var(--nb-muted); font-size:11.5px; }",
    "#nb-menu .nb-toggle { appearance:none; width:34px; height:18px; flex:none; border-radius:999px; background:rgba(255,255,255,.16); position:relative; cursor:pointer; margin:0; }",
    "#nb-menu .nb-toggle::after { content:''; position:absolute; top:2px; left:2px; width:14px; height:14px; border-radius:50%; background:var(--nb-text); transition:left .15s; }",
    "#nb-menu .nb-toggle:checked { background:var(--nb-accent); }",
    "#nb-menu .nb-toggle:checked::after { left:18px; background:#0b0716; }",
    "#nb-menu .nb-m-cursors { display:grid; grid-template-columns:repeat(5,1fr); gap:4px; padding:0 8px 10px; }",
    "#nb-menu .nb-cur { all:unset; box-sizing:border-box; cursor:pointer; display:flex; flex-direction:column; align-items:center; gap:5px; padding:8px 0 6px; border-radius:8px; color:var(--nb-muted); font-size:10.5px; }",
    "#nb-menu .nb-cur svg { width:22px; height:22px; fill:none; stroke:currentColor; stroke-width:2; stroke-linecap:square; }",
    "#nb-menu .nb-cur:hover { background:rgba(255,255,255,.08); color:var(--nb-text); }",
    "#nb-menu .nb-cur.active { color:var(--nb-accent); box-shadow:inset 0 0 0 1px var(--nb-accent); }",
    "#nb-menu .nb-restart { all:unset; box-sizing:border-box; cursor:pointer; display:block; margin:0 14px 12px; padding:7px 12px; border-radius:8px; text-align:center; background:rgba(255,255,255,.08); font-weight:600; font-size:12px; }",
    "#nb-menu .nb-restart:hover { background:rgba(255,255,255,.14); }",
    "#nb-menu .nb-confirm { display:flex; flex-direction:column; gap:8px; margin:0 14px 12px; font-size:12px; }",
    "#nb-menu .nb-confirm[hidden] { display:none; }",
    "#nb-menu .nb-confirm-btns { display:flex; gap:8px; }",
    "#nb-menu .nb-confirm-btns button { all:unset; box-sizing:border-box; cursor:pointer; flex:1; text-align:center; padding:7px 12px; border-radius:8px; font-weight:700; font-size:12px; }",
    "#nb-menu .nb-yes { background:var(--nb-accent); color:#0b0716; }",
    "#nb-menu .nb-no { background:rgba(255,255,255,.08); color:var(--nb-text); }",
    "#nb-menu .nb-wipe { all:unset; box-sizing:border-box; cursor:pointer; display:block; margin:0 14px 12px; padding:7px 12px; border-radius:8px; text-align:center; background:rgba(255,90,122,.14); color:#ff8fa3; font-weight:600; font-size:12px; }",
    "#nb-menu .nb-wipe:hover { background:rgba(255,90,122,.24); }",
    "#nb-menu .nb-wipe-yes { background:#ff5a7a; color:#0b0716; }",
    "#nb-menu .nb-wipe-no { background:rgba(255,255,255,.08); color:var(--nb-text); }",
    "#nb-titlebar .nb-avatar { width:22px; height:22px; border-radius:50%; display:grid; place-items:center; background:var(--nb-glow); color:var(--nb-text); }",
    "#nb-titlebar .nb-avatar svg { width:13px; height:13px; stroke-width:1.4; stroke-linecap:round; stroke-linejoin:round; }",
    "#nb-accounts .nb-acc-empty { padding:4px 14px 12px; color:var(--nb-muted); font-size:12px; }",
    "#nb-accounts .nb-acc-row { display:flex; align-items:center; gap:8px; padding:4px 6px 4px 8px; }",
    "#nb-accounts .nb-acc-switch { all:unset; flex:1; display:flex; align-items:center; gap:10px; min-width:0; padding:7px 6px; border-radius:8px; cursor:pointer; }",
    "#nb-accounts .nb-acc-switch:hover { background:rgba(255,255,255,.08); }",
    "#nb-accounts .nb-acc-letter { width:26px; height:26px; flex:none; border-radius:50%; display:grid; place-items:center; background:var(--nb-accent); color:#0b0716; font-weight:800; font-size:12px; }",
    "#nb-accounts .nb-acc-name { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-weight:600; }",
    "#nb-accounts .nb-acc-remove { all:unset; cursor:pointer; color:var(--nb-muted); padding:4px 7px; border-radius:6px; font-size:13px; }",
    "#nb-accounts .nb-acc-remove:hover { color:#fff; background:#e81123; }",
    "#nb-accounts .nb-acc-add { border-top:1px solid rgba(255,255,255,.07); padding:12px 14px 14px; display:flex; flex-direction:column; gap:8px; }",
    "#nb-accounts .nb-acc-hint { color:var(--nb-muted); font-size:11.5px; }",
    "#nb-accounts .nb-acc-form { display:flex; gap:6px; }",
    "#nb-accounts input { all:unset; box-sizing:border-box; flex:1; min-width:0; padding:7px 10px; border-radius:8px; background:rgba(255,255,255,.06); border:1px solid rgba(255,255,255,.1); color:var(--nb-text); }",
    "#nb-accounts input:focus { border-color:var(--nb-accent); }",
    "#nb-accounts .nb-acc-save { all:unset; cursor:pointer; padding:7px 12px; border-radius:8px; background:var(--nb-accent); color:#0b0716; font-weight:700; }",
    "#nb-accounts .nb-acc-save:hover { filter:brightness(1.1); }",
    "#nb-accounts .nb-acc-error { color:#fca5a5; font-size:12px; min-height:0; }",
    "html.nb-glass { --nb-fill:rgba(255,255,255,.13); --nb-fill-2:rgba(255,255,255,.035); --nb-edge:rgba(255,255,255,.24); }",
    "#nb-ambient { position:fixed; inset:0; z-index:-1; pointer-events:none; display:none; overflow:hidden; }",
    "html.nb-glass #nb-ambient { display:block; }",
    "#nb-ambient i { position:absolute; width:52vw; height:52vw; border-radius:50%; background:radial-gradient(closest-side, var(--nb-accent), transparent); opacity:.75; will-change:transform; animation:nb-drift 24s ease-in-out infinite alternate; }",
    "#nb-ambient i:nth-child(2) { width:42vw; height:42vw; right:-10vw; top:28vh; background:radial-gradient(closest-side, var(--nb-glow), transparent); opacity:.6; animation-duration:30s; }",
    "#nb-ambient i:nth-child(3) { left:18vw; bottom:-22vw; opacity:.5; animation-duration:36s; }",
    "@keyframes nb-drift { from { transform:translate(0,0) scale(1); } to { transform:translate(6vw,5vh) scale(1.12); } }",
    "html.nb-glass [class*=\"guilds_\"], html.nb-glass [class*=\"sidebar_\"], html.nb-glass [class*=\"panels_\"] { -webkit-backdrop-filter:blur(22px) saturate(170%); backdrop-filter:blur(22px) saturate(170%); }",
    "html.nb-glass #nb-titlebar { background:linear-gradient(180deg, rgba(255,255,255,.10), rgba(255,255,255,0)), color-mix(in srgb, var(--nb-panel) 60%, transparent); -webkit-backdrop-filter:blur(26px) saturate(190%); backdrop-filter:blur(26px) saturate(190%); border-bottom:1px solid var(--nb-edge); box-shadow:0 1px 0 rgba(255,255,255,.05), 0 6px 18px rgba(0,0,0,.18); }",
    "html.nb-glass #nb-titlebar button:hover { background:rgba(255,255,255,.12); }",
    "html.nb-glass #nb-menu, html.nb-glass #nb-accounts { border-radius:22px; background:linear-gradient(115deg, rgba(255,255,255,.16), rgba(255,255,255,0) 40%), linear-gradient(160deg, var(--nb-fill), var(--nb-fill-2)), color-mix(in srgb, var(--nb-panel) 72%, transparent); -webkit-backdrop-filter:blur(30px) saturate(190%); backdrop-filter:blur(30px) saturate(190%); border:1px solid var(--nb-edge); box-shadow:0 20px 48px rgba(0,0,0,.42), inset 0 1px 0 rgba(255,255,255,.32), inset 0 -1px 0 rgba(255,255,255,.06); }",
    "html.nb-glass #nb-menu .nb-opt:hover, html.nb-glass #nb-accounts .nb-acc-switch:hover { background:rgba(255,255,255,.12); box-shadow:inset 0 1px 0 rgba(255,255,255,.2); border-radius:12px; }",
    "html.nb-glass #nb-menu .nb-cur { border-radius:12px; }",
    "html.nb-glass #nb-menu .nb-cur.active { background:rgba(255,255,255,.08); }",
    "html.nb-glass #nb-menu .nb-toggle, html.nb-glass #nb-menu .nb-toggle:checked { box-shadow:inset 0 1px 0 rgba(255,255,255,.3); }",
    "html.nb-glass #nb-menu .nb-save, html.nb-glass #nb-accounts .nb-acc-save { box-shadow:inset 0 1px 0 rgba(255,255,255,.45), 0 4px 14px color-mix(in srgb, var(--nb-accent) 45%, transparent); }",
    "@keyframes nb-sweep { from { transform:translateX(-100%); } to { transform:translateX(260%); } }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn { position:relative; flex-shrink:0; overflow:hidden; isolation:isolate; color:var(--nb-text); background:linear-gradient(180deg, rgba(255,255,255,.2), rgba(255,255,255,.04) 55%, rgba(255,255,255,.07)), color-mix(in srgb, var(--nb-panel) 70%, rgba(12,9,30,.9)); border:1px solid rgba(255,255,255,.2); border-radius:12px; -webkit-backdrop-filter:blur(16px) saturate(175%); backdrop-filter:blur(16px) saturate(175%); box-shadow:inset 0 1px 0 rgba(255,255,255,.42), inset 0 -1px 0 rgba(255,255,255,.05), 0 6px 16px rgba(0,0,0,.3); transition:transform .12s ease, box-shadow .2s ease, filter .2s ease; }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn::before { content:''; position:absolute; inset:0; z-index:-1; border-radius:inherit; pointer-events:none; background:radial-gradient(140px circle at var(--mx, 50%) var(--my, 0%), rgba(255,255,255,.38), rgba(255,255,255,0) 62%); opacity:0; transition:opacity .25s ease; }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn:hover { filter:brightness(1.1); box-shadow:inset 0 1px 0 rgba(255,255,255,.62), inset 0 -1px 0 rgba(255,255,255,.08), 0 8px 22px rgba(0,0,0,.36), 0 0 0 1px color-mix(in srgb, var(--nb-accent) 40%, transparent); }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn:hover::before { opacity:1; }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn:active { transform:scale(.97); }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn.nb-primary { color:#0b0716; font-weight:700; background:linear-gradient(180deg, rgba(255,255,255,.5), rgba(255,255,255,.08) 60%, rgba(255,255,255,.12)), var(--nb-accent); border-color:rgba(255,255,255,.4); box-shadow:inset 0 1px 0 rgba(255,255,255,.6), 0 4px 16px color-mix(in srgb, var(--nb-accent) 45%, transparent); }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn.nb-danger { color:#fff; background:linear-gradient(180deg, rgba(255,255,255,.3), rgba(255,255,255,.03) 60%), rgba(255,70,105,.55); border-color:rgba(255,160,180,.35); }",
    ":is(#nb-menu, #nb-accounts, #nb-update) .nb-gbtn:disabled { opacity:.6; cursor:default; transform:none; }",
    "html.nb-home [data-list-item-id=\"guildsnav___home\"] :is(div, a):has(> svg), html.nb-home a[href=\"/channels/@me\"]:has(> svg) { background:var(--nb-home) !important; border-radius:16px !important; }",
    "html.nb-home [data-list-item-id=\"guildsnav___home\"] svg, html.nb-home a[href=\"/channels/@me\"] svg { color:var(--nb-home-fg) !important; fill:var(--nb-home-fg) !important; }",
    "#nb-menu .nb-m-homes { display:grid; grid-template-columns:repeat(6,1fr); gap:6px; padding:0 12px 10px; }",
    "#nb-menu .nb-wipe-cmd { display:flex; flex-direction:column; gap:8px; margin:0 14px 12px; font-size:12px; }",
    "#nb-menu .nb-wipe-cmd[hidden] { display:none; }",
    "#nb-menu .nb-cmd-box { display:flex; align-items:center; gap:8px; padding:8px; border-radius:10px; background:rgba(0,0,0,.35); border:1px solid rgba(255,255,255,.1); }",
    "#nb-menu .nb-cmd-text { flex:1; min-width:0; max-height:96px; overflow:auto; font:11px/1.4 Consolas, monospace; white-space:pre-wrap; word-break:break-all; color:var(--nb-text); user-select:text; }",
    "#nb-menu .nb-copy { padding:6px 10px; font-size:11.5px; }",
    "#nb-menu .nb-close-app { display:block; margin:0; padding:8px 12px; font-size:12px; text-align:center; }",
    "#nb-menu .nb-home-sw { all:unset; box-sizing:border-box; cursor:pointer; height:26px; border-radius:9px; background:var(--sw); box-shadow:inset 0 0 0 1px rgba(255,255,255,.2); transition:transform .12s ease; }",
    "#nb-menu .nb-home-sw:hover { transform:scale(1.08); }",
    "#nb-menu .nb-home-sw.active { box-shadow:0 0 0 2px var(--nb-panel), 0 0 0 4px var(--nb-accent); }",
    "#nb-menu .nb-home-sw.nb-home-def { background:conic-gradient(#5865f2 0 25%, #ed4245 0 50%, #23a55a 0 75%, #faa61a 0); }",
    "#nb-update { position:fixed; inset:0; z-index:2147483645; display:none; align-items:center; justify-content:center; background:rgba(5,4,15,.42); -webkit-backdrop-filter:blur(6px); backdrop-filter:blur(6px); font:13px/1.45 'Segoe UI Variable','Segoe UI',sans-serif; color:var(--nb-text); }",
    "#nb-update.open { display:flex; animation:nb-fade .18s ease-out; }",
    "@keyframes nb-fade { from { opacity:0; } to { opacity:1; } }",
    "@keyframes nb-pop { from { opacity:0; transform:translateY(12px) scale(.96); } to { opacity:1; transform:none; } }",
    "#nb-update .nb-u-card { width:352px; padding:22px 22px 18px; border-radius:24px; background:linear-gradient(115deg, rgba(255,255,255,.18), rgba(255,255,255,0) 42%), linear-gradient(160deg, rgba(255,255,255,.2), rgba(255,255,255,.04)), color-mix(in srgb, var(--nb-panel) 84%, transparent); -webkit-backdrop-filter:blur(30px) saturate(190%); backdrop-filter:blur(30px) saturate(190%); border:1px solid rgba(255,255,255,.24); box-shadow:0 24px 60px rgba(0,0,0,.5), inset 0 1px 0 rgba(255,255,255,.35); animation:nb-pop .28s cubic-bezier(.2,.8,.2,1); }",
    "#nb-update .nb-u-badge { width:44px; height:44px; border-radius:14px; display:grid; place-items:center; background:var(--nb-accent); color:#0b0716; box-shadow:0 8px 20px color-mix(in srgb, var(--nb-accent) 40%, transparent); }",
    "#nb-update .nb-u-badge svg { width:22px; height:22px; fill:none; stroke:currentColor; stroke-width:1.8; stroke-linecap:round; stroke-linejoin:round; }",
    "#nb-update .nb-u-title { margin-top:14px; font-size:17px; font-weight:700; }",
    "#nb-update .nb-u-sub { margin-top:5px; color:var(--nb-muted); font-size:12.5px; }",
    "#nb-update .nb-u-error { margin-top:8px; color:#fca5a5; font-size:12px; }",
    "#nb-update .nb-u-bar { display:none; height:4px; margin-top:14px; border-radius:4px; background:rgba(255,255,255,.1); overflow:hidden; }",
    "#nb-update.busy .nb-u-bar { display:block; }",
    "#nb-update .nb-u-bar::after { content:''; display:block; width:40%; height:100%; border-radius:4px; background:var(--nb-accent); animation:nb-sweep 1.1s ease-in-out infinite; }",
    "#nb-update .nb-u-row { display:flex; gap:8px; margin-top:18px; }",
    "#nb-update .nb-u-row .nb-gbtn { flex:1; padding:9px 12px; font-weight:600; font-size:12.5px; text-align:center; cursor:pointer; }",
    "#nb-update .nb-u-row .nb-gbtn:disabled { cursor:default; }",
    "html.nb-glass #nb-menu.open { animation:nb-liquid .34s cubic-bezier(.3,1.3,.6,1); transform-origin:top left; }",
    "html.nb-glass #nb-accounts.open { animation:nb-liquid .34s cubic-bezier(.3,1.3,.6,1); transform-origin:top right; }",
    "@keyframes nb-liquid { from { opacity:0; transform:translateY(-8px) scale(.94); } to { opacity:1; transform:none; } }",
    "html.nb-glass #nb-menu .nb-m-sep { height:1px; background:linear-gradient(90deg, transparent, rgba(255,255,255,.22), transparent); }",
    "html.nb-glass #nb-menu .nb-opt.active { background:linear-gradient(180deg, rgba(255,255,255,.18), rgba(255,255,255,.05)); box-shadow:inset 0 1px 0 rgba(255,255,255,.3), 0 0 0 1px color-mix(in srgb, var(--sw-accent) 35%, transparent); border-radius:12px; }",
    "html.nb-glass #nb-menu .nb-toggle { background:linear-gradient(180deg, rgba(255,255,255,.26), rgba(255,255,255,.08)); box-shadow:inset 0 1px 2px rgba(0,0,0,.25), inset 0 1px 0 rgba(255,255,255,.18); }",
    "html.nb-glass #nb-menu .nb-toggle:checked { background:linear-gradient(180deg, rgba(255,255,255,.35), rgba(255,255,255,0)), var(--nb-accent); box-shadow:inset 0 1px 2px rgba(0,0,0,.2), 0 0 10px color-mix(in srgb, var(--nb-accent) 45%, transparent); }",
    "html.nb-glass #nb-menu .nb-toggle::after { background:linear-gradient(180deg, #fff, #e9e5ff); box-shadow:0 1px 3px rgba(0,0,0,.35); }",
    "html.nb-glass #nb-menu .nb-toggle:checked::after { background:#0b0716; }",
    "html.nb-glass #nb-titlebar .nb-avatar { background:linear-gradient(180deg, rgba(255,255,255,.35), rgba(255,255,255,.05)), var(--nb-accent); box-shadow:inset 0 1px 0 rgba(255,255,255,.5); }",
    "html.nb-glass #nb-titlebar .nb-dot { box-shadow:0 0 10px var(--nb-accent), inset 0 1px 0 rgba(255,255,255,.7); }",
    "html.nb-glass [class*=\"guilds_\"], html.nb-glass [class*=\"sidebar_\"], html.nb-glass [class*=\"panels_\"] { box-shadow:inset 0 1px 0 rgba(255,255,255,.06); }"
  ]).join("\n");

  var ICON = {
    min: '<svg viewBox="0 0 10 10"><path d="M1 5.5h8"/></svg>',
    max: '<svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7"/></svg>',
    restore: '<svg viewBox="0 0 10 10"><path d="M3.5 1.5h5v5"/><path d="M1.5 3.5h5v5h-5z"/></svg>',
    close: '<svg viewBox="0 0 10 10"><path d="M1.5 1.5l7 7M8.5 1.5l-7 7"/></svg>',
    user: '<svg viewBox="0 0 16 16"><circle cx="8" cy="5.5" r="2.8"/><path d="M2.8 14c.6-2.6 2.6-4 5.2-4s4.6 1.4 5.2 4"/></svg>',
    gear: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="2.3"/><path d="M8 1.6v2.1M8 12.3v2.1M1.6 8h2.1M12.3 8h2.1M3.4 3.4l1.5 1.5M11.1 11.1l1.5 1.5M3.4 12.6l1.5-1.5M11.1 4.9l1.5-1.5"/></svg>'
  };

  function send(cmd) {
    if (window.ipc) window.ipc.postMessage(cmd);
  }

  var throttleOn = prefs.throttle !== false;
  var SLOW_MS = 100;

  var dockOn = prefs.dock === true;
  var lastProfile = "";

  var glassOn = prefs.glass === true;
  var GLASS_SURFACE = /^--(background|bg)-(primary|secondary|tertiary|base-)/;
  var userStore = null;
  function findUserStore() {
    if (userStore) return userStore;
    try {
      var chunk = window.webpackChunkdiscord_app;
      if (!chunk) return null;
      var req = null;
      chunk.push([[Math.random()], {}, function (r) { req = r; }]);
      var mods = req.c;
      for (var k in mods) {
        try {
          var ex = mods[k] && mods[k].exports;
          if (!ex) continue;
          var store = ex.default && ex.default.getCurrentUser ? ex.default : ex.getCurrentUser ? ex : null;
          if (store) { userStore = store; return store; }
        } catch (e) {  }
      }
    } catch (e) {  }
    return null;
  }
  function currentUser() {
    var store = findUserStore();
    if (!store) return null;
    try {
      var user = store.getCurrentUser();
      return user && user.id ? user : null;
    } catch (e) {
      return null;
    }
  }
  function accountCreated(id) {
    try {
      return new Date(Number((BigInt(id) >> 22n) + 1420070400000n)).toISOString();
    } catch (e) {
      return "";
    }
  }
  function readProfile() {
    var panel = document.querySelector('section[class*="panels_"]') || document.querySelector('[class*="panels_"]');
    var user = currentUser();
    var name = "", username = "", id = "", avatar = "";
    if (user) {
      name = user.globalName || user.username || "";
      username = user.username || "";
      id = user.id;
    }
    var loggedOut = location.pathname.indexOf("/login") === 0 || (!user && !!findUserStore());
    if (!user && !panel && !loggedOut) return null;
    if (!user && loggedOut) {
      return {
        name: "N/A", username: "", id: "", joined: "", avatar: "", status: "Signed out",
        accent: current.accent, bg: current.bg
      };
    }
    if (panel) {
      var img = panel.querySelector('img[class*="avatar"]') || panel.querySelector("img");
      avatar = img ? img.src : "";
      if (!name) {
        var tag = panel.querySelector('[class*="nameTag"]');
        var node = tag ? tag.querySelector("div, span") : null;
        var text = node ? node.textContent.trim() : "";
        name = text;
      }
      if (!id) {
        var match = /avatars\/(\d{15,})\//.exec(avatar);
        if (match) id = match[1];
      }
    }
    if (!name) return null;
    return {
      name: name,
      username: username,
      id: id,
      joined: id ? accountCreated(id) : "",
      avatar: avatar,
      status: "Signed in",
      accent: current.accent,
      bg: current.bg
    };
  }
  function reportProfile() {
    if (!dockOn) return;
    var profile = readProfile();
    if (!profile) return;
    var json = JSON.stringify(profile);
    if (json === lastProfile) return;
    lastProfile = json;
    send("profile:" + json);
  }
  var profileTimer = 0;
  function syncProfileTimer() {
    if (dockOn && !profileTimer) profileTimer = setInterval(reportProfile, 3000);
    else if (!dockOn && profileTimer) {
      clearInterval(profileTimer);
      profileTimer = 0;
    }
  }

  var nativeRaf = window.requestAnimationFrame.bind(window);
  var nativeCaf = window.cancelAnimationFrame.bind(window);
  var slowTimers = {};
  var slowSeq = 0;
  function tabbedOut() {
    return document.hidden || !document.hasFocus();
  }
  window.requestAnimationFrame = function (cb) {
    if (!throttleOn || !tabbedOut()) return nativeRaf(cb);
    var id = --slowSeq;
    slowTimers[id] = setTimeout(function () {
      delete slowTimers[id];
      cb(performance.now());
    }, SLOW_MS);
    return id;
  };
  window.cancelAnimationFrame = function (id) {
    if (id < 0) {
      clearTimeout(slowTimers[id]);
      delete slowTimers[id];
    } else {
      nativeCaf(id);
    }
  };

  function rgbToHsl(r, g, b) {
    r /= 255; g /= 255; b /= 255;
    var max = Math.max(r, g, b), min = Math.min(r, g, b), h = 0, s = 0, l = (max + min) / 2;
    if (max !== min) {
      var d = max - min;
      s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
      if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
      else if (max === g) h = (b - r) / d + 2;
      else h = (r - g) / d + 4;
      h *= 60;
    }
    return [h, s * 100, l * 100];
  }

  function hexToRgb(hex) {
    return [parseInt(hex.substr(1, 2), 16), parseInt(hex.substr(3, 2), 16), parseInt(hex.substr(5, 2), 16)];
  }
  function hexHsl(hex) {
    var c = hexToRgb(hex);
    return rgbToHsl(c[0], c[1], c[2]);
  }
  function hslToHex(h, s, l) {
    s /= 100; l /= 100;
    var a = s * Math.min(l, 1 - l);
    var f = function (n) {
      var k = (n + h / 30) % 12;
      return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    };
    return "#" + [f(0), f(8), f(4)].map(function (x) {
      var v = Math.max(0, Math.min(255, Math.round(x * 255)));
      return (v < 16 ? "0" : "") + v.toString(16);
    }).join("");
  }

  function makeCustomTheme(bgHex, accentHex) {
    var b = hexHsl(bgHex);
    if (b[2] > 20) {
      bgHex = hslToHex(b[0], b[1], 20);
      b = hexHsl(bgHex);
    }
    var a = hexHsl(accentHex);
    if (a[2] < 45 || a[2] > 90) {
      accentHex = hslToHex(a[0], a[1], Math.min(90, Math.max(45, a[2])));
      a = hexHsl(accentHex);
    }
    var hue = b[0], tint = Math.min(b[1], 60);
    return {
      id: "custom", name: "Custom", blurb: "Your two colours",
      bg: bgHex, panel: hslToHex(hue, tint, Math.min(b[2] + 4, 25)), accent: accentHex,
      text: hslToHex(hue, Math.min(tint, 35), 93), muted: hslToHex(hue, Math.min(tint, 25), 68),
      hue: hue, tint: tint, accentHue: a[1] >= 8 ? a[0] : hue
    };
  }

  function oklabToRgb(L, a, b) {
    var l = Math.pow(L + 0.3963377774 * a + 0.2158037573 * b, 3);
    var m = Math.pow(L - 0.1055613458 * a - 0.0638541728 * b, 3);
    var s = Math.pow(L - 0.0894841775 * a - 1.2914855480 * b, 3);
    return [
      4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
      -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
      -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
    ].map(function (x) {
      x = Math.min(1, Math.max(0, x));
      x = x <= 0.0031308 ? 12.92 * x : 1.055 * Math.pow(x, 1 / 2.4) - 0.055;
      return Math.round(x * 255);
    });
  }

  var canvas = document.createElement("canvas").getContext("2d");
  function parseColor(value) {
    canvas.fillStyle = "#010203";
    canvas.fillStyle = value;
    var s = canvas.fillStyle;
    if (s === "#010203") return null;
    if (s.charAt(0) === "#") {
      return [parseInt(s.substr(1, 2), 16), parseInt(s.substr(3, 2), 16), parseInt(s.substr(5, 2), 16), 1];
    }
    var n = s.match(/-?[\d.]+/g).map(Number);
    var alpha = n.length > 3 ? n[3] : 1;
    if (s.indexOf("oklab(") === 0) return oklabToRgb(n[0], n[1], n[2]).concat(alpha);
    if (s.indexOf("oklch(") === 0) {
      var h = n[2] * Math.PI / 180;
      return oklabToRgb(n[0], n[1] * Math.cos(h), n[1] * Math.sin(h)).concat(alpha);
    }
    if (s.indexOf("color(") === 0) return [n[0] * 255, n[1] * 255, n[2] * 255, alpha];
    return [n[0], n[1], n[2], alpha];
  }

  var originals = {};
  var applied = {};
  var root = null;
  var customStyle = null;
  function themeById(id) {
    if (id === "custom" && savedCustom) return makeCustomTheme(savedCustom.bg, savedCustom.accent);
    return THEMES.filter(function (t) { return t.id === id; })[0] || THEMES[0];
  }
  var current = themeById(prefs.theme);

  function retheme(theme, fresh) {
    var names;
    if (fresh) {
      Object.keys(applied).forEach(function (name) { root.style.removeProperty(name); });
      applied = {};
      originals = {};
      var cs = getComputedStyle(root);
      names = [];
      for (var i = 0; i < cs.length; i++) {
        if (cs[i].indexOf("--") === 0 && cs[i].indexOf("--nb-") !== 0) names.push(cs[i]);
      }
      names.forEach(function (name) { originals[name] = parseColor(cs.getPropertyValue(name)); });
    } else {
      names = Object.keys(originals);
    }
    var surface = hslLum(theme.hue, theme.tint, 18);
    var next = {};
    names.forEach(function (name) {
      var c = originals[name];
      if (!c) return;
      var hsl = rgbToHsl(c[0], c[1], c[2]);
      var h = hsl[0], s = hsl[1], l = hsl[2];
      if (s > 30 && h >= 170 && h <= 300) { h = theme.accentHue; s = Math.max(s, 62); }
      else if (s <= 30) { h = theme.hue; s = theme.tint; }
      else return;
      if (l > 50) while (l < 100 && contrast(hslLum(h, s, l), surface) < 4.5) l += 0.5;
      var alpha = glassOn && c[3] >= 0.99 && GLASS_SURFACE.test(name) ? 0.72 : c[3];
      var value = "hsl(" + h + " " + s + "% " + l + "% / " + alpha + ")";
      var prev = applied[name];
      var intact = prev && root.style.getPropertyValue(name) === prev.shown &&
        root.style.getPropertyPriority(name) === "important";
      if (!intact || prev.want !== value) root.style.setProperty(name, value, "important");
      next[name] = { want: value, shown: root.style.getPropertyValue(name) };
    });
    Object.keys(applied).forEach(function (name) {
      if (!(name in next)) root.style.removeProperty(name);
    });
    applied = next;
  }

  var styleObserver = null;
  function reapply(fresh) {
    retheme(current, fresh);
    if (styleObserver) styleObserver.takeRecords();
  }

  function hslLum(h, s, l) {
    s /= 100; l /= 100;
    var a = s * Math.min(l, 1 - l);
    var f = function (n) {
      var k = (n + h / 30) % 12;
      return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    };
    var c = [f(0), f(8), f(4)].map(function (x) {
      return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  }

  function contrast(a, b) {
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  }

  var CURSORS = [
    { id: "system", name: "System", shape: '<path d="M9 4v18l4.6-4.4 3 6.4 2.6-1.2-3-6.3H22z" fill="currentColor" stroke-width="1"/>' },
    { id: "cross", name: "Cross", shape: '<path d="M16 3v9.5M16 19.5V29M3 16h9.5M19.5 16H29"/>' },
    { id: "dot", name: "Dot", shape: '<circle cx="16" cy="16" r="3.2" fill="currentColor" stroke="none"/>' },
    { id: "ring", name: "Ring", shape: '<circle cx="16" cy="16" r="9"/>' },
    { id: "corners", name: "Corners", shape: '<path d="M5 12V5h7M20 5h7v7M27 20v7h-7M12 27H5v-7"/>' }
  ];
  function cursorById(id) {
    return CURSORS.filter(function (c) { return c.id === id; })[0] || CURSORS[0];
  }
  var currentCursor = cursorById(prefs.cursor);
  var cursorEl = null;
  var cursorBox = null;
  var cursorOn = false;

  function markCursors() {
    if (!cursorBox) return;
    cursorBox.querySelectorAll(".nb-cur").forEach(function (btn) {
      var on = btn.dataset.id === currentCursor.id;
      btn.classList.toggle("active", on);
      btn.setAttribute("aria-checked", String(on));
    });
  }

  function applyCursor(c, save) {
    currentCursor = c;
    cursorOn = c.id !== "system";
    document.body.classList.toggle("nb-cursor-on", cursorOn);
    if (cursorOn) cursorEl.innerHTML = '<svg viewBox="0 0 32 32">' + c.shape + "</svg>";
    else cursorEl.classList.remove("nb-show");
    if (save) send("cursor:" + c.id);
    markCursors();
  }

  function buildCursor() {
    cursorEl = el("div", "");
    cursorEl.id = "nb-cursor";
    cursorEl.setAttribute("aria-hidden", "true");
    document.body.appendChild(cursorEl);
    document.addEventListener("mousemove", function (e) {
      if (!cursorOn) return;
      cursorEl.style.transform = "translate(" + e.clientX + "px," + e.clientY + "px)";
      cursorEl.classList.add("nb-show");
    }, { passive: true });
    document.documentElement.addEventListener("mouseleave", function () {
      cursorEl.classList.remove("nb-show");
    });
  }

  function renderCursors() {
    cursorBox.textContent = "";
    CURSORS.forEach(function (c) {
      var btn = el("button", "nb-cur");
      btn.type = "button";
      btn.setAttribute("role", "menuitemradio");
      btn.dataset.id = c.id;
      btn.title = c.name;
      btn.innerHTML = '<svg viewBox="0 0 32 32">' + c.shape + "</svg>";
      var label = el("span", "");
      label.textContent = c.name;
      btn.appendChild(label);
      cursorBox.appendChild(btn);
    });
    markCursors();
  }

  var HOMES = [
    { id: "default", name: "Discord logo" },
    { id: "blue", name: "Blue", color: "#3b82f6", fg: "#ffffff" },
    { id: "red", name: "Red", color: "#ef4444", fg: "#ffffff" },
    { id: "green", name: "Green", color: "#22c55e", fg: "#ffffff" },
    { id: "purple", name: "Purple", color: "#8b5cf6", fg: "#ffffff" },
    { id: "orange", name: "Orange", color: "#f97316", fg: "#ffffff" },
    { id: "pink", name: "Pink", color: "#ec4899", fg: "#ffffff" },
    { id: "teal", name: "Teal", color: "#14b8a6", fg: "#ffffff" },
    { id: "yellow", name: "Yellow", color: "#eab308", fg: "#111111" },
    { id: "white", name: "White", color: "#f5f5f5", fg: "#111111" },
    { id: "black", name: "Black", color: "#111111", fg: "#ffffff" }
  ];
  var homeId = prefs.home || "default";
  var homeBox = null;

  function homeById(id) {
    return HOMES.filter(function (h) { return h.id === id; })[0] || HOMES[0];
  }
  function markHomes() {
    if (!homeBox) return;
    homeBox.querySelectorAll(".nb-home-sw").forEach(function (btn) {
      var on = btn.dataset.id === homeId;
      btn.classList.toggle("active", on);
      btn.setAttribute("aria-checked", String(on));
    });
  }
  function applyHome(id) {
    var h = homeById(id);
    homeId = h.id;
    if (h.color) {
      root.style.setProperty("--nb-home", h.color);
      root.style.setProperty("--nb-home-fg", h.fg);
    }
    root.classList.toggle("nb-home", !!h.color);
    markHomes();
  }
  function renderHomes() {
    homeBox.textContent = "";
    HOMES.forEach(function (h) {
      var btn = el("button", "nb-home-sw" + (h.color ? "" : " nb-home-def"));
      btn.type = "button";
      btn.setAttribute("role", "menuitemradio");
      btn.dataset.id = h.id;
      btn.title = h.name;
      if (h.color) btn.style.setProperty("--sw", h.color);
      homeBox.appendChild(btn);
    });
    markHomes();
  }

  var updateEl = null;
  function buildUpdate() {
    var panel = el("div", "");
    panel.id = "nb-update";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "true");
    panel.innerHTML =
      '<div class="nb-u-card">' +
      '<div class="nb-u-badge"><svg viewBox="0 0 16 16"><path d="M8 2.5v7.6M4.9 7.1 8 10.2l3.1-3.1M3 13.5h10"/></svg></div>' +
      '<div class="nb-u-title">Update available</div>' +
      '<div class="nb-u-sub"></div>' +
      '<div class="nb-u-error" hidden></div>' +
      '<div class="nb-u-bar"></div>' +
      '<div class="nb-u-row">' +
      '<button class="nb-u-later nb-gbtn" type="button">Later</button>' +
      '<button class="nb-u-now nb-gbtn nb-primary" type="button">Update now</button></div></div>';
    document.body.appendChild(panel);

    var sub = panel.querySelector(".nb-u-sub");
    var err = panel.querySelector(".nb-u-error");
    var now = panel.querySelector(".nb-u-now");
    var later = panel.querySelector(".nb-u-later");

    function setBusy(busy) {
      panel.classList.toggle("busy", busy);
      now.disabled = busy;
      later.disabled = busy;
    }
    panel.setBusy = setBusy;
    panel.setError = function (text) {
      err.textContent = text || "";
      err.hidden = !text;
    };
    panel.setText = function (text) { sub.textContent = text; };
    later.addEventListener("click", function () {
      if (later.disabled) return;
      panel.classList.remove("open");
      send("update:no");
    });
    now.addEventListener("click", function () {
      if (now.disabled) return;
      setBusy(true);
      panel.setError("");
      panel.setText("Downloading the new version. Nebula restarts when it is ready.");
      send("update:yes");
    });
    return panel;
  }
  window.__nebulaUpdate = function (info) {
    if (!updateEl) updateEl = buildUpdate();
    updateEl.setBusy(false);
    updateEl.setError("");
    updateEl.setText("Nebula " + info.version + " is ready. You have " + info.current + ". Update now, or later.");
    updateEl.classList.add("open");
  };
  window.__nebulaUpdateError = function (text) {
    if (!updateEl) updateEl = buildUpdate();
    updateEl.setBusy(false);
    updateEl.setText("The update did not install. You can try again later.");
    updateEl.setError(text);
    updateEl.querySelector(".nb-u-now").textContent = "Try again";
    updateEl.classList.add("open");
  };

  var menu = null;
  var accountsPanel = null;

  var savedId = prefs.theme;
  var previewing = false;
  var listBox = null;
  var pickBg = null;
  var pickAccent = null;

  function el(tag, cls) {
    var node = document.createElement(tag);
    node.className = cls;
    return node;
  }

  function markActive() {
    if (!listBox) return;
    listBox.querySelectorAll(".nb-opt").forEach(function (opt) {
      var on = opt.dataset.id === current.id;
      opt.classList.toggle("active", on);
      opt.setAttribute("aria-checked", String(on));
    });
  }

  function applyTheme(theme, save) {
    current = theme;
    if (theme.id === "custom") customStyle.textContent = themeRule(theme);
    root.setAttribute("data-nb-theme", theme.id);
    if (save) {
      savedId = theme.id;
      send("theme:" + theme.id);
    }
    reapply(false);
    markActive();
    sendPalette();
  }

  function sendPalette() {
    send("palette:" + JSON.stringify({ accent: current.accent, bg: current.bg, glass: glassOn }));
  }

  function setGlass(on) {
    glassOn = on;
    root.classList.toggle("nb-glass", glassOn);
    send("glass:" + (glassOn ? "on" : "off"));
    reapply(true);
    sendPalette();
  }

  function renderOptions() {
    var list = THEMES.slice();
    if (savedCustom) list.push(themeById("custom"));
    listBox.textContent = "";
    list.forEach(function (t) {
      var opt = el("button", "nb-opt");
      opt.setAttribute("role", "menuitemradio");
      opt.dataset.id = t.id;
      opt.style.setProperty("--sw-bg", t.bg);
      opt.style.setProperty("--sw-accent", t.accent);
      var swatch = el("span", "nb-swatch");
      var text = el("span", "nb-opt-text");
      var name = el("span", "nb-opt-name");
      name.textContent = t.name;
      var blurb = el("span", "nb-opt-blurb");
      blurb.textContent = t.blurb;
      var tick = el("span", "nb-tick");
      tick.innerHTML = "&#10003;";
      text.appendChild(name);
      text.appendChild(blurb);
      opt.appendChild(swatch);
      opt.appendChild(text);
      opt.appendChild(tick);
      listBox.appendChild(opt);
    });
    markActive();
  }

  function syncPickers() {
    var c = savedCustom || themeById(savedId);
    pickBg.value = c.bg;
    pickAccent.value = c.accent;
  }

  function previewPicks() {
    previewing = true;
    applyTheme(makeCustomTheme(pickBg.value, pickAccent.value), false);
  }

  function revertPreview() {
    if (!previewing) return;
    previewing = false;
    applyTheme(themeById(savedId), false);
    syncPickers();
  }

  function saveCustom() {
    var t = makeCustomTheme(pickBg.value, pickAccent.value);
    savedCustom = { bg: t.bg, accent: t.accent };
    previewing = false;
    send("custom:" + JSON.stringify(savedCustom));
    applyTheme(t, true);
    renderOptions();
    syncPickers();
  }

  function buildMenu() {
    var panel = el("div", "");
    panel.id = "nb-menu";
    panel.setAttribute("role", "menu");
    panel.innerHTML =
      '<div class="nb-m-head">Theme</div><div class="nb-m-list"></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Make your own</div>' +
      '<div class="nb-m-custom">' +
      '<label class="nb-pick"><input class="nb-color nb-c-bg" type="color" title="Background">Background</label>' +
      '<label class="nb-pick"><input class="nb-color nb-c-accent" type="color" title="Accent">Accent</label>' +
      '<button class="nb-save nb-gbtn nb-primary" type="button">Save theme</button></div>' +
      '<p class="nb-m-hint">Pick two colours to preview them. Save keeps them.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Look</div>' +
      '<label class="nb-m-row"><span>Liquid glass</span>' +
      '<input class="nb-toggle nb-glass-toggle" type="checkbox" role="switch"' + (glassOn ? " checked" : "") + "></label>" +
      '<p class="nb-m-hint">Frosted, see-through panels in your theme colours.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Cursor</div><div class="nb-m-cursors"></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Discord home button</div><div class="nb-m-homes"></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Power</div>' +
      '<label class="nb-m-row"><span>Slow to 10 FPS when tabbed out</span>' +
      '<input class="nb-toggle nb-throttle-toggle" type="checkbox" role="switch"' + (throttleOn ? " checked" : "") + "></label>" +
      '<p class="nb-m-hint">Saves CPU and GPU while Nebula is in the background.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Right dock</div>' +
      '<label class="nb-m-row"><span>Show clock, weather and profile</span>' +
      '<input class="nb-toggle nb-dock-toggle" type="checkbox" role="switch"' + (dockOn ? " checked" : "") + "></label>" +
      '<p class="nb-m-hint">A panel on the right side of the window.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Setup</div>' +
      '<button class="nb-restart nb-gbtn" type="button">Restart set up</button>' +
      '<div class="nb-confirm" hidden><span>Are you sure? Setup opens again. Your saved accounts are kept.</span>' +
      '<div class="nb-confirm-btns"><button class="nb-yes nb-gbtn nb-primary" type="button">Yes</button><button class="nb-no nb-gbtn" type="button">No</button></div></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Data</div>' +
      '<button class="nb-wipe nb-gbtn nb-danger" type="button">Wipe all data</button>' +
      '<div class="nb-confirm nb-wipe-confirm" hidden><span>This deletes everything Nebula saved: accounts, Discord logins and settings. It also removes Nebula, its shortcuts and every copy of Nebula.exe. Nothing can be undone.</span>' +
      '<div class="nb-confirm-btns"><button class="nb-wipe-yes nb-gbtn nb-danger" type="button">Continue</button><button class="nb-wipe-no nb-gbtn" type="button">Cancel</button></div></div>' +
      '<div class="nb-wipe-cmd" hidden><span>Open powershell as administrator and run this</span>' +
      '<div class="nb-cmd-box"><code class="nb-cmd-text"></code><button class="nb-copy nb-gbtn" type="button">Copy</button></div>' +
      '<button class="nb-close-app nb-gbtn nb-danger" type="button">Close app</button></div>';
    document.body.appendChild(panel);

    listBox = panel.querySelector(".nb-m-list");
    pickBg = panel.querySelector(".nb-c-bg");
    pickAccent = panel.querySelector(".nb-c-accent");
    cursorBox = panel.querySelector(".nb-m-cursors");
    homeBox = panel.querySelector(".nb-m-homes");
    renderOptions();
    syncPickers();
    renderCursors();
    renderHomes();

    panel.addEventListener("click", function (e) {
      var home = e.target.closest(".nb-home-sw");
      if (home) {
        applyHome(home.dataset.id);
        send("home:" + homeId);
        return;
      }
      if (e.target.closest(".nb-wipe")) {
        panel.querySelector(".nb-wipe").hidden = true;
        panel.querySelector(".nb-wipe-confirm").hidden = false;
        return;
      }
      if (e.target.closest(".nb-wipe-no")) {
        panel.querySelector(".nb-wipe-confirm").hidden = true;
        panel.querySelector(".nb-wipe").hidden = false;
        return;
      }
      if (e.target.closest(".nb-wipe-yes")) {
        send("wipe:all");
        return;
      }
      if (e.target.closest(".nb-copy")) {
        copyText(panel.querySelector(".nb-cmd-text").textContent, e.target.closest(".nb-copy"));
        return;
      }
      if (e.target.closest(".nb-close-app")) {
        send("wipe:close");
        return;
      }
      if (e.target.closest(".nb-restart")) {
        panel.querySelector(".nb-restart").hidden = true;
        panel.querySelector(".nb-confirm").hidden = false;
        return;
      }
      if (e.target.closest(".nb-no")) {
        panel.querySelector(".nb-confirm").hidden = true;
        panel.querySelector(".nb-restart").hidden = false;
        return;
      }
      if (e.target.closest(".nb-yes")) {
        closeMenu();
        send("setup:restart");
        return;
      }
      var cur = e.target.closest(".nb-cur");
      if (cur) {
        applyCursor(cursorById(cur.dataset.id), true);
        return;
      }
      var opt = e.target.closest(".nb-opt");
      if (!opt) return;
      previewing = false;
      applyTheme(themeById(opt.dataset.id), true);
    });
    pickBg.addEventListener("input", previewPicks);
    pickAccent.addEventListener("input", previewPicks);
    panel.querySelector(".nb-save").addEventListener("click", saveCustom);
    panel.querySelector(".nb-glass-toggle").addEventListener("change", function (e) {
      setGlass(e.target.checked);
    });
    panel.querySelector(".nb-throttle-toggle").addEventListener("change", function (e) {
      throttleOn = e.target.checked;
      send("throttle:" + (throttleOn ? "on" : "off"));
    });
    panel.querySelector(".nb-dock-toggle").addEventListener("change", function (e) {
      dockOn = e.target.checked;
      send("dock:" + (dockOn ? "on" : "off"));
      syncProfileTimer();
      reportProfile();
    });
    return panel;
  }

  window.__nebulaWipeReady = function (command) {
    var panel = document.getElementById("nb-menu");
    if (!panel) return;
    panel.querySelector(".nb-cmd-text").textContent = command;
    panel.querySelector(".nb-wipe-confirm").hidden = true;
    panel.querySelector(".nb-wipe-cmd").hidden = false;
  };

  function copyText(text, btn) {
    function done(ok) {
      btn.textContent = ok ? "Copied" : "Copy failed";
      setTimeout(function () { btn.textContent = "Copy"; }, 1500);
    }
    function fallback() {
      var area = document.createElement("textarea");
      area.value = text;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      var ok = false;
      try { ok = document.execCommand("copy"); } catch (err) { ok = false; }
      area.remove();
      done(ok);
    }
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(function () { done(true); }, fallback);
    } else {
      fallback();
    }
  }

  var accountList = [];

  function setInputValue(input, value) {
    var setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  window.__nebulaFill = function (creds) {
    var tries = 0;
    function find(selector) {
      var all = document.querySelectorAll(selector);
      for (var i = 0; i < all.length; i++) {
        if (!all[i].closest("#nb-accounts")) return all[i];
      }
      return null;
    }
    var timer = setInterval(function () {
      tries++;
      var email = find('input[name="email"]') || find('input[type="email"]');
      var pass = find('input[name="password"]') || find('input[type="password"]');
      if (email && pass) {
        clearInterval(timer);
        setInputValue(email, creds.email);
        setInputValue(pass, creds.password);
        var submit = document.querySelector('button[type="submit"]');
        if (submit) setTimeout(function () { submit.click(); }, 150);
      } else if (tries > 40) {
        clearInterval(timer);
      }
    }, 250);
  };

  function buildAccounts() {
    var panel = el("div", "");
    panel.id = "nb-accounts";
    panel.innerHTML =
      '<div class="nb-acc-head">Accounts</div>' +
      '<div class="nb-acc-list"></div>' +
      '<div class="nb-acc-add">' +
      '<div class="nb-acc-form"><input class="nb-in-name" type="text" maxlength="32" placeholder="Account name" spellcheck="false"></div>' +
      '<div class="nb-acc-form"><input class="nb-in-email" type="email" maxlength="254" placeholder="Email" spellcheck="false" autocomplete="off"></div>' +
      '<div class="nb-acc-form"><input class="nb-in-pass" type="password" maxlength="1024" placeholder="Password" autocomplete="off">' +
      '<button class="nb-acc-save nb-gbtn nb-primary">Save</button></div><div class="nb-acc-error"></div></div>';
    document.body.appendChild(panel);

    var nameInput = panel.querySelector(".nb-in-name");
    var emailInput = panel.querySelector(".nb-in-email");
    var passInput = panel.querySelector(".nb-in-pass");
    var errorBox = panel.querySelector(".nb-acc-error");

    function setError(text) {
      errorBox.textContent = text || "";
    }

    function renderList() {
      var box = panel.querySelector(".nb-acc-list");
      box.textContent = "";
      if (!accountList.length) {
        var empty = el("div", "nb-acc-empty");
        empty.textContent = "No saved accounts yet.";
        box.appendChild(empty);
        return;
      }
      accountList.forEach(function (a) {
        var row = el("div", "nb-acc-row");
        var pick = el("button", "nb-acc-switch");
        pick.dataset.act = "switch";
        pick.dataset.id = a.id;
        pick.title = "Switch to " + a.name;
        var letter = el("span", "nb-acc-letter");
        letter.textContent = (a.name.charAt(0) || "?").toUpperCase();
        var name = el("span", "nb-acc-name");
        name.textContent = a.name;
        pick.appendChild(letter);
        pick.appendChild(name);
        var remove = el("button", "nb-acc-remove");
        remove.dataset.act = "remove";
        remove.dataset.id = a.id;
        remove.title = "Remove " + a.name;
        remove.textContent = "✕";
        row.appendChild(pick);
        row.appendChild(remove);
        box.appendChild(row);
      });
    }

    window.__nebulaSetAccounts = function (status) {
      accountList = status.accounts || [];
      setError(status.error);
      if (status.added) {
        nameInput.value = "";
        emailInput.value = "";
        passInput.value = "";
      }
      renderList();
    };

    function save() {
      var name = nameInput.value.trim();
      var email = emailInput.value.trim();
      var password = passInput.value;
      if (!name) return setError("Enter a name for this account.");
      if (!email) return setError("Enter the email for this account.");
      if (!password) return setError("Enter the password for this account.");
      setError("");
      send(JSON.stringify({ op: "add", name: name, email: email, password: password }));
    }

    panel.addEventListener("click", function (e) {
      var button = e.target.closest("button");
      if (e.target.closest(".nb-acc-save")) return save();
      if (!button || !button.dataset.id) return;
      if (button.dataset.act === "switch") {
        close();
        send(JSON.stringify({ op: "switch", id: button.dataset.id }));
      } else if (button.dataset.act === "remove") {
        send(JSON.stringify({ op: "remove", id: button.dataset.id }));
      }
    });
    panel.addEventListener("keydown", function (e) {
      if (e.key === "Enter" && e.target.tagName === "INPUT") save();
    });

    function close() {
      panel.classList.remove("open");
    }
    function open() {
      closeMenu();
      setError("");
      panel.classList.add("open");
      send(JSON.stringify({ op: "list" }));
    }
    panel.open = open;
    panel.close = close;
    panel.toggle = function () {
      if (panel.classList.contains("open")) close();
      else open();
    };
    return panel;
  }

  function closeMenu() {
    if (!menu) return;
    revertPreview();
    menu.classList.remove("open");
    var btn = document.querySelector("#nb-titlebar .nb-settings");
    if (btn) btn.setAttribute("aria-expanded", "false");
  }
  function toggleMenu() {
    if (menu.classList.contains("open")) return closeMenu();
    accountsPanel.close();
    menu.classList.add("open");
    document.querySelector("#nb-titlebar .nb-settings").setAttribute("aria-expanded", "true");
  }

  var maxBtn = null;

  function buildTitlebar() {
    var bar = document.createElement("div");
    bar.id = "nb-titlebar";
    bar.innerHTML =
      '<button class="nb-settings" data-act="settings" title="Nebula settings" aria-label="Nebula settings" aria-haspopup="menu" aria-expanded="false">' + ICON.gear + "</button>" +
      '<div class="nb-brand"><span class="nb-dot"></span>Nebula</div><div class="nb-spacer"></div>' +
      '<button class="nb-account" data-act="accounts" title="Accounts" aria-label="Accounts"><span class="nb-avatar">' + ICON.user + "</span></button>" +
      '<span class="nb-sep"></span>' +
      '<button class="nb-wc" data-act="minimize" title="Minimize" aria-label="Minimize">' + ICON.min + "</button>" +
      '<button class="nb-wc" data-act="maximize" title="Maximize" aria-label="Maximize">' + ICON.max + "</button>" +
      '<button class="nb-wc nb-close" data-act="close" title="Close" aria-label="Close">' + ICON.close + "</button>";
    document.body.appendChild(bar);

    maxBtn = bar.querySelector('[data-act="maximize"]');
    window.__nebulaMaximized = function (on) {
      maxBtn.innerHTML = on ? ICON.restore : ICON.max;
      maxBtn.title = on ? "Restore" : "Maximize";
      maxBtn.setAttribute("aria-label", maxBtn.title);
    };

    bar.addEventListener("mousedown", function (e) {
      if (e.button !== 0 || e.target.closest("button")) return;
      send(e.detail === 2 ? "maximize" : "drag");
    });
    bar.addEventListener("click", function (e) {
      var button = e.target.closest("button");
      if (!button) return;
      if (button.dataset.act === "settings") toggleMenu();
      else if (button.dataset.act === "accounts") {
        closeMenu();
        accountsPanel.toggle();
      } else send(button.dataset.act);
    });
  }

  function wireDismiss() {
    document.addEventListener("mousedown", function (e) {
      if (menu.classList.contains("open") && !menu.contains(e.target) && !e.target.closest(".nb-settings")) closeMenu();
      if (accountsPanel.classList.contains("open") && !accountsPanel.contains(e.target) && !e.target.closest(".nb-account")) accountsPanel.close();
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape") {
        closeMenu();
        accountsPanel.close();
      }
    });
  }

  function build() {
    root = document.documentElement;
    var style = document.createElement("style");
    style.id = "nb-chrome-css";
    style.textContent = STYLE;
    document.head.appendChild(style);
    customStyle = document.createElement("style");
    customStyle.id = "nb-custom-css";
    if (current.id === "custom") customStyle.textContent = themeRule(current);
    document.head.appendChild(customStyle);

    menu = buildMenu();
    accountsPanel = buildAccounts();
    buildTitlebar();
    buildCursor();
    applyCursor(currentCursor, false);
    wireDismiss();
    root.setAttribute("data-nb-theme", current.id);
    applyHome(homeId);
    document.addEventListener("pointermove", function (e) {
      var btn = e.target.closest ? e.target.closest(".nb-gbtn") : null;
      if (!btn) return;
      var box = btn.getBoundingClientRect();
      btn.style.setProperty("--mx", (e.clientX - box.left) + "px");
      btn.style.setProperty("--my", (e.clientY - box.top) + "px");
    }, { passive: true });
    if (document.readyState === "complete") send("app:ready");
    else window.addEventListener("load", function () { send("app:ready"); }, { once: true });
    var ambient = el("div", "");
    ambient.id = "nb-ambient";
    ambient.setAttribute("aria-hidden", "true");
    ambient.innerHTML = "<i></i><i></i><i></i>";
    document.body.appendChild(ambient);
    root.classList.toggle("nb-glass", glassOn);
    reapply(true);
    sendPalette();
    send(JSON.stringify({ op: "list" }));
    syncProfileTimer();
    if (location.pathname.indexOf("/login") === 0) send(JSON.stringify({ op: "login-page" }));

    var lastClass = root.className;
    new MutationObserver(function () {
      if (root.className === lastClass) return;
      // Discord rewrites <html>'s class list on menu switches, dropping our classes.
      root.classList.toggle("nb-glass", glassOn);
      applyHome(homeId);
      lastClass = root.className;
      reapply(true);
    }).observe(root, { attributes: true, attributeFilter: ["class"] });
    styleObserver = new MutationObserver(function () { reapply(false); });
    styleObserver.observe(root, { attributes: true, attributeFilter: ["style"] });
    new MutationObserver(function (records) {
      for (var i = 0; i < records.length; i++) {
        var nodes = records[i].addedNodes;
        for (var j = 0; j < nodes.length; j++) {
          var name = nodes[j].nodeName;
          if (name === "STYLE" || name === "LINK") return reapply(true);
        }
      }
    }).observe(document.head, { childList: true });
    window.addEventListener("load", function () { reapply(true); });
    document.addEventListener("keydown", function (e) {
      if (e.key !== "F12") return;
      e.preventDefault();
      if (!e.repeat) send("split");
    }, true);
  }

  function syncToggles() {
    if (!menu) return;
    menu.querySelector(".nb-glass-toggle").checked = glassOn;
    menu.querySelector(".nb-throttle-toggle").checked = throttleOn;
    menu.querySelector(".nb-dock-toggle").checked = dockOn;
  }

  window.__nebulaApply = function (p) {
    savedCustom = p.custom || null;
    savedId = p.theme;
    throttleOn = p.throttle !== false;
    dockOn = p.dock === true;
    glassOn = p.glass === true;
    homeId = p.home || "default";
    previewing = false;
    root.classList.toggle("nb-glass", glassOn);
    applyCursor(cursorById(p.cursor), false);
    applyHome(homeId);
    applyTheme(themeById(savedId), false);
    reapply(true);
    renderOptions();
    syncPickers();
    syncToggles();
    syncProfileTimer();
  };

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", build, { once: true });
  else build();
})();
