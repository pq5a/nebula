// Nebula's in-page UI: the title bar, settings, saved accounts, the friend messenger and the update
// prompt. It also themes Discord, draws the glass, cursor, font and background picture, slows the
// page down in the background, skips needless canvas wipes, runs the keyboard shortcuts, asks for
// backups, and finds the profile and looked-up users for the dock.
// Nebula defines `window.__nebulaPrefs` and `window.__nebulaStyle` before this runs.
(function () {
  "use strict";

  // Read once and taken away at once, as every other script on the page could read them too.
  var startPrefs = window.__nebulaPrefs || {};
  var chromeCss = window.__nebulaStyle || "";
  delete window.__nebulaPrefs;
  delete window.__nebulaStyle;

  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.top !== window || window.__nebulaChrome) return;
  window.__nebulaChrome = true;
  // The dev build's menu, whose script runs before this one.
  var hasDevMenu = window.__nebulaDevStyle !== undefined;
  // Discord removes `localStorage` from the page later on.
  var storage = null;
  try { storage = window.localStorage; } catch (error) { storage = null; }

  // ---------------------------------------------------------------- constants

  var THEMES = [
    { id: "nebula", name: "Nebula", blurb: "Deep violet with a soft glow", bg: "#0d0a1f", panel: "#15112e", accent: "#a78bfa", text: "#ede9ff", muted: "#a59dd0", hue: 258, tint: 55, accentHue: 262 },
    { id: "midnight", name: "Midnight", blurb: "Cold blue, crisp edges", bg: "#05080f", panel: "#0a1322", accent: "#38bdf8", text: "#dbeafe", muted: "#8fa3bd", hue: 212, tint: 50, accentHue: 198 },
    { id: "ember", name: "Ember", blurb: "Warm dark with orange heat", bg: "#140a08", panel: "#22120d", accent: "#fb923c", text: "#ffedd5", muted: "#c09a86", hue: 22, tint: 48, accentHue: 24 },
    { id: "aurora", name: "Aurora", blurb: "Teal green, cool and calm", bg: "#07130f", panel: "#0c1d18", accent: "#34d399", text: "#d9fbeb", muted: "#7aa893", hue: 165, tint: 50, accentHue: 160 },
    { id: "rose", name: "Rose", blurb: "Soft pink on deep plum", bg: "#170a12", panel: "#251020", accent: "#f472b6", text: "#ffe4f1", muted: "#b38a9e", hue: 330, tint: 50, accentHue: 330 },
    { id: "forest", name: "Forest", blurb: "Moss green, earthy and quiet", bg: "#09120a", panel: "#0f1d12", accent: "#84cc16", text: "#e6f5d9", muted: "#86a374", hue: 105, tint: 45, accentHue: 100 },
    { id: "solar", name: "Solar", blurb: "Gold on warm charcoal", bg: "#15110a", panel: "#221b0e", accent: "#fbbf24", text: "#fef3c7", muted: "#b5a074", hue: 42, tint: 50, accentHue: 40 },
    { id: "graphite", name: "Graphite", blurb: "Neutral grey, no colour cast", bg: "#0b0c0f", panel: "#16181d", accent: "#94a3b8", text: "#e2e8f0", muted: "#8b95a4", hue: 215, tint: 8, accentHue: 215 },
    { id: "eclipse", name: "Eclipse", blurb: "True black, white light", bg: "#000000", panel: "#0d0d0d", accent: "#e5e5e5", text: "#f5f5f5", muted: "#9a9a9a", hue: 0, tint: 0, accentHue: 0 },
    { id: "crimson", name: "Crimson", blurb: "Bright red on near black", bg: "#12060a", panel: "#200b11", accent: "#ff5c6c", text: "#ffe4e6", muted: "#b58089", hue: 350, tint: 45, accentHue: 354 },
    { id: "orchid", name: "Orchid", blurb: "Electric magenta at dusk", bg: "#130717", panel: "#200d27", accent: "#e879f9", text: "#fbe8ff", muted: "#aa86b5", hue: 288, tint: 48, accentHue: 292 },
    { id: "mocha", name: "Mocha", blurb: "Cream on dark coffee", bg: "#14100d", panel: "#211a15", accent: "#dcb999", text: "#f6ebe1", muted: "#a59384", hue: 28, tint: 22, accentHue: 29 }
  ];

  // What Nebula's own bars and menus wear under full performance. Discord then keeps its own colours.
  var PERFORMANCE_THEME = { id: "performance", name: "Full performance", blurb: "", bg: "#121214", panel: "#1c1d22", accent: "#5865f2", text: "#f2f3f5", muted: "#a0a3ab", hue: 230, tint: 8, accentHue: 235 };

  var CURSORS = [
    { id: "system", name: "System", shape: '<path d="M9 4v18l4.6-4.4 3 6.4 2.6-1.2-3-6.3H22z" fill="currentColor" stroke-width="1"/>' },
    { id: "cross", name: "Cross", shape: '<path d="M16 3v9.5M16 19.5V29M3 16h9.5M19.5 16H29"/>' },
    { id: "dot", name: "Dot", shape: '<circle cx="16" cy="16" r="3.2" fill="currentColor" stroke="none"/>' },
    { id: "ring", name: "Ring", shape: '<circle cx="16" cy="16" r="9"/>' },
    { id: "corners", name: "Corners", shape: '<path d="M5 12V5h7M20 5h7v7M27 20v7h-7M12 27H5v-7"/>' }
  ];

  // All of these come with Windows. prefs.rs has the same ids.
  var FONTS = [
    { id: "default", name: "Default" },
    { id: "sans", name: "Sans", family: "'Segoe UI Variable Text', 'Segoe UI', sans-serif" },
    { id: "serif", name: "Serif", family: "Georgia, serif" },
    { id: "mono", name: "Mono", family: "'Cascadia Mono', Consolas, monospace" },
    { id: "classic", name: "Classic", family: "'Times New Roman', serif" },
    { id: "humanist", name: "Humanist", family: "'Trebuchet MS', sans-serif" },
    { id: "wide", name: "Wide", family: "Verdana, sans-serif" },
    { id: "narrow", name: "Narrow", family: "'Bahnschrift SemiCondensed', Bahnschrift, 'Arial Narrow', sans-serif" },
    { id: "comic", name: "Comic", family: "'Comic Sans MS', cursive" },
    { id: "handwritten", name: "Handwritten", family: "'Segoe Print', cursive" }
  ];

  var HOME_COLORS = [
    { id: "default", name: "Discord's own colour" },
    { id: "blue", name: "Blue", color: "#3b82f6", foreground: "#ffffff" },
    { id: "red", name: "Red", color: "#ef4444", foreground: "#ffffff" },
    { id: "green", name: "Green", color: "#22c55e", foreground: "#ffffff" },
    { id: "purple", name: "Purple", color: "#8b5cf6", foreground: "#ffffff" },
    { id: "orange", name: "Orange", color: "#f97316", foreground: "#ffffff" },
    { id: "pink", name: "Pink", color: "#ec4899", foreground: "#ffffff" },
    { id: "teal", name: "Teal", color: "#14b8a6", foreground: "#ffffff" },
    { id: "yellow", name: "Yellow", color: "#eab308", foreground: "#111111" },
    { id: "white", name: "White", color: "#f5f5f5", foreground: "#111111" },
    { id: "black", name: "Black", color: "#111111", foreground: "#ffffff" }
  ];

  var ICONS = {
    minimize: '<svg viewBox="0 0 12 12"><path d="M2 6.5h8"/></svg>',
    maximize: '<svg viewBox="0 0 12 12"><rect x="2" y="2" width="8" height="8" rx="2"/></svg>',
    restore: '<svg viewBox="0 0 12 12"><path d="M4.4 1.8h4a1.8 1.8 0 0 1 1.8 1.8v4"/><rect x="1.8" y="4" width="6.2" height="6.2" rx="1.6"/></svg>',
    close: '<svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg>',
    message: '<svg viewBox="0 0 16 16"><path d="M4 2.8h8a1.8 1.8 0 0 1 1.8 1.8v4.8a1.8 1.8 0 0 1-1.8 1.8H7.6L4.6 13.6v-2.4H4a1.8 1.8 0 0 1-1.8-1.8V4.6A1.8 1.8 0 0 1 4 2.8Z"/><path d="M5.2 5.8h5.6M5.2 8.2h3.6"/></svg>',
    lock: '<svg viewBox="0 0 16 16"><rect x="3" y="7" width="10" height="6.8" rx="1.8"/><path d="M5.2 7V5a2.8 2.8 0 0 1 5.6 0v2M8 9.6v1.6"/></svg>',
    user: '<svg viewBox="0 0 16 16"><circle cx="8" cy="5.5" r="2.8"/><path d="M2.8 14c.6-2.6 2.6-4 5.2-4s4.6 1.4 5.2 4"/></svg>',
    settings: '<svg viewBox="0 0 16 16"><path d="M2 4.6h6M12.4 4.6H14M2 11.4h1.6M8 11.4h6"/><circle cx="10.2" cy="4.6" r="2.1"/><circle cx="5.8" cy="11.4" r="2.1"/></svg>',
    info: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.9"/><path d="M8 7.4v3.7M8 4.9h.01"/></svg>',
    discord: '<svg class="nb-logo" viewBox="0 0 24 24"><path d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189z"/></svg>',
    github: '<svg class="nb-logo" viewBox="0 0 24 24"><path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"/></svg>',
    pin: '<svg viewBox="0 0 16 16"><path d="M8 14.2S3.2 10 3.2 6.6a4.8 4.8 0 0 1 9.6 0C12.8 10 8 14.2 8 14.2z"/><circle cx="8" cy="6.6" r="1.7"/></svg>',
    clock: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.8"/><path d="M8 4.8V8l2.2 1.5"/></svg>',
    search: '<svg viewBox="0 0 16 16"><circle cx="7" cy="7" r="4.2"/><path d="M10.2 10.2 13.4 13.4"/></svg>',
    chevron: '<svg viewBox="0 0 16 16"><path d="M4.5 6.2 8 9.7l3.5-3.5"/></svg>',
    theme: '<svg viewBox="0 0 16 16"><path d="M8 2.2a5.8 5.8 0 1 0 0 11.6c1 0 1.4-.7 1.1-1.5-.4-1.1.3-2 1.4-2h1.2c1.3 0 2.1-.9 2.1-2.2C13.8 4.7 11.2 2.2 8 2.2z"/><path d="M5.2 7.5h.01M7.3 5.1h.01M10.3 5.6h.01"/></svg>',
    look: '<svg viewBox="0 0 16 16"><rect x="2.2" y="3" width="11.6" height="10" rx="2"/><path d="m2.6 11.2 3-3 2.6 2.6 2-2 3.2 3"/><circle cx="10.6" cy="6" r=".9"/></svg>',
    widgets: '<svg viewBox="0 0 16 16"><rect x="2.4" y="2.4" width="4.6" height="4.6" rx="1.2"/><rect x="9" y="2.4" width="4.6" height="4.6" rx="1.2"/><rect x="2.4" y="9" width="4.6" height="4.6" rx="1.2"/><rect x="9" y="9" width="4.6" height="4.6" rx="1.2"/></svg>',
    power: '<svg viewBox="0 0 16 16"><path d="M8.8 1.8 3.6 9h3.8l-.6 5.2L12.4 7H8.4z"/></svg>',
    data: '<svg viewBox="0 0 16 16"><ellipse cx="8" cy="4" rx="5" ry="1.9"/><path d="M3 4v8c0 1.05 2.24 1.9 5 1.9s5-.85 5-1.9V4M3 8c0 1.05 2.24 1.9 5 1.9S13 9.05 13 8"/></svg>',
    window: '<svg viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="1.8"/><path d="M2 6.2h12M4.4 4.6h.01M6.4 4.6h.01"/></svg>',
    keyboard: '<svg viewBox="0 0 16 16"><rect x="1.6" y="4" width="12.8" height="8" rx="1.8"/><path d="M4.2 6.7h.01M6.7 6.7h.01M9.2 6.7h.01M11.7 6.7h.01M5.4 9.6h5.2"/></svg>',
    download: '<svg viewBox="0 0 16 16"><path d="M8 2.5v7.6M4.9 7.1 8 10.2l3.1-3.1M3 13.5h10"/></svg>'
  };

  // Discord variables that turn slightly see-through under liquid glass.
  var GLASS_SURFACE = /^--(background|bg)-(primary|secondary|tertiary|base-)/;
  // Text and icons drawn on top of the accent colour.
  var ON_ACCENT = /^--(control-primary|button-filled-brand|badge-primary)-(text|icon)/;
  // Text on Nebula's own accent-coloured buttons, and how much shine each kind leaves readable.
  var DARK_ON_ACCENT = { color: "#0b0716", shine: [0.5, 0.08, 0.12] };
  var LIGHT_ON_ACCENT = { color: "#ffffff", shine: [0.1, 0, 0.02] };
  // Below this contrast the light account symbol is hard to see on the accent colour.
  var MIN_SYMBOL_CONTRAST = 3;
  var MIN_ZOOM = 50;
  var MAX_ZOOM = 200;
  var ZOOM_STEP = 10;
  var THEME_CODE = /^NB1-([0-9a-f]{6})-([0-9a-f]{6})$/i;
  // A picture is shrunk to this many pixels a side to find its colours.
  var SAMPLE_SIDE = 64;
  // A picture with fewer colourful pixels than this share counts as grey.
  var MIN_VIVID_SHARE = 0.01;
  // The right scrollbar keeps all but this much of its width where the resize edge lies over it.
  var EDGE_WIDTH = 5;
  var PLACE_SEARCH_DELAY_MS = 250;
  // How long a colour picker rests before the whole page takes its colour.
  var COLOR_SETTLE_MS = 250;
  var THROTTLED_FRAME_MS = 100;
  // How long after the last input the glass colours come to rest, and how gently.
  var DRIFT_REST_MS = 8000;
  var DRIFT_EASE_MS = 1200;
  var DRIFT_STEP_MS = 100;
  // The longest one step may move the colours on.
  var DRIFT_MAX_STEP_MS = 150;
  var IDLE_CHECK_MS = 1000;
  var PROFILE_POLL_MS = 3000;
  // Discord has no user while it connects either, so only after this long does that mean signed out.
  var SIGNED_OUT_AFTER_MS = 15000;
  // How long the login form may take to appear after switching accounts.
  var LOGIN_WAIT_MS = 60000;
  // How long the arrow keys rest on a choice before it is made.
  var CHOICE_SETTLE_MS = 150;
  var DISCORD_BRAND = "#5865f2";
  var INVITE_URL = "https://discord.gg/59pW6tTu4N";
  var REPO_URL = "https://github.com/pq5a/nebula";
  var DISCORD_EPOCH_MS = 1420070400000n;
  // Searching all of Discord's code takes a moment, so each failed search waits longer before the next.
  var SEARCH_WAIT_MS = 1000;
  var MAX_SEARCH_WAIT_MS = 60000;
  // Larger pictures are shrunk to this. More would only cost memory.
  var MAX_BACKGROUND_SIDE = 2560;
  // The home button is 40 pixels wide. This stays sharp when zoomed in or on a dense screen.
  var HOME_PICTURE_SIDE = 128;
  // prefs.rs has the same.
  var CURSOR_SIDE = 32;
  // How solid Discord's surfaces stay over a background picture. They stack two deep.
  var WALL_BASE_ALPHA = 0.3;
  var WALL_SURFACE_ALPHA = 0.45;
  // Dark text needs more of a light surface left.
  var LIGHT_WALL_ALPHA = 0.6;
  var GLASS_ALPHA = 0.72;
  // The liquid glass sliders, in the order they are saved. `base` is the look each surface was drawn
  // for, and the dock knows the same numbers.
  var GLASS_SLIDERS = [
    { name: "Blur", max: 60, base: 24, unit: " px", keys: "frosted" },
    { name: "Opacity", max: 100, base: 50, unit: "%", keys: "transparent transparency see-through solid clear" },
    { name: "Colour", max: 200, base: 100, unit: "%", keys: "color saturation vivid" },
    { name: "Shine", max: 200, base: 100, unit: "%", keys: "edge highlight light reflection" }
  ];
  var GLASS_DEFAULTS = GLASS_SLIDERS.map(function (slider) { return slider.base; });
  // How long a glass slider that was let go rests before the whole client follows. The arrow keys
  // let go after every step.
  var GLASS_SETTLE_MS = 150;
  // Text is lifted as if on a surface at least this bright, as pictures shine through.
  var WALL_LUMINANCE = 0.05;
  // In light mode a picture can only darken the surfaces, so text is checked against this at most.
  var LIGHT_WALL_LUMINANCE = 0.7;
  var MIN_TEXT_CONTRAST = 4.5;
  // Light mode's fainter colours are surfaces and borders rather than text.
  var MIN_FOREGROUND_CONTRAST = 3;

  // ---------------------------------------------------------------- state

  function clampZoom(percent) {
    return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(percent)));
  }

  function readSettings(prefs) {
    var saved = {
      performance: prefs.performance === true,
      themeId: prefs.theme || "nebula",
      customColors: prefs.custom || null,
      throttle: prefs.throttle !== false,
      cursorId: prefs.cursor || "system",
      cursorPicture: prefs.cursorPicture || "",
      // Which part of the user's own pointer clicks.
      cursorPoint: !prefs.cursorPicture || /^0,0;/.test(prefs.cursorPicture) ? "tip" : "centre",
      fontId: prefs.font || "default",
      glass: prefs.glass === true,
      glassLook: prefs.glassLook || GLASS_DEFAULTS.slice(),
      wallSides: prefs.wallSides === true,
      homeId: prefs.home || "default",
      homeLogo: prefs.homeLogo === true,
      homePicture: prefs.homePicture || "",
      dock: prefs.dock === true,
      dockSide: prefs.dockSide || "right",
      hiddenWidgets: prefs.hiddenWidgets || [],
      blur: prefs.blur || 0,
      weatherPlace: prefs.weatherPlace || null,
      clockPlace: prefs.clockPlace || null,
      zoom: clampZoom(prefs.zoom || 100),
      onTop: prefs.onTop === true,
      closeToTray: prefs.closeToTray === true,
      startup: prefs.startup === true,
      badge: prefs.badge !== false,
      clockHours: String(prefs.clockHours || "auto"),
      tempUnit: prefs.tempUnit || "c",
      hasPin: prefs.hasPin === true,
      version: prefs.version || "",
      canUpdate: prefs.canUpdate === true
    };
    // Full performance only covers the saved looks. They are read again once it is off.
    if (saved.performance) {
      Object.assign(saved, { themeId: PERFORMANCE_THEME.id, glass: false, wallSides: false, cursorId: "system", fontId: "default", homeId: "default", homeLogo: false, homePicture: "", throttle: true });
    }
    return saved;
  }

  var settings = readSettings(startPrefs);
  var currentTheme = themeById(settings.themeId);
  var isPreviewingTheme = false;
  var rootElement = null;

  // ---------------------------------------------------------------- helpers

  function send(message) {
    if (window.ipc) window.ipc.postMessage(message);
  }

  // Makes a function for Nebula to call. Read-only, so no other script can take its place and
  // receive what it is given.
  function expose(name, run) {
    Object.defineProperty(window, name, { value: run, writable: hasDevMenu });
  }

  // Calls from Nebula that arrive while the page is still being built wait until it is.
  var isBuilt = false;
  var waitingCalls = [];

  function onceBuilt(run) {
    return function (value) {
      if (isBuilt) run(value);
      else waitingCalls.push(function () { run(value); });
    };
  }

  function isLoginPage() {
    return location.pathname.indexOf("/login") === 0;
  }

  function createElement(tag, className, text) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function findById(list, id) {
    return list.filter(function (item) { return item.id === id; })[0] || list[0];
  }

  function markSelected(container, selector, selectedId) {
    if (!container) return;
    var buttons = Array.from(container.querySelectorAll(selector));
    var selected = buttons.filter(function (button) { return button.dataset.id === selectedId; })[0];
    buttons.forEach(function (button, index) {
      button.classList.toggle("active", button === selected);
      button.setAttribute("aria-checked", String(button === selected));
      // Tab stops at one choice of the group, and the arrow keys reach the others.
      button.tabIndex = button === selected || (!selected && index === 0) ? 0 : -1;
    });
  }

  // ---------------------------------------------------------------- slowing down when tabbed out

  var nativeRequestFrame = window.requestAnimationFrame.bind(window);
  var nativeCancelFrame = window.cancelAnimationFrame.bind(window);
  var waitingFrames = new Map();
  var runningFrames = new Map();
  var frameSequence = 0;
  var frameTimer = 0;
  var ambientLayer = null;
  var isSlowed = false;
  // Nebula reports this. A page only knows its own focus, not whether the app is in front.
  var isForeground = true;

  // Everything that asked for a frame runs together, ten times a second.
  function runWaitingFrames() {
    frameTimer = 0;
    runningFrames = waitingFrames;
    waitingFrames = new Map();
    runningFrames.forEach(function (callback) {
      try {
        callback(performance.now());
      } catch (error) {
        setTimeout(function () { throw error; });
      }
    });
    runningFrames.clear();
  }

  window.requestAnimationFrame = function (callback) {
    // While the page is hidden the browser holds frames back by itself, at no cost.
    if (!isSlowed || document.hidden) return nativeRequestFrame(callback);
    // Negative ids keep slowed frames apart from the browser's own.
    var id = --frameSequence;
    waitingFrames.set(id, callback);
    if (!frameTimer) frameTimer = setTimeout(runWaitingFrames, THROTTLED_FRAME_MS);
    return id;
  };

  window.cancelAnimationFrame = function (id) {
    if (!(id < 0)) return nativeCancelFrame(id);
    waitingFrames.delete(id);
    // One callback may cancel another that is due in the same round.
    runningFrames.delete(id);
  };

  // ---------------------------------------------------------------- wiping blank canvases

  // Discord keeps wiping canvases that are blank already, such as the ones that glow under the
  // pointer, in every frame. Each time the whole window is drawn again, glass and all. Wiping the
  // same part twice in a row changes nothing, so only the first one is let through.
  function skipRepeatedWipes(proto) {
    var states = new WeakMap();

    function stateOf(context) {
      var state = states.get(context.canvas);
      if (!state) states.set(context.canvas, state = { wiped: null, isClipped: false, saved: [] });
      return state;
    }

    function startOver(state) {
      state.wiped = null;
      state.isClipped = false;
      state.saved = [];
    }

    function before(name, run) {
      var native = proto[name];
      if (!native) return;
      proto[name] = function () {
        run(stateOf(this));
        return native.apply(this, arguments);
      };
    }

    ["fill", "fillRect", "stroke", "strokeRect", "fillText", "strokeText", "drawImage",
      "putImageData", "drawFocusIfNeeded"].forEach(function (name) {
      before(name, function (state) { state.wiped = null; });
    });
    // While only part of the canvas can be drawn on, a wipe may leave the rest as it is.
    before("clip", function (state) { state.isClipped = true; });
    before("reset", startOver);
    before("save", function (state) { state.saved.push(state.isClipped); });
    before("restore", function (state) {
      if (state.saved.length) state.isClipped = state.saved.pop();
    });

    var nativeClear = proto.clearRect;
    proto.clearRect = function (x, y, width, height) {
      if (arguments.length < 4) return nativeClear.apply(this, arguments);
      var state = stateOf(this);
      var at = this.getTransform();
      var wipe = [x, y, width, height, at.a, at.b, at.c, at.d, at.e, at.f].join();
      if (state.wiped === wipe) return;
      state.wiped = state.isClipped ? null : wipe;
      nativeClear.call(this, x, y, width, height);
    };

    // Setting a canvas's size blanks it and drops its clip.
    ["width", "height"].forEach(function (name) {
      var size = Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, name);
      Object.defineProperty(HTMLCanvasElement.prototype, name, {
        configurable: true,
        enumerable: size.enumerable,
        get: size.get,
        set: function (value) {
          size.set.call(this, value);
          var state = states.get(this);
          if (state) startOver(state);
        }
      });
    });
  }

  skipRepeatedWipes(CanvasRenderingContext2D.prototype);

  // ---------------------------------------------------------------- slowing down animations

  // CSS animations never ask for frames, so they are stopped and moved on by hand instead.
  // Pausing them would make the browser ignore `animation-play-state` on them from then on, so
  // their speed is set to zero, which costs as little. Each one's own speed is kept here.
  var heldAnimations = new Map();
  var stepTimer = 0;
  var stepPace = 0;
  var lastStepAt = 0;

  function setStepPace(pace) {
    if (pace === stepPace) return;
    clearInterval(stepTimer);
    stepPace = pace;
    stepTimer = pace ? setInterval(stepAnimations, pace) : 0;
  }

  function wakeStepping() {
    if (stepPace === IDLE_CHECK_MS) stepAnimations();
  }

  function stepAnimations() {
    var now = performance.now();
    var elapsed = now - lastStepAt;
    lastStepAt = now;
    var live = new Set(document.getAnimations());
    heldAnimations.forEach(function (rate, animation) {
      if (!live.has(animation) || animation.playbackRate !== 0 || !animation.effect) {
        heldAnimations.delete(animation);
        return;
      }
      // Discord paused it itself, so it stays where it is.
      if (animation.playState !== "running" || typeof animation.currentTime !== "number") return;
      var next = animation.currentTime + elapsed * rate;
      var end = animation.effect.getComputedTiming().endTime;
      if (next <= 0 || next >= end) {
        // Finishing it properly lets Discord hear that it ended.
        heldAnimations.delete(animation);
        animation.playbackRate = rate;
        animation.finish();
      } else {
        animation.currentTime = next;
      }
    });
    live.forEach(function (animation) {
      if (animation.playState !== "running" || animation.timeline !== document.timeline) return;
      if (!animation.effect || !animation.playbackRate || typeof animation.currentTime !== "number") return;
      heldAnimations.set(animation, animation.playbackRate);
      animation.playbackRate = 0;
    });
    // With nothing to move on, the events below bring the quick timer back.
    setStepPace(heldAnimations.size ? THROTTLED_FRAME_MS : IDLE_CHECK_MS);
  }

  function releaseAnimations() {
    heldAnimations.forEach(function (rate, animation) {
      if (animation.playbackRate === 0) animation.playbackRate = rate;
    });
    heldAnimations.clear();
  }

  function updateSlowdown() {
    updateDrift();
    var shouldSlow = settings.throttle && (!isForeground || document.hidden);
    if (shouldSlow === isSlowed) return;
    isSlowed = shouldSlow;
    ["animationstart", "transitionrun"].forEach(function (type) {
      if (isSlowed) window.addEventListener(type, wakeStepping, true);
      else window.removeEventListener(type, wakeStepping, true);
    });
    if (isSlowed) {
      lastStepAt = performance.now();
      stepAnimations();
    } else {
      setStepPace(0);
      releaseAnimations();
      // Runs even when nothing waits, as it also clears the timer for the next slowdown.
      clearTimeout(frameTimer);
      runWaitingFrames();
    }
  }

  expose("__nebulaForeground", function (isInFront) {
    isForeground = isInFront;
    updateSlowdown();
    if (!isBuilt) return;
    syncProfileTimer();
    if (isInFront) reportProfile();
  });

  // ---------------------------------------------------------------- full performance

  // Discord turns off its own animations for people who asked Windows for less motion, and
  // listens for that to change. Full performance gives it the same answer.
  var MOTION_QUERY = /^\s*\(\s*prefers-reduced-motion\s*(:\s*reduce\s*)?\)\s*$/i;
  var nativeMatchMedia = window.matchMedia.bind(window);
  var nativeMatches = Object.getOwnPropertyDescriptor(MediaQueryList.prototype, "matches").get;
  // The answers still in use, to tell them when it changes.
  var motionLists = new Set();
  var unusedMotionLists = new FinalizationRegistry(function (reference) { motionLists.delete(reference); });

  // Each caller gets its own, as the browser does, so that one cannot overwrite another's `onchange`.
  function createMotionList(query) {
    var list = nativeMatchMedia(query);
    var reference = new WeakRef(list);
    Object.defineProperty(list, "matches", {
      configurable: true,
      get: function () { return settings.performance || nativeMatches.call(this); }
    });
    motionLists.add(reference);
    unusedMotionLists.register(list, reference);
    return list;
  }

  window.matchMedia = function (query) {
    return MOTION_QUERY.test(query) ? createMotionList(query) : nativeMatchMedia(query);
  };

  var ownMotionList = window.matchMedia("(prefers-reduced-motion: reduce)");

  function announceMotion() {
    Array.from(motionLists).forEach(function (reference) {
      var list = reference.deref();
      if (list) list.dispatchEvent(new MediaQueryListEvent("change", { media: list.media, matches: list.matches }));
    });
  }

  // Nebula's marks on the root element, which Discord removes when it rewrites its classes.
  function markRoot() {
    rootElement.classList.toggle("nb-fast", settings.performance);
    rootElement.classList.toggle("nb-glass", settings.glass);
    rootElement.classList.toggle("nb-has-wall", hasWall);
    rootElement.classList.toggle("nb-wall-sides", settings.wallSides);
    rootElement.classList.toggle("nb-home", !!findById(HOME_COLORS, settings.homeId).color);
    rootElement.classList.toggle("nb-home-moon", settings.homeLogo);
    rootElement.classList.toggle("nb-home-picture", !!settings.homePicture);
  }

  // ---------------------------------------------------------------- colour maths

  function rgbToHsl(red, green, blue) {
    red /= 255;
    green /= 255;
    blue /= 255;
    var max = Math.max(red, green, blue);
    var min = Math.min(red, green, blue);
    var hue = 0;
    var saturation = 0;
    var lightness = (max + min) / 2;
    if (max !== min) {
      var delta = max - min;
      saturation = lightness > 0.5 ? delta / (2 - max - min) : delta / (max + min);
      if (max === red) hue = (green - blue) / delta + (green < blue ? 6 : 0);
      else if (max === green) hue = (blue - red) / delta + 2;
      else hue = (red - green) / delta + 4;
      hue *= 60;
    }
    return [hue, saturation * 100, lightness * 100];
  }

  // Returns red, green and blue in the range 0 to 1.
  function hslToRgb(hue, saturation, lightness) {
    saturation /= 100;
    lightness /= 100;
    var chroma = saturation * Math.min(lightness, 1 - lightness);
    return [0, 8, 4].map(function (offset) {
      var k = (offset + hue / 30) % 12;
      return lightness - chroma * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    });
  }

  function hexToRgb(hex) {
    return [1, 3, 5].map(function (start) { return parseInt(hex.slice(start, start + 2), 16); });
  }

  function hexToHsl(hex) {
    var rgb = hexToRgb(hex);
    return rgbToHsl(rgb[0], rgb[1], rgb[2]);
  }

  function hslToHex(hue, saturation, lightness) {
    return "#" + hslToRgb(hue, saturation, lightness).map(function (channel) {
      var byte = Math.max(0, Math.min(255, Math.round(channel * 255)));
      return byte.toString(16).padStart(2, "0");
    }).join("");
  }

  function relativeLuminance(hue, saturation, lightness) {
    var linear = hslToRgb(hue, saturation, lightness).map(function (channel) {
      return channel <= 0.03928 ? channel / 12.92 : Math.pow((channel + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
  }

  function contrastRatio(first, second) {
    return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
  }

  function oklabToRgb(lightness, a, b) {
    var long = Math.pow(lightness + 0.3963377774 * a + 0.2158037573 * b, 3);
    var medium = Math.pow(lightness - 0.1055613458 * a - 0.0638541728 * b, 3);
    var short = Math.pow(lightness - 0.0894841775 * a - 1.2914855480 * b, 3);
    return [
      4.0767416621 * long - 3.3077115913 * medium + 0.2309699292 * short,
      -1.2684380046 * long + 2.6097574011 * medium - 0.3413193965 * short,
      -0.0041960863 * long - 0.7034186147 * medium + 1.7076147010 * short
    ].map(function (channel) {
      channel = Math.min(1, Math.max(0, channel));
      channel = channel <= 0.0031308 ? 12.92 * channel : 1.055 * Math.pow(channel, 1 / 2.4) - 0.055;
      return Math.round(channel * 255);
    });
  }

  var colorParser = document.createElement("canvas").getContext("2d");

  // The colour as the browser writes it, or `unparsed` if it is not one.
  function normalizeColor(value, unparsed) {
    colorParser.fillStyle = unparsed;
    colorParser.fillStyle = value;
    return colorParser.fillStyle;
  }

  // Any CSS colour to [red, green, blue, alpha], or null if it is not a colour.
  function readColor(value) {
    var normalized = normalizeColor(value, "#010203");
    // It may also really be that colour, which a second try with another one tells.
    if (normalized === "#010203" && normalizeColor(value, "#030201") === "#030201") return null;
    if (normalized.charAt(0) === "#") return hexToRgb(normalized).concat(1);
    // The names of some colour spaces have digits too, as in `color(display-p3 1 0 0)`.
    var numbers = (normalized.replace(/^color\(\s*[\w-]+/, "").match(/-?[\d.]+/g) || []).map(Number);
    if (numbers.length < 3) return null;
    var alpha = numbers.length > 3 ? numbers[3] : 1;
    if (normalized.indexOf("oklab(") === 0) return oklabToRgb(numbers[0], numbers[1], numbers[2]).concat(alpha);
    if (normalized.indexOf("oklch(") === 0) {
      var radians = numbers[2] * Math.PI / 180;
      return oklabToRgb(numbers[0], numbers[1] * Math.cos(radians), numbers[1] * Math.sin(radians)).concat(alpha);
    }
    if (normalized.indexOf("color(") === 0) return [numbers[0] * 255, numbers[1] * 255, numbers[2] * 255, alpha];
    return [numbers[0], numbers[1], numbers[2], alpha];
  }

  var parsedColors = new Map();

  function parseColor(value) {
    var color = parsedColors.get(value);
    if (color === undefined) {
      if (parsedColors.size > 4000) parsedColors.clear();
      parsedColors.set(value, color = readColor(value));
    }
    return color;
  }

  // ---------------------------------------------------------------- themes

  function makeCustomTheme(backgroundHex, accentHex) {
    var background = hexToHsl(backgroundHex);
    if (background[2] > 20) {
      backgroundHex = hslToHex(background[0], background[1], 20);
      background = hexToHsl(backgroundHex);
    }
    var accent = hexToHsl(accentHex);
    if (accent[2] < 45 || accent[2] > 90) {
      accentHex = hslToHex(accent[0], accent[1], Math.min(90, Math.max(45, accent[2])));
      accent = hexToHsl(accentHex);
    }
    var hue = background[0];
    var tint = Math.min(background[1], 60);
    return {
      id: "custom",
      name: "Custom",
      blurb: "Your two colours",
      bg: backgroundHex,
      panel: hslToHex(hue, tint, Math.min(background[2] + 4, 25)),
      accent: accentHex,
      text: hslToHex(hue, Math.min(tint, 35), 93),
      muted: hslToHex(hue, Math.min(tint, 25), 68),
      hue: hue,
      tint: tint,
      accentHue: accent[1] >= 8 ? accent[0] : hue
    };
  }

  function themeById(id) {
    if (id === PERFORMANCE_THEME.id) return PERFORMANCE_THEME;
    if (id === "custom" && settings.customColors) {
      return makeCustomTheme(settings.customColors.bg, settings.customColors.accent);
    }
    return findById(THEMES, id);
  }

  // The least contrast a text colour has anywhere on a shiny accent button.
  function shinyContrast(accentHex, choice) {
    var text = relativeLuminance.apply(null, hexToHsl(choice.color));
    return Math.min.apply(null, choice.shine.map(function (white) {
      var mixed = hexToRgb(accentHex).map(function (channel) { return channel + (255 - channel) * white; });
      return contrastRatio(relativeLuminance.apply(null, rgbToHsl(mixed[0], mixed[1], mixed[2])), text);
    }));
  }

  function textOnAccent(accentHex) {
    var isDarkBetter = shinyContrast(accentHex, DARK_ON_ACCENT) >= shinyContrast(accentHex, LIGHT_ON_ACCENT);
    return isDarkBetter ? DARK_ON_ACCENT : LIGHT_ON_ACCENT;
  }

  function themeVariables(theme) {
    var text = textOnAccent(theme.accent);
    return {
      "--nb-bg": theme.bg,
      "--nb-panel": theme.panel,
      "--nb-accent": theme.accent,
      "--nb-text": theme.text,
      "--nb-muted": theme.muted,
      "--nb-glow": theme.accent + "59",
      "--nb-on-accent": text.color,
      "--nb-shine-top": "rgba(255,255,255," + text.shine[0] + ")",
      "--nb-shine-mid": "rgba(255,255,255," + text.shine[1] + ")",
      "--nb-shine-low": "rgba(255,255,255," + text.shine[2] + ")"
    };
  }

  function themeRule(theme) {
    var variables = themeVariables(theme);
    return '[data-nb-theme="' + theme.id + '"] { ' + Object.keys(variables).map(function (name) {
      return name + ":" + variables[name];
    }).join("; ") + "; }" + accountSymbolRule(theme);
  }

  // A colour on the root element restyles all of Discord, which can take a quarter of a second.
  // Pickers report every mouse move, so meanwhile only the given parts of Nebula take the colour.
  // `settle` then gives it to the whole page, once the picker rests or closes.
  function createColorPreview(surfaces, settle) {
    var timer = 0;
    var shown = [];
    var preview = {
      show: function (variables) {
        shown = Object.keys(variables);
        surfaces.forEach(function (surface) {
          shown.forEach(function (name) { surface.style.setProperty(name, variables[name]); });
        });
        clearTimeout(timer);
        timer = setTimeout(preview.finish, COLOR_SETTLE_MS);
      },
      finish: function () {
        if (!timer) return;
        preview.cancel();
        settle();
      },
      cancel: function () {
        clearTimeout(timer);
        timer = 0;
        surfaces.forEach(function (surface) {
          shown.forEach(function (name) { surface.style.removeProperty(name); });
        });
        shown = [];
      }
    };
    return preview;
  }

  // Picking two similar light colours leaves a light symbol on a light circle, so the
  // circle takes the full accent colour and the symbol turns black.
  function accountSymbolRule(theme) {
    if (theme.id !== "custom") return "";
    var text = relativeLuminance.apply(null, hexToHsl(theme.text));
    var accent = relativeLuminance.apply(null, hexToHsl(theme.accent));
    if (contrastRatio(text, accent) >= MIN_SYMBOL_CONTRAST) return "";
    return '\nhtml[data-nb-theme="custom"] #nb-titlebar .nb-avatar { color: #000; ' +
      "background: linear-gradient(180deg, rgba(255,255,255,.35), rgba(255,255,255,.05)), var(--nb-accent); }";
  }

  // Discord's own colour variables, as parsed before Nebula overrode them.
  var originalColors = {};
  var appliedColors = {};
  var customThemeStyle = null;
  var nestedThemeStyle = null;
  var nestedNames = "";
  var styleObserver = null;

  // Palettes already read, by everything about the page that decides them.
  var knownPalettes = new Map();
  // Discord's stylesheets, and whether each one can set colours on the root element.
  var knownSheets = null;
  var PAGE_QUERIES = ["(prefers-color-scheme: dark)", "(prefers-contrast: more)", "(forced-colors: active)",
    "(prefers-reduced-motion: reduce)"].map(function (query) { return window.matchMedia(query); });

  // Whether a value is plainly a size or a time. Bare numbers and percentages can be part of a colour.
  function isMeasure(value) {
    value = value.trim();
    if (/^-?[\d.]+(px|rem|em|vh|vw|ms|s)$/.test(value)) return true;
    return /^(calc|min|max|clamp)\(/.test(value) && /[\d.](px|rem|em|vh|vw|ms|s)\b/.test(value);
  }

  function declaresColors(rule) {
    return Array.prototype.some.call(rule.style, function (name) {
      if (name === "color-scheme") return true;
      if (name.indexOf("--") !== 0 || name.indexOf("--nb-") === 0) return false;
      return name in originalColors || !isMeasure(rule.style.getPropertyValue(name));
    });
  }

  // What an import brings in, or null while it loads. Throws for another site's sheet.
  function importedRules(rule) {
    return rule.styleSheet && rule.styleSheet.cssRules;
  }

  // The state of a sheet's imports, as they finish loading without the sheet itself changing.
  function describeImports(rules) {
    var states = [];
    for (var i = 0; i < rules.length; i++) {
      // Only layer names may come before an import.
      if (window.CSSLayerStatementRule && rules[i] instanceof CSSLayerStatementRule) continue;
      if (!(rules[i] instanceof CSSImportRule)) break;
      try {
        var imported = importedRules(rules[i]);
        states.push(imported ? imported.length + "(" + describeImports(imported) + ")" : "loading");
      } catch (error) {
        states.push("unreadable");
      }
    }
    return states.join();
  }

  // Discord loads sheets that only add sizes all the time, and reading its colours again for
  // those would restyle the whole page for nothing.
  function setsRootVariables(rules) {
    return Array.prototype.some.call(rules, function (rule) {
      if (rule instanceof CSSStyleRule) {
        var isOnRoot = true;
        try { isOnRoot = rootElement.matches(rule.selectorText); } catch (error) { /* assume it is */ }
        if (!isOnRoot) return false;
        return (rule.cssRules && rule.cssRules.length > 0) || declaresColors(rule);
      }
      if (rule instanceof CSSKeyframesRule || rule instanceof CSSFontFaceRule) return false;
      if (window.CSSPropertyRule && rule instanceof CSSPropertyRule) return /color|image|\*/.test(rule.syntax);
      if (rule.cssRules) return setsRootVariables(rule.cssRules);
      try {
        var imported = rule instanceof CSSImportRule && importedRules(rule);
        if (imported) return setsRootVariables(imported);
      } catch (error) { /* another site's sheet may set anything */ }
      return true;
    });
  }

  function describeSheet(sheet, previous) {
    var rules = null;
    try { rules = sheet.cssRules; } catch (error) { /* another site's sheet cannot be read */ }
    var mark = (rules ? rules.length : -1) + "|" + sheet.disabled + "|" + sheet.media.mediaText + "|" + (rules ? describeImports(rules) : "");
    if (previous && previous.mark === mark) return previous;
    // The first sheets are covered by the first read, so they are not looked through.
    return {
      mark: mark,
      setsColors: !rules || (knownSheets ? setsRootVariables(rules) : "unknown")
    };
  }

  // The first sheets are only looked through if they go away, as most of them stay.
  function didSetColors(sheet, entry) {
    if (entry.setsColors !== "unknown") return entry.setsColors;
    try { return setsRootVariables(sheet.cssRules); } catch (error) { return true; }
  }

  // Discord marks the root while its window has the focus. That only counts if a sheet sets
  // colours by it, or every switch to another window would have them read again.
  var FOCUS_MARK = "app-focused";

  function followsFocus(rules) {
    return Array.prototype.some.call(rules, function (rule) {
      if (rule instanceof CSSStyleRule && rule.selectorText.indexOf(FOCUS_MARK) >= 0) {
        if (!declaresColors(rule) && !(rule.cssRules && rule.cssRules.length)) return false;
        var selector = rule.selectorText.split(":not(." + FOCUS_MARK + ")").join("").split("." + FOCUS_MARK).join("");
        try {
          if (selector.trim() && !rootElement.matches(selector)) return false;
        } catch (error) { /* it may be about the root */ }
        return true;
      }
      var inner = rule instanceof CSSImportRule ? importedRules(rule) : rule.cssRules;
      return !!inner && followsFocus(inner);
    });
  }

  function doColorsFollowFocus() {
    var follows = false;
    knownSheets.forEach(function (entry, sheet) {
      if (entry.followsFocus === undefined) {
        try { entry.followsFocus = followsFocus(sheet.cssRules); } catch (error) { entry.followsFocus = true; }
      }
      follows = follows || entry.followsFocus;
    });
    return follows;
  }

  // "same", "other" when sheets changed without touching the colours now, or "colors".
  function compareSheets() {
    var before = knownSheets || new Map();
    var now = new Map();
    var change = "same";
    Array.from(document.styleSheets).concat(Array.from(document.adoptedStyleSheets)).forEach(function (sheet) {
      if (sheet.ownerNode && /^nb-/.test(sheet.ownerNode.id)) return;
      var old = before.get(sheet);
      var entry = describeSheet(sheet, old);
      now.set(sheet, entry);
      if (entry !== old && (entry.setsColors || (old && old.setsColors))) change = "colors";
      else if (entry !== old && change === "same") change = "other";
    });
    before.forEach(function (entry, sheet) {
      if (!now.has(sheet) && didSetColors(sheet, entry)) change = "colors";
    });
    knownSheets = now;
    return change;
  }

  // Everything but the stylesheets that Discord's colours depend on. Nebula's own marks do not count.
  function pageState() {
    var parts = [window.innerWidth, window.innerHeight, window.devicePixelRatio];
    PAGE_QUERIES.forEach(function (query) { parts.push(query.matches); });
    parts.push(Array.from(rootElement.classList).filter(function (name) {
      return name.indexOf("nb-") !== 0 && (name !== FOCUS_MARK || doColorsFollowFocus());
    }).sort().join(" "));
    Array.from(rootElement.attributes).forEach(function (attribute) {
      if (["class", "style", "data-nb-theme", "data-nb-light"].indexOf(attribute.name) < 0) parts.push(attribute.name + "=" + attribute.value);
    });
    var style = rootElement.style;
    for (var i = 0; i < style.length; i++) {
      if (style[i] in appliedColors || style[i].indexOf("--nb-") === 0) continue;
      parts.push(style[i] + ":" + style.getPropertyValue(style[i]));
    }
    return parts.join("\n");
  }

  function readOriginalColors() {
    Object.keys(appliedColors).forEach(function (name) { rootElement.style.removeProperty(name); });
    appliedColors = {};
    originalColors = {};
    var computed = getComputedStyle(rootElement);
    for (var i = 0; i < computed.length; i++) {
      var name = computed[i];
      if (name.indexOf("--") !== 0 || name.indexOf("--nb-") === 0) continue;
      var color = parseColor(computed.getPropertyValue(name));
      if (color) originalColors[name] = color;
    }
  }

  // Reading Discord's colours restyles the whole page twice, so it only happens when they can differ.
  function refreshOriginalColors() {
    var change = compareSheets();
    var state = pageState();
    var known = change === "colors" ? null : knownPalettes.get(state);
    // A new sheet that leaves this state alone may still set colours in another one.
    if (change !== "same" || knownPalettes.size > 8) knownPalettes.clear();
    if (known) {
      originalColors = known;
    } else {
      readOriginalColors();
    }
    knownPalettes.set(state, originalColors);
  }

  function originalLightness(name, fallback) {
    var color = originalColors[name];
    return color ? rgbToHsl(color[0], color[1], color[2])[2] : fallback;
  }

  // Discord's light mode, going by its main surface rather than by a class it may rename.
  function isLightMode() {
    return originalLightness("--background-base-low", 13.3) >= 50;
  }

  // Straight lines through [from, to] pairs, sorted by `from`.
  function interpolate(points, value) {
    for (var i = 1; i < points.length; i++) {
      var low = points[i - 1];
      var high = points[i];
      if (value > high[0] && i < points.length - 1) continue;
      return low[1] + (value - low[0]) * (high[1] - low[1]) / (high[0] - low[0]);
    }
    return value;
  }

  // Where each of Discord's colours lands in the theme. Its darkest surface becomes the
  // theme's background, its main one the panel colour, and its brand colour the accent.
  function themeMapping(theme) {
    var lowest = originalLightness("--background-base-lowest", 7.5);
    var main = originalLightness("--background-base-low", 13.3);
    var brand = originalLightness("--brand-500", 64.7);
    var background = hexToHsl(theme.bg);
    var panel = hexToHsl(theme.panel);
    var accent = hexToHsl(theme.accent);
    // Discord's light mode keeps its own lightness, as Nebula's themes are all dark.
    var isDark = !isLightMode();
    if (main < lowest + 1) main = lowest + 1;
    var darkPoints = [[0, 0], [lowest, background[2]], [main, Math.max(panel[2], background[2] + 1)], [50, 50]]
      .filter(function (point, index) { return index !== 1 || lowest > 0; });
    var accentPoints = [[0, 0], [brand, accent[2]], [100, 100]];
    return {
      neutral: function (lightness) {
        if (!isDark || lightness > 50) return [theme.hue, theme.tint, lightness];
        var source = lightness < (lowest + main) / 2 ? background : panel;
        return [source[0], source[1], interpolate(darkPoints, lightness)];
      },
      accent: function (lightness) {
        return [accent[0], accent[1], isDark ? interpolate(accentPoints, lightness) : lightness];
      }
    };
  }

  // The opacity slider thins a surface out below its middle and fills it in above.
  function glassOpacity(look) {
    var amount = look[1] / GLASS_DEFAULTS[1];
    return { low: Math.min(1, amount), high: Math.max(0, amount - 1) };
  }

  function surfaceAlpha(name) {
    var alpha = settings.glass ? GLASS_ALPHA : 1;
    if (hasWall) alpha = /(lowest|tertiary)$/.test(name) ? WALL_BASE_ALPHA : WALL_SURFACE_ALPHA;
    if (hasWall && isLightMode()) alpha = LIGHT_WALL_ALPHA;
    if (!settings.glass) return alpha;
    var opacity = glassOpacity(settings.glassLook);
    return alpha * opacity.low + (1 - alpha) * opacity.high;
  }

  // What every variable should be, worked out once per palette, theme and look.
  var plan = { colors: null, look: "", wanted: {} };
  var settledStyle = "";

  // Moves a colour's lightness until it stands out enough from a surface.
  function moveToContrast(hsl, step, surfaceLuminance, wantedContrast) {
    while (hsl[2] > 0 && hsl[2] < 100 && contrastRatio(relativeLuminance.apply(null, hsl), surfaceLuminance) < wantedContrast) {
      hsl[2] = Math.min(100, Math.max(0, hsl[2] + step));
    }
  }

  // Lifts light text on a dark surface.
  function darkModeReader(mapping) {
    var raised = mapping.neutral(originalLightness("--background-surface-highest", 18.4));
    var surface = Math.max(relativeLuminance.apply(null, raised), hasWall ? WALL_LUMINANCE : 0);
    return function (mapped, original) {
      if (original[2] > 50) moveToContrast(mapped, 0.5, surface, MIN_TEXT_CONTRAST);
    };
  }

  // Darkens text on a light surface, as far as Discord's own colour stood out. Surfaces stay light.
  function lightModeReader(mapping) {
    var lightness = originalLightness("--background-base-lowest", 95);
    var originalSurface = relativeLuminance(0, 0, lightness);
    var surface = Math.min(relativeLuminance.apply(null, mapping.neutral(lightness)), hasWall ? LIGHT_WALL_LUMINANCE : 1);
    return function (mapped, original) {
      var luminance = relativeLuminance.apply(null, original);
      var contrast = contrastRatio(luminance, originalSurface);
      if (luminance > originalSurface || contrast < MIN_FOREGROUND_CONTRAST) return;
      moveToContrast(mapped, -0.5, surface, Math.min(contrast, MIN_TEXT_CONTRAST));
    };
  }

  function planColors(theme) {
    var mapping = themeMapping(theme);
    var keepReadable = isLightMode() ? lightModeReader(mapping) : darkModeReader(mapping);
    var brand = hexToHsl(DISCORD_BRAND);
    brand[2] = originalLightness("--brand-500", brand[2]);
    var fill = mapping.accent(brand[2]);
    keepReadable(fill, brand);
    var fillLuminance = relativeLuminance.apply(null, fill);
    var needsDarkText = contrastRatio(fillLuminance, 1) < contrastRatio(fillLuminance, 0);

    function mapColor(color) {
      var hsl = rgbToHsl(color[0], color[1], color[2]);
      var saturation = hsl[1];
      var lightness = hsl[2];
      var mapped;
      if (saturation > 30 && hsl[0] >= 170 && hsl[0] <= 300) {
        // Blue, violet and pink accents follow the theme. Status colours keep their meaning.
        mapped = mapping.accent(lightness);
      } else if (saturation <= 30) {
        mapped = mapping.neutral(lightness);
      } else {
        return "";
      }
      keepReadable(mapped, hsl);
      return mapped[0] + " " + mapped[1] + "% " + mapped[2] + "%";
    }

    var onAccent = needsDarkText ? theme.hue + " 40% 6%" : "0 0% 100%";
    // parseColor returns the same array for the same text, so repeated colours are mapped once.
    var mappedColors = new Map();
    var wanted = {};
    Object.keys(originalColors).forEach(function (name) {
      var color = originalColors[name];
      var mapped = onAccent;
      if (!ON_ACCENT.test(name)) {
        mapped = mappedColors.get(color);
        if (mapped === undefined) mappedColors.set(color, mapped = mapColor(color));
        if (!mapped) return;
      }
      var alpha = color[3] >= 0.99 && GLASS_SURFACE.test(name) ? surfaceAlpha(name) : color[3];
      wanted[name] = "hsl(" + mapped + " / " + alpha + ")";
    });
    return wanted;
  }

  function recolor(theme) {
    var look = [theme.bg, theme.panel, theme.accent, theme.hue, theme.tint, hasWall, settings.glass, settings.glassLook[1]].join();
    var isPlanned = plan.colors === originalColors && plan.look === look;
    var style = rootElement.style;
    if (isPlanned && style.cssText === settledStyle) return;
    if (!isPlanned) plan = { colors: originalColors, look: look, wanted: planColors(theme) };
    var next = {};
    Object.keys(plan.wanted).forEach(function (name) {
      var wanted = plan.wanted[name];
      var previous = appliedColors[name];
      var isIntact = previous && previous.wanted === wanted &&
        style.getPropertyValue(name) === previous.shown && style.getPropertyPriority(name) === "important";
      if (isIntact) {
        next[name] = previous;
        return;
      }
      style.setProperty(name, wanted, "important");
      next[name] = { wanted: wanted, shown: style.getPropertyValue(name) };
    });
    Object.keys(appliedColors).forEach(function (name) {
      if (!(name in next)) style.removeProperty(name);
    });
    appliedColors = next;
    settledStyle = style.cssText;
    themeNestedSections(Object.keys(next));
  }

  // Parts of Discord carry their own dark theme class, which defines every colour again.
  // They take the page's colours instead. Profiles with custom colours keep theirs.
  function themeNestedSections(names) {
    var joined = names.join();
    if (joined === nestedNames) return;
    nestedNames = joined;
    nestedThemeStyle.textContent = 'html.theme-dark .theme-dark:not([class*="custom-"]) {' +
      names.map(function (name) { return name + ":inherit!important"; }).join(";") + "}";
  }

  // Gives Discord its own colours back.
  function clearColors() {
    Object.keys(appliedColors).forEach(function (name) { rootElement.style.removeProperty(name); });
    appliedColors = {};
    // No style text equals this, so the colours are always put back.
    settledStyle = null;
    nestedNames = "";
    if (nestedThemeStyle.textContent) nestedThemeStyle.textContent = "";
    rootElement.removeAttribute("data-nb-light");
    if (styleObserver) styleObserver.takeRecords();
  }

  // `rescan` re-reads Discord's palette, for when its stylesheets changed.
  function retheme(rescan) {
    if (settings.performance) return clearColors();
    if (rescan) refreshOriginalColors();
    rootElement.toggleAttribute("data-nb-light", isLightMode());
    recolor(currentTheme);
    if (styleObserver) styleObserver.takeRecords();
    sendPalette();
  }

  var isRescanQueued = false;

  // Discord adds stylesheets in bursts, so rescans are batched.
  function queueRescan() {
    if (isRescanQueued) return;
    isRescanQueued = true;
    setTimeout(function () {
      isRescanQueued = false;
      retheme(true);
    }, 50);
  }

  // The colour behind Discord's chat as it looks on screen, for the dock to match. Under
  // liquid glass the chat surface is see-through and sits on Discord's darkest one.
  function discordBackground() {
    var chat = appliedColors["--background-base-lower"];
    var base = appliedColors["--background-base-lowest"];
    if (!chat || !base) return currentTheme.bg;
    var front = parseColor(chat.wanted);
    var back = parseColor(base.wanted);
    return "#" + [0, 1, 2].map(function (i) {
      var channel = Math.round(front[i] * front[3] + back[i] * (1 - front[3]));
      return channel.toString(16).padStart(2, "0");
    }).join("");
  }

  var lastPaletteJson = "";

  function sendPalette() {
    var json = JSON.stringify({ accent: currentTheme.accent, bg: discordBackground(), glass: settings.glass, look: settings.glassLook });
    if (json === lastPaletteJson) return;
    lastPaletteJson = json;
    send("palette:" + json);
  }

  function applyTheme(theme, shouldSave) {
    if (pickerPreview) pickerPreview.cancel();
    currentTheme = theme;
    if (theme.id === "custom") customThemeStyle.textContent = themeRule(theme);
    rootElement.setAttribute("data-nb-theme", theme.id);
    if (shouldSave) {
      settings.themeId = theme.id;
      send("theme:" + theme.id);
    }
    // Sent even if unchanged, as the other split client may have set the dock's colours since.
    lastPaletteJson = "";
    retheme(false);
    markSelected(themeList, ".nb-opt", currentTheme.id);
  }

  // ---------------------------------------------------------------- loading pictures

  // A large picture can finish after a smaller one that was chosen later, or after it was removed.
  var pictureLoads = { cursor: 0, home: 0, wall: 0 };

  // Starts a load, or calls off the last one. Returns whether it is still the newest.
  function startPictureLoad(kind) {
    var id = ++pictureLoads[kind];
    return function () { return pictureLoads[kind] === id; };
  }

  // ---------------------------------------------------------------- cursor

  var cursorStyle = null;
  var cursorPicker = null;
  var isCustomCursor = false;

  // Windows draws the pointer from this picture, so it never trails behind the mouse as an
  // element moved by the page does. The dark outline keeps it visible on light surfaces.
  function cursorValue(shape) {
    var svg = '<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32" fill="none" stroke-linecap="square">' +
      '<g stroke="#000" color="#000" stroke-width="4" stroke-opacity=".75">' + shape.replace(' stroke="none"', "") + "</g>" +
      '<g stroke="#fff" color="#fff" stroke-width="2">' + shape + "</g></svg>";
    return 'url("data:image/svg+xml,' + encodeURIComponent(svg) + '") 16 16, crosshair';
  }

  // The user's own pointer is saved as where it points and its picture, like `0,0;data:image/…`.
  function ownCursorValue(saved) {
    var split = saved.indexOf(";");
    return 'url("' + saved.slice(split + 1) + '") ' + saved.slice(0, split).replace(",", " ") + ", auto";
  }

  function applyCursor(cursor) {
    settings.cursorId = cursor.id;
    isCustomCursor = cursor.id !== "system";
    document.body.classList.toggle("nb-cursor-on", isCustomCursor);
    // The window's edges keep their resize arrows, and full-screen video the system's pointer.
    cursorStyle.textContent = isCustomCursor
      ? "body.nb-cursor-on, body.nb-cursor-on :not([data-resize]) { cursor: " +
        (cursor.id === "own" ? ownCursorValue(settings.cursorPicture) : cursorValue(cursor.shape)) + " !important; }\n" +
        "body.nb-cursor-on :fullscreen, body.nb-cursor-on :fullscreen * { cursor: auto !important; }"
      : "";
    markSelected(cursorPicker, ".nb-cursor-opt", cursor.id);
  }

  // Asks what the element would be without Nebula's override. Only the elements asked about
  // are let out of it, as lifting it from the whole page would restyle everything.
  function isNativeDragArea(element) {
    if (element.closest("button, a, input, textarea, [role=button], [contenteditable]")) return false;
    var path = [];
    for (var node = element; node; node = node.parentElement) path.push(node);
    path.forEach(function (item) { item.setAttribute("data-nb-probe", ""); });
    var region = "none";
    for (var i = 0; i < path.length && region === "none"; i++) {
      region = getComputedStyle(path[i]).getPropertyValue("app-region") || "none";
    }
    path.forEach(function (item) { item.removeAttribute("data-nb-probe"); });
    return region === "drag";
  }

  // A press on a bar drags the window, and every second one of a fast row is a double-click.
  function moveWindow(event) {
    send(event.detail && event.detail % 2 === 0 ? "maximize" : "drag");
  }

  // Discord marks its own top bar as a native drag area, where Windows shows its own pointer.
  // chrome.css turns that off while a custom one is chosen, so dragging the window by that bar
  // is done here instead.
  function wireCursorDrag() {
    document.addEventListener("mousedown", function (event) {
      if (!isCustomCursor || event.button !== 0 || event.target.closest("#nb-titlebar")) return;
      if (!isNativeDragArea(event.target)) return;
      moveWindow(event);
    });
  }

  // The built-in pointers, and the user's own once there is one.
  function cursors() {
    return settings.cursorPicture ? CURSORS.concat({ id: "own", name: "Your own" }) : CURSORS;
  }

  var shownCursorPicture = null;

  function syncCursorPicture() {
    var hasPicture = !!settings.cursorPicture;
    inMenu(".nb-cursor-choose").textContent = hasPicture ? "Change picture" : "Use your own picture";
    inMenu(".nb-cursor-remove").hidden = !hasPicture;
    inMenu(".nb-cursor-point").hidden = !hasPicture;
    if (settings.cursorPicture === shownCursorPicture) return;
    shownCursorPicture = settings.cursorPicture;
    renderCursorPicker();
    markSelected(cursorPicker, ".nb-cursor-opt", settings.cursorId);
  }

  function setCursorPicture(saved) {
    settings.cursorPicture = saved;
    applyCursor(findById(cursors(), saved ? "own" : settings.cursorId));
    syncCursorPicture();
    send("cursor-picture:" + saved);
  }

  // Cuts off the empty space around the picture, so its tip is where it clicks.
  function encodeCursor(bitmap) {
    var canvas = document.createElement("canvas");
    var fit = Math.min(1, 512 / Math.max(bitmap.width, bitmap.height));
    var width = canvas.width = Math.max(1, Math.round(bitmap.width * fit));
    var height = canvas.height = Math.max(1, Math.round(bitmap.height * fit));
    var context = canvas.getContext("2d", { willReadFrequently: true });
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, width, height);
    bitmap.close();
    var pixels = context.getImageData(0, 0, width, height).data;
    var left = width, top = height, right = -1, bottom = -1;
    for (var y = 0; y < height; y++) {
      for (var x = 0; x < width; x++) {
        if (pixels[(y * width + x) * 4 + 3] < 24) continue;
        left = Math.min(left, x);
        right = Math.max(right, x);
        top = Math.min(top, y);
        bottom = y;
      }
    }
    if (right < 0) throw new Error("the picture is empty");
    var cutWidth = right - left + 1;
    var cutHeight = bottom - top + 1;
    var scale = Math.min(1, CURSOR_SIDE / Math.max(cutWidth, cutHeight));
    var small = document.createElement("canvas");
    small.width = Math.max(1, Math.round(cutWidth * scale));
    small.height = Math.max(1, Math.round(cutHeight * scale));
    var smallContext = small.getContext("2d");
    smallContext.imageSmoothingQuality = "high";
    smallContext.drawImage(canvas, left, top, cutWidth, cutHeight, 0, 0, small.width, small.height);
    var centre = Math.floor(small.width / 2) + "," + Math.floor(small.height / 2);
    return encodeCanvas(small, 1).then(function (dataUrl) {
      return (settings.cursorPoint === "centre" ? centre : "0,0") + ";" + dataUrl;
    });
  }

  function useCursorFile(file) {
    var isNewest = startPictureLoad("cursor");
    createImageBitmap(file).then(encodeCursor).then(function (saved) {
      if (!isNewest()) return;
      showStatus(".nb-cursor-status", "");
      setCursorPicture(saved);
    }).catch(function () {
      if (isNewest()) showStatus(".nb-cursor-status", "Nebula cannot read that file as a picture.", true);
    });
  }

  function setCursorPoint(id) {
    settings.cursorPoint = id;
    syncToggles();
    var saved = settings.cursorPicture;
    var dataUrl = saved.slice(saved.indexOf(";") + 1);
    var image = new Image();
    image.onload = function () {
      // Another picture or point may have been chosen while this one loaded.
      if (settings.cursorPicture !== saved || settings.cursorPoint !== id) return;
      setCursorPicture((id === "centre" ? Math.floor(image.width / 2) + "," + Math.floor(image.height / 2) : "0,0") + ";" + dataUrl);
    };
    image.src = dataUrl;
  }

  function renderCursorPicker() {
    cursorPicker.textContent = "";
    cursors().forEach(function (cursor) {
      var button = createElement("button", "nb-cursor-opt nb-choice");
      button.type = "button";
      button.setAttribute("role", "radio");
      button.dataset.id = cursor.id;
      button.title = cursor.name;
      if (cursor.shape) {
        button.innerHTML = '<svg viewBox="0 0 32 32">' + cursor.shape + "</svg>";
      } else {
        var picture = createElement("img");
        picture.alt = "";
        picture.src = settings.cursorPicture.slice(settings.cursorPicture.indexOf(";") + 1);
        button.appendChild(picture);
      }
      button.appendChild(createElement("span", "", cursor.name));
      cursorPicker.appendChild(button);
    });
  }

  // ---------------------------------------------------------------- font

  var fontStyle = null;
  var fontPicker = null;

  // Starts the setting when it names a font of this PC, like `own:Papyrus`.
  var OWN_FONT = "own:";
  var ownFontPicker = null;
  var installedFonts = [];

  function fontById(id) {
    if (id.indexOf(OWN_FONT) !== 0) return findById(FONTS, id);
    // One that is missing, as on another PC, shows Discord's own font.
    return { id: id, family: '"' + id.slice(OWN_FONT.length) + "\", var(--font-primary, 'Segoe UI'), sans-serif" };
  }

  expose("__nebulaFonts", function (names) {
    if (!ownFontPicker || names.join() === installedFonts.join()) return;
    installedFonts = names;
    renderOwnFonts();
  });

  function renderOwnFonts() {
    var chosen = settings.fontId.indexOf(OWN_FONT) === 0 ? settings.fontId.slice(OWN_FONT.length) : "";
    var names = installedFonts.slice();
    if (chosen && names.indexOf(chosen) < 0) names.unshift(chosen);
    ownFontPicker.textContent = "";
    var prompt = createElement("option", "", "Choose a font from this PC");
    prompt.value = "";
    prompt.disabled = true;
    ownFontPicker.appendChild(prompt);
    names.forEach(function (name) { ownFontPicker.appendChild(createElement("option", "", name)); });
    ownFontPicker.value = chosen;
  }

  // Discord names its fonts in many places, so this covers every element. Code stays monospaced.
  function applyFont(font) {
    settings.fontId = font.id;
    fontStyle.textContent = font.family
      ? "* { font-family: " + font.family + " !important; }\n" +
        ':is(code, pre, [class*="codeLine"], .nb-cp-hex), :is(code, pre, [class*="codeLine"]) * { font-family: var(--font-code, Consolas, monospace) !important; }'
      : "";
    markSelected(fontPicker, ".nb-font", font.id);
    var isOwn = font.id.indexOf(OWN_FONT) === 0;
    ownFontPicker.classList.toggle("active", isOwn);
    if (isOwn && ownFontPicker.value !== font.id.slice(OWN_FONT.length)) renderOwnFonts();
    else if (!isOwn) ownFontPicker.value = "";
  }

  function renderFontPicker() {
    fontPicker.textContent = "";
    FONTS.forEach(function (font) {
      var button = createElement("button", "nb-font nb-choice");
      button.type = "button";
      button.setAttribute("role", "radio");
      button.dataset.id = font.id;
      var family = font.family || "var(--font-primary, 'Segoe UI', sans-serif)";
      ["Aa", font.name].forEach(function (text) {
        var label = createElement("span", "", text);
        // Each choice shows its own font, whichever one is on.
        label.style.setProperty("font-family", family, "important");
        button.appendChild(label);
      });
      button.firstChild.className = "nb-font-sample";
      button.firstChild.setAttribute("aria-hidden", "true");
      fontPicker.appendChild(button);
    });
  }

  // ---------------------------------------------------------------- home button

  var homePicker = null;

  function applyHomeLogo(isOn) {
    settings.homeLogo = isOn;
    rootElement.classList.toggle("nb-home-moon", isOn);
  }

  var homePictureStyle = null;
  var shownHomePicture = "";

  function applyHomePicture(dataUrl) {
    settings.homePicture = dataUrl;
    rootElement.classList.toggle("nb-home-picture", !!dataUrl);
    if (dataUrl === shownHomePicture) return;
    shownHomePicture = dataUrl;
    homePictureStyle.textContent = dataUrl ? 'html { --nb-home-picture: url("' + dataUrl + '"); }' : "";
  }

  function syncHomePicture() {
    var hasPicture = !!settings.homePicture;
    inMenu(".nb-home-choose").textContent = hasPicture ? "Change picture" : "Choose picture";
    inMenu(".nb-home-remove").hidden = !hasPicture;
    inMenu(".nb-home-preview").hidden = !hasPicture;
    // The picture covers the logo.
    inMenu(".nb-home-logo-toggle").disabled = hasPicture || settings.performance;
  }

  function setHomePicture(dataUrl) {
    applyHomePicture(dataUrl);
    syncHomePicture();
    showStatus(".nb-home-status", "");
    send("home-picture:" + dataUrl);
  }

  // Keeps the middle of the picture, as the button is square.
  function encodeHomePicture(bitmap) {
    var cut = Math.min(bitmap.width, bitmap.height);
    var canvas = document.createElement("canvas");
    canvas.width = canvas.height = Math.min(HOME_PICTURE_SIDE, cut);
    var context = canvas.getContext("2d");
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, (bitmap.width - cut) / 2, (bitmap.height - cut) / 2, cut, cut, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return encodeCanvas(canvas);
  }

  function useHomePictureFile(file) {
    var isNewest = startPictureLoad("home");
    createImageBitmap(file).then(encodeHomePicture).then(function (dataUrl) {
      if (isNewest()) setHomePicture(dataUrl);
    }).catch(function () {
      if (isNewest()) showStatus(".nb-home-status", "Nebula cannot read that file as a picture.", true);
    });
  }

  function applyHomeColor(id) {
    var home = findById(HOME_COLORS, id);
    settings.homeId = home.id;
    if (home.color) {
      rootElement.style.setProperty("--nb-home", home.color);
      rootElement.style.setProperty("--nb-home-fg", home.foreground);
    }
    rootElement.classList.toggle("nb-home", !!home.color);
    markSelected(homePicker, ".nb-home-sw", home.id);
  }

  function renderHomePicker() {
    homePicker.textContent = "";
    HOME_COLORS.forEach(function (home) {
      var button = createElement("button", "nb-home-sw" + (home.color ? "" : " nb-home-def"));
      button.type = "button";
      button.setAttribute("role", "radio");
      button.dataset.id = home.id;
      button.title = home.name;
      button.setAttribute("aria-label", home.name);
      if (home.color) button.style.setProperty("--sw", home.color);
      homePicker.appendChild(button);
    });
  }

  // ---------------------------------------------------------------- window settings

  // Switches Nebula itself acts on: the setting, its message and its control.
  var WINDOW_SWITCHES = [
    { setting: "onTop", message: "on-top", control: ".nb-top-toggle" },
    { setting: "closeToTray", message: "close-to-tray", control: ".nb-tray-toggle" },
    { setting: "startup", message: "startup", control: ".nb-startup-toggle" },
    { setting: "badge", message: "badge", control: ".nb-badge-toggle" }
  ];

  function setSwitch(setting, isOn) {
    var entry = WINDOW_SWITCHES.filter(function (item) { return item.setting === setting; })[0];
    settings[setting] = isOn;
    inMenu(entry.control).checked = isOn;
    send(entry.message + ":" + (isOn ? "on" : "off"));
  }

  function showZoom(percent) {
    inMenu(".nb-zoom").value = percent;
    inMenu(".nb-zoom").setAttribute("aria-valuetext", percent + "%");
    inMenu(".nb-zoom-value").textContent = percent + "%";
  }

  function setZoom(percent) {
    percent = clampZoom(percent);
    if (percent !== settings.zoom) {
      settings.zoom = percent;
      send("zoom:" + percent);
    }
    showZoom(percent);
  }

  function wireWindowSettings() {
    WINDOW_SWITCHES.forEach(function (entry) {
      inMenu(entry.control).addEventListener("change", function (event) { setSwitch(entry.setting, event.target.checked); });
    });
    var slider = inMenu(".nb-zoom");
    // Zooming moves the slider itself, so the page only zooms once it is let go.
    slider.addEventListener("input", function () { showZoom(Number(slider.value)); });
    slider.addEventListener("change", function () { setZoom(Number(slider.value)); });
  }

  var isPageFullscreen = false;

  function reportFullscreen() {
    var isFullscreen = !!document.fullscreenElement;
    if (isFullscreen === isPageFullscreen) return;
    isPageFullscreen = isFullscreen;
    updateDrift();
    send("fullscreen:" + (isFullscreen ? "on" : "off"));
  }

  // ---------------------------------------------------------------- window edges

  var edgeStrips = null;
  // Which sides of this view lie on the window's edge, once Nebula says so.
  var knownEdges = null;
  var isMaximized = false;

  expose("__nebulaEdges", function (edges) {
    knownEdges = edges;
    syncEdges();
  });

  // Until then: the split client has the first one on its left, and the dock is beside them both.
  function ownEdges() {
    return knownEdges || {
      left: !window.__nebulaIsSplit && !(settings.dock && settings.dockSide === "left"),
      right: !(settings.dock && settings.dockSide === "right")
    };
  }

  // Zooming shrinks the page's own units but not the screen's.
  function fillsScreen() {
    return window.innerHeight * settings.zoom / 100 >= screen.height - 1;
  }

  function syncEdges() {
    if (!edgeStrips) return;
    var edges = ownEdges();
    var isFixed = isMaximized || (typeof edges.fullscreen === "boolean" ? edges.fullscreen : fillsScreen());
    edgeStrips.forEach(function (strip) {
      var direction = strip.dataset.resize;
      strip.hidden = isFixed || (/w$/.test(direction) && !edges.left) || (/e$/.test(direction) && !edges.right);
    });
  }

  // Whether the right edge is where a scrollbar is, which then only gives up a sliver.
  function isOverScrollbar(x, y) {
    return document.elementsFromPoint(x, y).some(function (element) {
      if (element.dataset && element.dataset.resize) return false;
      var width = element.offsetWidth - element.clientWidth;
      if (!(width > 2) || element.scrollHeight <= element.clientHeight) return false;
      return /auto|scroll/.test(getComputedStyle(element).overflowY) && x >= element.getBoundingClientRect().right - width;
    });
  }

  function buildEdges(titlebar) {
    var layer = createElement("div");
    layer.id = "nb-edges";
    layer.setAttribute("aria-hidden", "true");
    edgeStrips = ["n", "ne", "e", "se", "s", "sw", "w", "nw"].map(function (direction) {
      var strip = createElement("i");
      strip.dataset.resize = direction;
      // The top one lies in the title bar, under its buttons.
      (direction === "n" ? titlebar : layer).appendChild(strip);
      return strip;
    });
    document.body.appendChild(layer);
    document.addEventListener("mousedown", function (event) {
      var strip = event.target.closest && event.target.closest("[data-resize]");
      if (!strip || event.button !== 0) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      send("resize:" + strip.dataset.resize);
    }, true);
    var right = layer.querySelector('[data-resize="e"]');
    document.addEventListener("mousemove", function (event) {
      if (right.hidden || event.clientX < window.innerWidth - EDGE_WIDTH) return;
      right.classList.toggle("nb-slim", isOverScrollbar(event.clientX, event.clientY));
    }, { passive: true });
    window.addEventListener("resize", syncEdges);
    syncEdges();
  }

  // ---------------------------------------------------------------- liquid glass

  var glassStyle = null;
  var glassSettleTimer = 0;

  // The stylesheet draws every glass surface from these.
  function glassVariables(look) {
    var opacity = glassOpacity(look);
    return "--nb-gl-blur:" + look[0] / GLASS_DEFAULTS[0] +
      ";--nb-gl-lo:" + opacity.low + ";--nb-gl-hi:" + opacity.high +
      ";--nb-gl-color:" + look[2] / GLASS_DEFAULTS[2] + ";--nb-gl-shine:" + look[3] / GLASS_DEFAULTS[3];
  }

  function applyGlassLook() {
    var css = settings.glass ? ":root{" + glassVariables(settings.glassLook) + "}" : "";
    // Every element on the page is styled again when this changes.
    if (glassStyle.textContent !== css) glassStyle.textContent = css;
  }

  function glassSliders() {
    return Array.from(menuPanel.querySelectorAll(".nb-glass-slider"));
  }

  // Puts a look on the sliders and their example.
  function showGlassLook(look) {
    glassSliders().forEach(function (input, index) {
      var text = look[index] + GLASS_SLIDERS[index].unit;
      input.value = look[index];
      input.disabled = !settings.glass;
      input.setAttribute("aria-valuetext", text);
      input.nextElementSibling.textContent = text;
    });
    inMenu(".nb-glass-reset").disabled = !settings.glass || look.join() === GLASS_DEFAULTS.join();
    inMenu(".nb-glass-demo").style.cssText = glassVariables(look);
    inMenu(".nb-glass-demo").classList.toggle("nb-off", !settings.glass);
  }

  function saveGlassLook(look) {
    if (look.join() === settings.glassLook.join()) return;
    settings.glassLook = look;
    applyGlassLook();
    retheme(false);
    send("glass-look:" + look.join());
  }

  function wireGlassSliders() {
    function chosenLook() {
      return glassSliders().map(function (slider) { return Number(slider.value); });
    }
    // Restyling all of Discord on every step would make the slider stutter, so only the example
    // follows a drag and the client changes once.
    glassSliders().forEach(function (input) {
      input.addEventListener("input", function () {
        clearTimeout(glassSettleTimer);
        showGlassLook(chosenLook());
      });
      input.addEventListener("change", function () {
        clearTimeout(glassSettleTimer);
        glassSettleTimer = setTimeout(function () { saveGlassLook(chosenLook()); }, GLASS_SETTLE_MS);
      });
    });
  }

  function setGlass(isOn) {
    settings.glass = isOn;
    rootElement.classList.toggle("nb-glass", isOn);
    applyGlassLook();
    showGlassLook(settings.glassLook);
    noteInput();
    send("glass:" + (isOn ? "on" : "off"));
    retheme(true);
  }

  function setWallSides(isOn) {
    settings.wallSides = isOn;
    rootElement.classList.toggle("nb-wall-sides", isOn);
    send("wall-sides:" + (isOn ? "on" : "off"));
  }

  // Glass blurs what drifts behind it, over and over, so the colours only drift while Nebula is
  // being used. Their speed eases in and out, as stopping dead would show.
  // They move a few pixels a second and are soft all over, so a step of a tenth of a second is less
  // than a pixel and cannot be seen, while the glass is drawn far less often.
  var isDriftWanted = false;
  var driftSpeed = 1;
  var driftTimer = 0;
  var driftSteppedAt = 0;
  var driftRestTimer = 0;
  var lastInputAt = 0;

  function moveDrift(elapsed) {
    ambientLayer.getAnimations({ subtree: true }).forEach(function (animation) { animation.currentTime += elapsed; });
  }

  function stopDrift() {
    clearInterval(driftTimer);
    driftTimer = 0;
  }

  function stepDrift() {
    var now = performance.now();
    // A late step must not turn into a jump.
    var elapsed = Math.min(DRIFT_MAX_STEP_MS, Math.max(0, now - driftSteppedAt));
    driftSteppedAt = now;
    var change = elapsed / DRIFT_EASE_MS;
    driftSpeed = Math.min(1, Math.max(0, driftSpeed + (isDriftWanted ? change : -change)));
    if (driftSpeed) moveDrift(elapsed * driftSpeed);
    if (!driftSpeed && !isDriftWanted) stopDrift();
  }

  function easeDrift() {
    if (driftTimer) return;
    driftSteppedAt = performance.now();
    driftTimer = setInterval(stepDrift, DRIFT_STEP_MS);
  }

  // Behind something full screen nobody sees the colours.
  function isDriftSeen() {
    var full = document.fullscreenElement;
    return isForeground && !document.hidden && (!full || full.contains(ambientLayer));
  }

  function restDriftWhenIdle() {
    driftRestTimer = 0;
    var wait = lastInputAt + DRIFT_REST_MS - performance.now();
    if (wait > 0) {
      driftRestTimer = setTimeout(restDriftWhenIdle, wait);
    } else {
      isDriftWanted = false;
      easeDrift();
    }
  }

  function noteInput() {
    if (!ambientLayer || !settings.glass || hasWall || ownMotionList.matches || !isDriftSeen()) return;
    lastInputAt = performance.now();
    if (!driftRestTimer) driftRestTimer = setTimeout(restDriftWhenIdle, DRIFT_REST_MS);
    if (isDriftWanted) return;
    isDriftWanted = true;
    easeDrift();
  }

  // In the background the drift stops at once, as nobody sees it slow down.
  function updateDrift() {
    if (!ambientLayer) return;
    if (isDriftSeen()) return noteInput();
    clearTimeout(driftRestTimer);
    driftRestTimer = 0;
    isDriftWanted = false;
    driftSpeed = 0;
    stopDrift();
  }

  function watchInput() {
    ["pointermove", "pointerdown", "wheel", "keydown"].forEach(function (type) {
      window.addEventListener(type, noteInput, { capture: true, passive: true });
    });
    noteInput();
  }

  function buildAmbientLayer() {
    ambientLayer = createElement("div");
    ambientLayer.id = "nb-ambient";
    ambientLayer.setAttribute("aria-hidden", "true");
    ambientLayer.innerHTML = "<i></i><i></i><i></i>";
    document.body.appendChild(ambientLayer);
  }

  // ---------------------------------------------------------------- background picture

  var hasWall = false;
  var wallImage = null;
  var wallUrl = "";
  var wallBlob = null;

  function buildWall() {
    var wall = createElement("div");
    wall.id = "nb-wall";
    wall.setAttribute("aria-hidden", "true");
    wallImage = createElement("i");
    wall.appendChild(wallImage);
    document.body.appendChild(wall);
  }

  function applyBlur() {
    wallImage.style.setProperty("--blur", settings.blur + "px");
    wallImage.style.filter = settings.blur ? "" : "none";
    inMenu(".nb-wall-blur").value = settings.blur;
    inMenu(".nb-wall-blur-value").textContent = settings.blur ? settings.blur + " px" : "Off";
  }

  // A blob keeps the picture as bytes, where a data URL would stay in memory as text.
  function pictureBlob(dataUrl) {
    var parts = dataUrl.split(",");
    var binary = atob(parts[1]);
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return new Blob([bytes], { type: parts[0].slice(5).split(";")[0] });
  }

  var isLoadingWall = false;

  function showWallStatus(text, isError) {
    isLoadingWall = false;
    showStatus(".nb-wall-status", text, isError);
  }

  function syncWallControls() {
    inMenu(".nb-wall-choose").textContent = hasWall ? "Change picture" : "Choose picture";
    inMenu(".nb-wall-remove").hidden = !hasWall;
    inMenu(".nb-wall-blur-row").hidden = !hasWall;
    inMenu(".nb-wall-sides-toggle").closest(".nb-wall-sides-row").hidden = !hasWall;
  }

  expose("__nebulaBackground", function (dataUrl) {
    if (!menuPanel) return;
    if (wallUrl) URL.revokeObjectURL(wallUrl);
    wallBlob = dataUrl ? pictureBlob(dataUrl) : null;
    wallUrl = wallBlob ? URL.createObjectURL(wallBlob) : "";
    hasWall = !!wallUrl;
    wallImage.style.backgroundImage = hasWall ? 'url("' + wallUrl + '")' : "";
    rootElement.classList.toggle("nb-has-wall", hasWall);
    noteInput();
    showWallStatus("");
    syncWallControls();
    retheme(false);
  });

  expose("__nebulaBackgroundError", function (text) {
    if (menuPanel) showWallStatus(text, true);
  });

  // The picture is laid out across the whole window, and each view shows its own part.
  expose("__nebulaSpan", function (span) {
    if (!wallImage) return;
    wallImage.style.setProperty("--span-x", -span.x + "px");
    wallImage.style.setProperty("--span-width", span.width + "px");
  });

  function encodePicture(bitmap) {
    var scale = Math.min(1, MAX_BACKGROUND_SIDE / Math.max(bitmap.width, bitmap.height));
    var canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    canvas.getContext("2d").drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return encodeCanvas(canvas);
  }

  function encodeCanvas(canvas, quality) {
    return new Promise(function (resolve, reject) {
      canvas.toBlob(function (blob) {
        canvas.width = canvas.height = 0;
        if (!blob) return reject(new Error("the picture could not be encoded"));
        var reader = new FileReader();
        reader.onload = function () { resolve(reader.result); };
        reader.onerror = reject;
        reader.readAsDataURL(blob);
      }, "image/webp", quality || 0.88);
    });
  }

  function useBackgroundFile(file) {
    showWallStatus("Loading…");
    isLoadingWall = true;
    var isNewest = startPictureLoad("wall");
    createImageBitmap(file).then(encodePicture).then(function (dataUrl) {
      if (isNewest()) send("background-set:" + dataUrl);
    }).catch(function () {
      if (isNewest()) showWallStatus("Nebula cannot read that file as a picture.", true);
    });
  }

  // The hue most of the weight falls on, with the saturation and lightness found there.
  function strongestHue(colors, weigh) {
    var bins = Array.from({ length: 36 }, function () { return { weight: 0, x: 0, y: 0, saturation: 0, lightness: 0 }; });
    colors.forEach(function (hsl) {
      var weight = weigh(hsl);
      var bin = bins[Math.floor(hsl[0] / 10) % 36];
      var angle = hsl[0] * Math.PI / 180;
      bin.weight += weight;
      bin.x += Math.cos(angle) * weight;
      bin.y += Math.sin(angle) * weight;
      bin.saturation += hsl[1] * weight;
      bin.lightness += hsl[2] * weight;
    });
    var best = bins.reduce(function (first, second) { return second.weight > first.weight ? second : first; });
    if (!best.weight) return [0, 0, 0];
    return [(Math.atan2(best.y, best.x) * 180 / Math.PI + 360) % 360, best.saturation / best.weight, best.lightness / best.weight];
  }

  function colorfulness(hsl) {
    return hsl[1] / 100 * (1 - Math.abs(hsl[2] / 50 - 1));
  }

  // A dark background and a vivid accent out of a picture's pixels. Grey pictures keep the accent.
  function colorsFromPixels(pixels, currentAccent) {
    var colors = [];
    for (var i = 0; i < pixels.length; i += 4) {
      if (pixels[i + 3] >= 128) colors.push(rgbToHsl(pixels[i], pixels[i + 1], pixels[i + 2]));
    }
    var vivid = colors.filter(function (hsl) { return colorfulness(hsl) >= 0.25; });
    if (!colors.length || vivid.length < colors.length * MIN_VIVID_SHARE) return { bg: "#0e0e10", accent: currentAccent, isGrey: true };
    // Every pixel counts for the background, dark ones most, and only strong colour for the accent.
    var base = strongestHue(colors, function (hsl) { return Math.min(colorfulness(hsl), 0.3) * (1.2 - hsl[2] / 100); });
    var bg = hslToHex(base[0], Math.min(55, Math.max(25, base[1])), 7);
    var accent = strongestHue(vivid, function (hsl) { return Math.pow(colorfulness(hsl), 2); });
    accent = [accent[0], Math.min(95, Math.max(60, accent[1])), Math.min(75, Math.max(60, accent[2]))];
    var panel = makeCustomTheme(bg, currentAccent).panel;
    moveToContrast(accent, 0.5, relativeLuminance.apply(null, hexToHsl(panel)), MIN_TEXT_CONTRAST);
    return { bg: bg, accent: hslToHex(accent[0], accent[1], accent[2]), isGrey: false };
  }

  function matchPicture() {
    if (!wallBlob) return showStatus(".nb-match-status", "Choose a background picture first, under Appearance.", true);
    showStatus(".nb-match-status", "");
    var blob = wallBlob;
    var size = { resizeWidth: SAMPLE_SIDE, resizeHeight: SAMPLE_SIDE, resizeQuality: "medium" };
    createImageBitmap(blob, size).then(function (bitmap) {
      var canvas = document.createElement("canvas");
      canvas.width = canvas.height = SAMPLE_SIDE;
      var context = canvas.getContext("2d", { willReadFrequently: true });
      context.drawImage(bitmap, 0, 0);
      bitmap.close();
      var colors = colorsFromPixels(context.getImageData(0, 0, SAMPLE_SIDE, SAMPLE_SIDE).data, themeById(settings.themeId).accent);
      if (blob !== wallBlob || !menuPopover.isOpen()) return;
      previewColors(colors);
      showStatus(".nb-match-status", colors.isGrey
        ? "This picture has no strong colour, so your accent stays. Save theme keeps it."
        : "Previewing your picture's colours. Save theme keeps them.");
    }).catch(function () {
      showStatus(".nb-match-status", "Nebula could not read the picture's colours.", true);
    });
  }

  // ---------------------------------------------------------------- profile for the dock

  // The parts of Discord's own code Nebula uses, each by functions only it has.
  var DISCORD_PARTS = {
    users: ["getCurrentUser", "getUser"],
    presence: ["getStatus", "getActivities", "isMobileOnline"],
    guilds: ["getGuild", "getGuilds", "getGuildCount"],
    friends: ["getFriendIDs", "isFriend"],
    channels: ["getOrEnsurePrivateChannel"],
    messages: ["sendMessage", "editMessage"],
    rest: ["get", "post", "put", "patch", "del"]
  };
  var foundParts = {};
  // When a missing part may be searched for again, and how long the wait after that is.
  var partSearches = {};
  var discordLoaders = [];
  var lastProfileJson = "";
  var profileTimer = 0;
  var isUserKnown = false;
  // Since when Discord has had no user, or 0.
  var noUserSince = 0;

  function hasFunctions(object, names) {
    return names.every(function (name) { return typeof object[name] === "function"; });
  }

  // Some of Discord's objects answer to every name, so one that knows this is not a match.
  function answersToAnything(object) {
    return object.nebulaNoSuchName !== undefined;
  }

  function isPart(candidate, name) {
    try {
      return hasFunctions(candidate, DISCORD_PARTS[name]) && !answersToAnything(candidate);
    } catch (error) {
      return false;
    }
  }

  // Discord runs several loaders at once, and each one answers with its own modules. One that
  // starts later still gets to see what was pushed before.
  function findLoaders() {
    if (discordLoaders.length) return;
    try {
      window.webpackChunkdiscord_app.push([[Symbol("nebula")], {}, function (loader) {
        if (discordLoaders.indexOf(loader) < 0) discordLoaders.push(loader);
      }]);
    } catch (error) { /* Discord's loader is not ready yet */ }
  }

  // Looks through Discord's loaded code once, for every part that is still missing.
  function searchDiscord() {
    findLoaders();
    var missing = Object.keys(DISCORD_PARTS).filter(function (name) { return !foundParts[name]; });
    discordLoaders.forEach(function (loader) {
      for (var key in loader.c) {
        if (!missing.length) return;
        try {
          var exported = loader.c[key].exports;
          if (!exported || typeof exported !== "object" || exported === window) continue;
          [exported].concat(Object.values(exported)).forEach(function (candidate) {
            if (!candidate || typeof candidate !== "object") return;
            missing = missing.filter(function (name) {
              if (!isPart(candidate, name)) return true;
              foundParts[name] = candidate;
              return false;
            });
          });
        } catch (error) { /* some exports throw when read */ }
      }
    });
    return missing;
  }

  // One of DISCORD_PARTS, or null if it is not there or was looked for only just now.
  function discordPart(name) {
    if (foundParts[name]) return foundParts[name];
    var now = performance.now();
    if (partSearches[name] && now < partSearches[name].nextAt) return null;
    searchDiscord().forEach(function (other) {
      var search = partSearches[other] = partSearches[other] || { nextAt: 0, wait: SEARCH_WAIT_MS };
      search.nextAt = Math.max(search.nextAt, now + search.wait);
      // Only what was asked for waits longer next time. The others may just not be loaded yet.
      if (other === name && discordLoaders.length) search.wait = Math.min(MAX_SEARCH_WAIT_MS, search.wait * 2);
    });
    return foundParts[name] || null;
  }

  function findUserStore() {
    return discordPart("users");
  }

  function currentUser(store) {
    try {
      var user = store && store.getCurrentUser();
      return user && user.id ? user : null;
    } catch (error) {
      return null;
    }
  }

  function accountCreatedAt(userId) {
    try {
      return new Date(Number((BigInt(userId) >> 22n) + DISCORD_EPOCH_MS)).toISOString();
    } catch (error) {
      return "";
    }
  }

  function avatarUrl(user) {
    if (user.avatar) return "https://cdn.discordapp.com/avatars/" + user.id + "/" + user.avatar + ".webp?size=128";
    return "https://cdn.discordapp.com/embed/avatars/" + (BigInt(user.id) >> 22n) % 6n + ".png";
  }

  function describeProfile(name, username, id, avatar) {
    return { name: name, username: username, id: id, joined: id ? accountCreatedAt(id) : "", avatar: avatar, status: "Signed in", isSignedIn: true };
  }

  // What Discord's user panel shows, for when its code cannot be asked.
  function readUserPanel(panel) {
    var image = panel.querySelector('img[class*="avatar"]') || panel.querySelector("img");
    var label = panel.querySelector('[class*="nameTag"] :is(div, span)');
    var avatar = image ? image.src : "";
    var match = /avatars\/(\d{15,})\//.exec(avatar);
    return describeProfile(label ? label.textContent.trim() : "", "", match ? match[1] : "", avatar);
  }

  // The signed-in user, a "signed out" placeholder, or null while Discord loads.
  function readProfile() {
    var store = findUserStore();
    var user = currentUser(store);
    var profile = null;
    if (user) {
      profile = describeProfile(user.globalName || user.username || "", user.username || "", user.id, avatarUrl(user));
    } else if (!isLoginPage()) {
      var panel = document.querySelector('section[class*="panels_"]') || document.querySelector('[class*="panels_"]');
      if (panel) profile = readUserPanel(panel);
    }
    var isMissing = !profile && !!store;
    noUserSince = isMissing ? noUserSince || performance.now() : 0;
    if (!user && (isLoginPage() || (isMissing && performance.now() - noUserSince >= SIGNED_OUT_AFTER_MS))) {
      return { name: "N/A", username: "", id: "", joined: "", avatar: "", status: "Signed out", isSignedIn: false };
    }
    return profile && profile.name ? profile : null;
  }

  // The dock shows the first client's user, so the second one has nothing to report.
  function wantsProfile() {
    return settings.dock && !window.__nebulaIsSplit;
  }

  function reportProfile() {
    if (!wantsProfile()) return;
    var profile = readProfile();
    if (!profile) return;
    isUserKnown = profile.isSignedIn;
    syncProfileTimer();
    var json = JSON.stringify(profile);
    if (json === lastProfileJson) return;
    lastProfileJson = json;
    send("profile:" + json);
  }

  function lookupError(failure) {
    var status = failure && failure.status;
    if (status === 401 || status === 403) return "Sign in to Discord to look up accounts.";
    if (status === 404) return "No account has that ID.";
    if (status === 429) return "Too many lookups. Try again in a minute.";
    return "The lookup did not work. Try again.";
  }

  // Asks Discord, as the signed-in user, who owns an ID. The dock cannot, as it is signed out.
  expose("__nebulaLookup", function (id) {
    function answer(result) {
      result.id = id;
      send("lookup-result:" + JSON.stringify(result));
    }
    function describe(user) {
      var tag = user.discriminator;
      answer({
        name: user.globalName || user.global_name || "",
        username: user.username + (tag && tag !== "0" && tag !== "0000" ? "#" + tag : ""),
        avatar: user.avatar || "",
        // Picks the default picture of accounts that still have one.
        discriminator: tag || "",
        joined: accountCreatedAt(id)
      });
    }
    var store = findUserStore();
    var known = null;
    try { known = store && store.getUser(id); } catch (error) { /* ask Discord instead */ }
    if (known && known.username) return describe(known);
    var restApi = discordPart("rest");
    if (!restApi) return answer({ error: "Discord is still loading. Try again in a moment." });
    restApi.get({ url: "/users/" + id }).then(function (response) {
      describe(response.body);
    }).catch(function (failure) {
      answer({ error: lookupError(failure) });
    });
  });

  function syncProfileTimer() {
    // In the background a user who is known stays the same.
    var shouldPoll = wantsProfile() && (isForeground || !isUserKnown);
    if (shouldPoll && !profileTimer) {
      profileTimer = setInterval(reportProfile, PROFILE_POLL_MS);
    } else if (!shouldPoll && profileTimer) {
      clearInterval(profileTimer);
      profileTimer = 0;
    }
  }

  // ---------------------------------------------------------------- keyboard

  // Keys Discord was told are down, so it also hears them come up. Push to talk would stick otherwise.
  var keysHeldInDiscord = new Set();

  // Nebula's window in front of Discord, if one is open. It gets the keys before anyone else.
  function frontWindow() {
    if (updatePrompt && updatePrompt.isOpen()) return updatePrompt;
    if (menuPopover && menuPopover.isOpen()) return { onKey: onMenuKey };
    return null;
  }

  function closePopoversWithEscape(event) {
    if (event.key !== "Escape" || !popovers.some(function (popover) { return popover.isOpen(); })) return false;
    event.preventDefault();
    popovers.forEach(function (popover) { popover.close(); });
    return true;
  }

  // Which of Nebula's shortcuts a key press is, if any. Letters go by what the key types, or by
  // its place on keyboards that type no Latin letters.
  function shortcutFor(event) {
    // AltGr types characters, and Windows reports it as Ctrl and Alt together.
    if (event.isComposing || event.metaKey || event.getModifierState("AltGraph")) return "";
    var key = event.key.toLowerCase();
    if (!event.ctrlKey && !event.altKey && !event.shiftKey) {
      return { f12: "split", f11: "fullscreen" }[key] || "";
    }
    if (event.ctrlKey && !event.altKey) {
      if (key === "=" || key === "+") return "zoom-in";
      if (key === "-") return "zoom-out";
      return key === "0" || (event.code === "Digit0" && !event.shiftKey) ? "zoom-reset" : "";
    }
    if (event.altKey && event.shiftKey && !event.ctrlKey) {
      var letter = /^[a-z]$/.test(key) ? key : event.code.replace("Key", "").toLowerCase();
      return { s: "settings", d: "dock", t: "on-top", n: "new-window", l: "lock" }[letter] || "";
    }
    return "";
  }

  var SHORTCUT_ACTIONS = {
    "split": function () { send("split"); },
    "new-window": function () { send("window:new"); },
    "fullscreen": function () { send("fullscreen:toggle"); },
    "zoom-in": function () { setZoom(settings.zoom + ZOOM_STEP); },
    "zoom-out": function () { setZoom(settings.zoom - ZOOM_STEP); },
    "zoom-reset": function () { setZoom(100); },
    "settings": function () { menuPopover.toggle(); },
    "dock": function () { setDock(!settings.dock); },
    "lock": function () { send("lock"); },
    "on-top": function () { setSwitch("onTop", !settings.onTop); }
  };

  function runShortcut(event) {
    var name = menuPopover ? shortcutFor(event) : "";
    if (!name) return false;
    event.preventDefault();
    var canRepeat = name.indexOf("zoom") === 0;
    // The update prompt waits for an answer, so settings do not open behind it.
    var isBlocked = name === "settings" && updatePrompt && updatePrompt.isOpen();
    if (!isBlocked && (canRepeat || !event.repeat)) SHORTCUT_ACTIONS[name]();
    return true;
  }

  // Stopping a key here hides it from Discord. Typing, Tab and copying still work, as the
  // browser does those itself.
  function onKeyDown(event) {
    // Filling in a saved login can send one that names no key.
    if (typeof event.key !== "string") return;
    var front = frontWindow();
    if (runShortcut(event) || (colorPicker && colorPicker.onKey(event))) { /* done */ }
    else if (front) front.onKey(event);
    // Escape would otherwise also reach Discord, which marks the open channel as read.
    else if (!closePopoversWithEscape(event)) {
      keysHeldInDiscord.add(event.code);
      return;
    }
    event.stopImmediatePropagation();
  }

  function onKeyUp(event) {
    var isDiscords = keysHeldInDiscord.delete(event.code);
    if (!isDiscords && frontWindow()) event.stopImmediatePropagation();
  }

  // Added before Discord's scripts run, so these come before its own listeners.
  window.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("keyup", onKeyUp, true);
  window.addEventListener("keypress", function (event) {
    if (frontWindow()) event.stopImmediatePropagation();
  }, true);
  window.addEventListener("blur", function (event) {
    if (event.target === window) keysHeldInDiscord.clear();
  });

  // Discord has menus of its own. On its page links, such as Friends and Shop, the browser would
  // show one instead, with "Open link in new window".
  window.addEventListener("contextmenu", function (event) {
    var link = event.target.closest && event.target.closest("a[href]");
    if (link && link.origin === location.origin && !event.target.closest("input, textarea, [contenteditable='true']")) event.preventDefault();
  });

  // ---------------------------------------------------------------- focus

  // Remembers what had focus before a window opened, and gives it back afterwards.
  function createFocusKeeper(panel) {
    var previous = null;
    return {
      remember: function () { previous = document.activeElement; },
      restore: function () {
        var current = document.activeElement;
        var isFree = !current || current === document.body || panel.contains(current);
        if (isFree && previous && previous.isConnected) previous.focus({ preventScroll: true });
        previous = null;
      }
    };
  }

  // Keeps the Tab key inside a window. The title bar stays usable with the mouse, so it is not inert.
  function keepTabInside(event, panel) {
    var stops = Array.from(panel.querySelectorAll("a[href], button, input, select, textarea, [tabindex]")).filter(function (element) {
      return element.tabIndex >= 0 && !element.disabled && !element.closest("[inert]") && element.checkVisibility({ visibilityProperty: true });
    });
    var current = document.activeElement;
    var edge = stops[event.shiftKey ? 0 : stops.length - 1];
    var isInside = panel.contains(current);
    // From the window itself, going back also leaves it.
    if (isInside && current !== edge && !(event.shiftKey && stops.indexOf(current) < 0)) return;
    event.preventDefault();
    var next = stops[event.shiftKey ? stops.length - 1 : 0];
    if (next) next.focus();
  }

  // Keeps typing and clicks inside the window in front.
  function syncInert() {
    var isPrompting = !!updatePrompt && updatePrompt.isOpen();
    var app = document.getElementById("app-mount");
    if (app) app.inert = isPrompting || menuPopover.isOpen();
    popovers.forEach(function (popover) { popover.panel.inert = isPrompting; });
  }

  // ---------------------------------------------------------------- popover menus

  var popovers = [];

  // A panel opened from a title bar button. Only one is open at a time.
  function createPopover(panel, trigger, hooks) {
    var popover = {
      panel: panel,
      isOpen: function () { return panel.classList.contains("open"); },
      open: function () {
        if (popover.isOpen()) return;
        popovers.forEach(function (other) { if (other !== popover) other.close(); });
        panel.classList.add("open");
        trigger.setAttribute("aria-expanded", "true");
        if (hooks && hooks.onOpen) hooks.onOpen();
      },
      close: function () {
        if (!popover.isOpen()) return;
        if (hooks && hooks.beforeClose) hooks.beforeClose();
        if (colorPicker) colorPicker.closeIn(panel);
        panel.classList.remove("open");
        trigger.setAttribute("aria-expanded", "false");
        if (hooks && hooks.onClose) hooks.onClose();
      },
      toggle: function () {
        if (popover.isOpen()) popover.close();
        else popover.open();
      },
      contains: function (node) { return panel.contains(node) || trigger.contains(node); }
    };
    trigger.setAttribute("aria-expanded", "false");
    trigger.addEventListener("click", popover.toggle);
    // Discord moves typing and pasting on its page into the open chat.
    ["keydown", "keypress", "paste"].forEach(function (name) {
      panel.addEventListener(name, function (event) { event.stopPropagation(); });
    });
    popovers.push(popover);
    return popover;
  }

  function wirePopoverDismissal() {
    document.addEventListener("mousedown", function (event) {
      if (event.target.closest("#nb-update")) return;
      popovers.forEach(function (popover) {
        if (!popover.contains(event.target)) popover.close();
      });
    });
  }

  // ---------------------------------------------------------------- colour picker

  var PICKER_HOSTS = "#nb-menu, #nb-dev";
  var colorPicker = null;

  // A button that holds a colour and opens Nebula's own picker. Like the browser's colour field
  // it has a `value`, and sends `input` while picking and `change` once a colour is settled.
  function createColorField(label, presets) {
    var field = createElement("button", "nb-color");
    var value = "#000000";
    field.type = "button";
    field.title = label;
    field.setAttribute("aria-label", label + " colour");
    field.setAttribute("aria-haspopup", "dialog");
    Object.defineProperty(field, "value", {
      get: function () { return value; },
      set: function (hex) {
        value = String(hex).toLowerCase();
        field.style.setProperty("--picked", value);
        if (colorPicker) colorPicker.sync(field);
      }
    });
    field.value = value;
    field.addEventListener("click", function () {
      if (!colorPicker) colorPicker = buildColorPicker();
      colorPicker.toggle(field, label, presets || THEMES.map(function (theme) { return theme.accent; }));
    });
    return field;
  }

  // Hue in degrees, saturation and brightness from 0 to 1.
  function hexToHsv(hex) {
    var rgb = hexToRgb(hex);
    var max = Math.max.apply(null, rgb);
    var min = Math.min.apply(null, rgb);
    return { hue: rgbToHsl(rgb[0], rgb[1], rgb[2])[0], saturation: max ? (max - min) / max : 0, brightness: max / 255 };
  }

  function hsvToHex(hsv) {
    var lightness = hsv.brightness * (1 - hsv.saturation / 2);
    var room = Math.min(lightness, 1 - lightness);
    return hslToHex(hsv.hue, room ? (hsv.brightness - lightness) / room * 100 : 0, lightness * 100);
  }

  function limit(value, max) {
    return Math.min(max, Math.max(0, value));
  }

  function buildColorPicker() {
    var panel = createElement("div");
    panel.id = "nb-picker";
    panel.setAttribute("role", "dialog");
    panel.innerHTML =
      '<div class="nb-cp-area" role="slider" tabindex="0" aria-label="Saturation and brightness"><i></i></div>' +
      '<div class="nb-cp-hue" role="slider" tabindex="0" aria-label="Hue" aria-valuemin="0" aria-valuemax="360"><i></i></div>' +
      '<div class="nb-cp-row"><span class="nb-cp-now"></span>' +
      '<input class="nb-cp-hex" type="text" maxlength="7" spellcheck="false" autocomplete="off" aria-label="Hex colour"></div>' +
      '<div class="nb-cp-presets" role="group" aria-label="Suggested colours"></div>';
    var area = panel.querySelector(".nb-cp-area");
    var hueBar = panel.querySelector(".nb-cp-hue");
    var hexInput = panel.querySelector(".nb-cp-hex");
    var presetList = panel.querySelector(".nb-cp-presets");
    var field = null;
    var hsv = { hue: 0, saturation: 0, brightness: 0 };
    var isUnsettled = false;

    function draw() {
      panel.style.setProperty("--hue", hsv.hue);
      panel.style.setProperty("--x", hsv.saturation * 100 + "%");
      panel.style.setProperty("--y", (1 - hsv.brightness) * 100 + "%");
      panel.style.setProperty("--hue-x", hsv.hue / 3.6 + "%");
      panel.style.setProperty("--now", field.value);
      hueBar.setAttribute("aria-valuenow", Math.round(hsv.hue));
      area.setAttribute("aria-valuenow", Math.round(hsv.saturation * 100));
      area.setAttribute("aria-valuetext", "Saturation " + Math.round(hsv.saturation * 100) + "%, brightness " + Math.round(hsv.brightness * 100) + "%");
      // Rewriting what is being typed would move the caret.
      if (document.activeElement !== hexInput) hexInput.value = field.value;
    }

    // Greys and black have no hue of their own, so the one on the bar stays.
    function read(hex) {
      var next = hexToHsv(hex);
      if (!next.saturation || !next.brightness) next.hue = hsv.hue;
      if (!next.brightness) next.saturation = hsv.saturation;
      hsv = next;
    }

    function settle() {
      if (!isUnsettled) return;
      isUnsettled = false;
      field.dispatchEvent(new Event("change", { bubbles: true }));
    }

    function pick(hex) {
      if (hex === field.value) return draw();
      isUnsettled = true;
      field.value = hex;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }

    function pickHsv() {
      pick(hsvToHex(hsv));
    }

    function followPointer(element, move) {
      var isHeld = false;
      element.addEventListener("pointerdown", function (event) {
        if (event.button !== 0) return;
        isHeld = true;
        element.setPointerCapture(event.pointerId);
        moveTo(event);
      });
      element.addEventListener("pointermove", function (event) { if (isHeld) moveTo(event); });
      ["pointerup", "pointercancel"].forEach(function (type) {
        element.addEventListener(type, function () {
          if (!isHeld) return;
          isHeld = false;
          settle();
        });
      });
      function moveTo(event) {
        var box = element.getBoundingClientRect();
        move(limit((event.clientX - box.left) / box.width, 1), limit((event.clientY - box.top) / box.height, 1));
        pickHsv();
      }
    }

    followPointer(area, function (x, y) {
      hsv.saturation = x;
      hsv.brightness = 1 - y;
    });
    followPointer(hueBar, function (x) { hsv.hue = x * 360; });

    // The # and the short form are optional.
    function typedHex() {
      var match = /^#?([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(hexInput.value.trim());
      if (!match) return "";
      var digits = match[1].length === 3 ? match[1].replace(/./g, "$&$&") : match[1];
      return "#" + digits.toLowerCase();
    }

    hexInput.addEventListener("input", function () {
      var hex = typedHex();
      hexInput.classList.toggle("nb-cp-bad", !hex);
      // Three digits may be the start of six, so they wait for Enter.
      if (hex && hexInput.value.trim().replace("#", "").length === 6) pick(hex);
    });

    function finishTyping() {
      var hex = typedHex();
      if (hex) pick(hex);
      hexInput.classList.remove("nb-cp-bad");
      hexInput.value = field.value;
      settle();
    }

    hexInput.addEventListener("blur", function () { if (field) finishTyping(); });

    presetList.addEventListener("click", function (event) {
      var button = event.target.closest("[data-hex]");
      if (!button) return;
      pick(button.dataset.hex);
      settle();
    });

    function place(host) {
      var outer = host.getBoundingClientRect();
      var box = field.getBoundingClientRect();
      var left = box.left - outer.left - host.clientLeft;
      var below = box.bottom - outer.top - host.clientTop + 8;
      var above = box.top - outer.top - host.clientTop - panel.offsetHeight - 8;
      var top = below + panel.offsetHeight > host.clientHeight - 8 && above >= 8 ? above : below;
      panel.style.left = Math.max(8, Math.min(left, host.clientWidth - panel.offsetWidth - 8)) + "px";
      panel.style.top = Math.max(8, Math.min(top, host.clientHeight - panel.offsetHeight - 8)) + "px";
    }

    function open(nextField, label, presets) {
      var host = nextField.closest(PICKER_HOSTS);
      if (!host) return;
      field = nextField;
      panel.setAttribute("aria-label", label + " colour");
      presetList.replaceChildren.apply(presetList, presets.map(function (hex) {
        var button = createElement("button");
        button.type = "button";
        button.dataset.hex = hex;
        button.title = hex;
        button.setAttribute("aria-label", hex);
        button.style.background = hex;
        return button;
      }));
      host.appendChild(panel);
      field.setAttribute("aria-expanded", "true");
      read(field.value);
      hexInput.value = field.value;
      draw();
      place(host);
      area.focus({ preventScroll: true });
    }

    function close() {
      if (!field) return;
      if (document.activeElement === hexInput) finishTyping();
      settle();
      var hadFocus = panel.contains(document.activeElement);
      var closed = field;
      field = null;
      closed.setAttribute("aria-expanded", "false");
      panel.remove();
      if (hadFocus) closed.focus({ preventScroll: true });
    }

    document.addEventListener("mousedown", function (event) {
      if (!field || panel.contains(event.target)) return;
      // Its own button closes it with the click that follows.
      if (!(field.closest("label") || field).contains(event.target)) close();
    }, true);
    document.addEventListener("scroll", function (event) {
      if (field && event.target.contains(field)) close();
    }, true);
    window.addEventListener("resize", close);

    return {
      toggle: function (nextField, label, presets) {
        var isSame = nextField === field;
        close();
        if (!isSame) open(nextField, label, presets);
      },
      sync: function (changed) {
        if (changed !== field) return;
        if (hsvToHex(hsv) !== field.value) read(field.value);
        draw();
      },
      closeIn: function (host) { if (host.contains(panel)) close(); },
      // Whether the picker used the key, which then goes no further.
      onKey: function (event) {
        if (!field || event.isComposing) return false;
        if (event.key === "Escape") {
          event.preventDefault();
          close();
          return true;
        }
        if (event.target === hexInput && event.key === "Enter") {
          event.preventDefault();
          finishTyping();
          return true;
        }
        var x = { ArrowRight: 1, ArrowLeft: -1 }[event.key] || 0;
        var y = { ArrowUp: 1, ArrowDown: -1 }[event.key] || 0;
        if ((!x && !y) || (event.target !== area && event.target !== hueBar)) return false;
        event.preventDefault();
        var step = event.shiftKey ? 0.1 : 0.01;
        if (event.target === hueBar) {
          hsv.hue = limit(hsv.hue + (x + y) * step * 360, 360);
        } else {
          hsv.saturation = limit(hsv.saturation + x * step, 1);
          hsv.brightness = limit(hsv.brightness + y * step, 1);
        }
        pickHsv();
        return true;
      }
    };
  }

  // ---------------------------------------------------------------- settings menu

  var menuPanel = null;
  var menuPopover = null;
  var themeList = null;
  var pickerPreview = null;
  var backgroundPicker = null;
  var accentPicker = null;

  // One settings section. Search hides its `nb-item` parts one by one, going by their text and `keys`.
  function group(title, items, keys) {
    return '<div class="nb-group" data-keys="' + (keys || "") + '"><h4 class="nb-m-head">' + title + "</h4>" + items.join("") + "</div>";
  }

  function item(html, keys) {
    return '<div class="nb-item" data-keys="' + (keys || "") + '">' + html + "</div>";
  }

  function hint(text) {
    return '<p class="nb-m-hint">' + text + "</p>";
  }

  function switchItem(className, label, hintText, keys) {
    return item('<label class="nb-m-row"><span>' + label + '</span><input class="nb-toggle ' + className +
      '" type="checkbox" role="switch"></label>' + (hintText ? hint(hintText) : ""), keys);
  }

  // A few choices side by side, stored under `setting`.
  function segmentItem(setting, label, choices, keys) {
    return item('<div class="nb-seg-row"><span>' + label + '</span><div class="nb-seg" role="radiogroup" aria-label="' + label +
      '" data-setting="' + setting + '">' + choices.map(function (choice) {
        return '<button class="nb-seg-opt" type="button" role="radio" data-id="' + choice.id + '">' + choice.name + "</button>";
      }).join("") + "</div></div>", keys);
  }

  function status(className) {
    return '<p class="' + className + ' nb-data-status" role="status" hidden></p>';
  }

  var SHORTCUTS = [
    { keys: ["F12"], name: "Split the window into two clients" },
    { keys: ["Alt", "Shift", "N"], name: "Open another window" },
    { keys: ["F11"], name: "Full screen" },
    { keys: ["Ctrl", "="], name: "Zoom in" },
    { keys: ["Ctrl", "-"], name: "Zoom out" },
    { keys: ["Ctrl", "0"], name: "Reset zoom" },
    { keys: ["Alt", "Shift", "S"], name: "Open or close settings" },
    { keys: ["Alt", "Shift", "D"], name: "Show or hide the dock" },
    { keys: ["Alt", "Shift", "T"], name: "Always on top" },
    { keys: ["Alt", "Shift", "L"], name: "Lock Nebula" }
  ];

  // Tabs whose settings have no effect under full performance.
  var PAUSED_TABS = ["themes", "look", "widgets"];

  var TABS = [
    { id: "themes", name: "Themes", icon: ICONS.theme, html:
      group("Theme", [item('<div class="nb-m-list" role="radiogroup" aria-label="Theme"></div>', "colour color")]) +
      group("Make your own", [
        item('<div class="nb-m-custom">' +
          '<label class="nb-pick nb-pick-bg">Background</label><label class="nb-pick nb-pick-accent">Accent</label>' +
          '<button class="nb-save nb-gbtn nb-primary" type="button">Save theme</button></div>' +
          hint("Pick two colours to preview them. Save keeps them."), "custom color"),
        item('<div class="nb-data-btns"><button class="nb-match nb-gbtn" type="button">Match my picture</button></div>' + status("nb-match-status") +
          hint("Takes both colours from your background picture."), "background wallpaper color"),
        item('<form class="nb-code-form"><input class="nb-field nb-code" type="text" maxlength="40" placeholder="NB1-0d0a1f-a78bfa" spellcheck="false" autocomplete="off" aria-label="Theme code">' +
          '<button class="nb-code-use nb-gbtn" type="submit">Preview code</button>' +
          '<button class="nb-code-copy nb-gbtn" type="button">Copy theme code</button></form>' + status("nb-code-status") +
          hint("A code carries a theme's two colours, to share it or bring one in."), "share paste import color")
      ]) },
    { id: "look", name: "Appearance", icon: ICONS.look, html:
      group("Background picture", [item(
        '<div class="nb-data-btns"><button class="nb-wall-choose nb-gbtn" type="button">Choose picture</button>' +
        '<button class="nb-wall-remove nb-gbtn" type="button" hidden>Remove</button></div>' +
        '<input class="nb-wall-file" type="file" accept="image/*" aria-label="Background picture" hidden>' +
        '<label class="nb-slider-row nb-wall-blur-row" hidden><span>Blur</span><input class="nb-slider nb-wall-blur" type="range" min="0" max="40" step="1"><span class="nb-slider-value nb-wall-blur-value"></span></label>' +
        status("nb-wall-status") + hint("Shown behind Discord instead of a solid colour. Animated pictures stay still."), "wallpaper image"),
        '<div class="nb-wall-sides-row" hidden>' + switchItem("nb-wall-sides-toggle", "Picture behind sidebars", "Also shows it behind the server list, channel and message lists, your user panel and profile panels.", "background wallpaper transparent sidebar") + '</div>']) +
      group("Look", [switchItem("nb-glass-toggle", "Liquid glass", "Frosted, see-through panels in your theme colours.", "transparent blur")].concat(
        GLASS_SLIDERS.map(function (slider) {
          return item('<label class="nb-slider-row nb-glass-row"><span>' + slider.name + '</span><input class="nb-slider nb-glass-slider" type="range" min="0" max="' +
            slider.max + '" step="1"><span class="nb-slider-value"></span></label>', "liquid glass " + slider.keys);
        }),
        item('<div class="nb-glass-demo" aria-hidden="true"><p>Nebula Nebula Nebula Nebula Nebula Nebula Nebula Nebula Nebula Nebula Nebula Nebula</p><span>Example button</span></div>' +
          '<button class="nb-glass-reset nb-gbtn" type="button">Reset glass</button>' +
          hint("The example follows as you drag. Let go and everything made of liquid glass changes, the dock too. This window always keeps some blur and tint, so you can read it."), "liquid glass default preview example"))) +
      group("Font", [item('<div class="nb-m-choices nb-m-fonts" role="radiogroup" aria-label="Font"></div>' +
        hint("Changes the text in all of Discord and the dock's widgets. Code blocks stay monospaced."), "text typeface typography serif mono sans"),
        item('<select class="nb-font-own nb-field" aria-label="Your own font"></select>' +
          hint("Or any font installed on this PC."), "your own font custom installed typeface")]) +
      group("Cursor", [item('<div class="nb-m-choices nb-m-cursors" role="radiogroup" aria-label="Cursor"></div>', "mouse pointer"),
        item('<div class="nb-data-btns"><button class="nb-cursor-choose nb-gbtn" type="button">Use your own picture</button>' +
          '<button class="nb-cursor-remove nb-gbtn" type="button" hidden>Remove</button></div>' +
          '<input class="nb-cursor-file" type="file" accept="image/*,.cur" aria-label="Cursor picture" hidden>' +
          status("nb-cursor-status") + hint("Shown at up to 32 pixels, without the empty space around it. Pictures with a see-through background work best, and animated ones stay still."), "your own cursor custom image mouse pointer"),
        '<div class="nb-cursor-point" hidden>' + segmentItem("cursorPoint", "Clicks with", [{ id: "tip", name: "Top left" }, { id: "centre", name: "Centre" }], "cursor mouse pointer hotspot") + "</div>"]) +
      group("Discord home button", [switchItem("nb-home-logo-toggle", "Nebula logo", "Shows Nebula's moon on the button that opens your direct messages. It takes the colour you pick below.", "discord home moon icon dms colour color"),
        item('<div class="nb-data-btns nb-home-btns"><i class="nb-home-preview" aria-hidden="true" hidden></i><button class="nb-home-choose nb-gbtn" type="button">Choose picture</button>' +
          '<button class="nb-home-remove nb-gbtn" type="button" hidden>Remove</button></div>' +
          '<input class="nb-home-file" type="file" accept="image/*" aria-label="Home button picture" hidden>' +
          status("nb-home-status") + hint("Your own picture on that button, instead of a logo. The middle is cut out to fit, and animated pictures stay still."), "custom image picture icon logo dms direct messages"),
        item('<div class="nb-m-homes" role="radiogroup" aria-label="Discord home button"></div>', "colour color logo")]) },
    { id: "widgets", name: "Widgets", icon: ICONS.widgets, html:
      group("Dock", [switchItem("nb-dock-toggle", "Show the dock", "A panel along the side of the window. Drag its widgets to reorder them.", "sidebar right left"),
        segmentItem("dockSide", "Side", [{ id: "left", name: "Left" }, { id: "right", name: "Right" }], "dock position sidebar")]) +
      group("Widgets", ['<div class="nb-m-widgets"></div>' + hint("With every widget off, the dock is an empty panel.")]) +
      group("Locations", [
        item('<div class="nb-m-places"></div>', "city place weather time zone"),
        segmentItem("clockHours", "Clock", [{ id: "auto", name: "Auto" }, { id: "12", name: "12-hour" }, { id: "24", name: "24-hour" }], "time format"),
        segmentItem("tempUnit", "Temperature", [{ id: "c", name: "°C" }, { id: "f", name: "°F" }], "weather celsius fahrenheit unit")
      ]) },
    { id: "window", name: "Window", icon: ICONS.window, html:
      group("Zoom", [item(
        '<div class="nb-slider-row"><input class="nb-slider nb-zoom" type="range" min="' + MIN_ZOOM + '" max="' + MAX_ZOOM + '" step="' + ZOOM_STEP + '" aria-label="Zoom">' +
        '<span class="nb-slider-value nb-zoom-value"></span><button class="nb-zoom-reset nb-gbtn" type="button" aria-label="Reset zoom">Reset</button></div>', "size scale text bigger smaller")]) +
      group("Windows", [item('<div class="nb-data-btns"><button class="nb-new-window nb-gbtn" type="button">Open another window</button></div>' +
        hint("Every window uses the same Discord login and settings. Starting Nebula again opens one too."), "new multiple second instance")]) +
      group("App lock", [item('<div class="nb-data-btns"><button class="nb-pin-set nb-gbtn" type="button">Set a PIN</button>' +
        '<button class="nb-pin-change nb-gbtn" type="button" hidden>Change PIN</button><button class="nb-pin-remove nb-gbtn" type="button" hidden>Turn off</button></div>' +
        hint("Nebula asks for your PIN each time you open it, and when you press the lock in the title bar."), "pin password privacy security lock screen")]) +
      group("Behaviour", [
        switchItem("nb-top-toggle", "Always on top", "Keeps Nebula above other windows.", "pin behavior"),
        switchItem("nb-tray-toggle", "Close to tray", "The close button hides Nebula beside the clock instead of quitting.", "minimize background quit exit behavior"),
        switchItem("nb-startup-toggle", "Start with Windows", "", "startup boot autostart login behavior"),
        switchItem("nb-badge-toggle", "Unread badge", "Shows unread mentions on the taskbar button.", "notifications mentions count behavior")
      ]) },
    { id: "power", name: "Performance", icon: ICONS.power, html:
      group("Full performance", [switchItem("nb-fast-toggle", "Make everything as fast as possible",
        "Turns off themes, colours, your background picture, liquid glass, custom fonts and cursors, the dock and animations, in Discord too. Turn it off and they all come back as they were.",
        "speed fps lag light low end gpu cpu memory animations")]) +
      group("Power", [switchItem("nb-throttle-toggle", "Slow to 10 FPS when tabbed out", "Saves CPU and GPU while Nebula is in the background.", "battery fps throttle")]) },
    { id: "keys", name: "Shortcuts", icon: ICONS.keyboard, html:
      group("Keyboard shortcuts", SHORTCUTS.map(function (shortcut) {
        return item('<div class="nb-key-row"><span>' + shortcut.name + '</span><span class="nb-keys">' +
          shortcut.keys.map(function (key) { return "<kbd>" + key + "</kbd>"; }).join("<i>+</i>") + "</span></div>", "hotkey keys " + shortcut.keys.join("+"));
      }), "hotkeys") },
    { id: "data", name: "Data & setup", icon: ICONS.data, html:
      group("Setup", [item(
        '<button class="nb-restart nb-gbtn" type="button">Restart set up</button>')]) +
      group("Data", [item(
        '<div class="nb-data-btns"><button class="nb-export nb-gbtn" type="button">Export data</button>' +
        '<button class="nb-import nb-gbtn" type="button">Import data</button></div>' +
        status("nb-backup-status") + hint("Exports leave out your background picture."), "backup save restore")]) +
      group("Remove Nebula", [item(
        '<button class="nb-wipe nb-gbtn nb-danger" type="button">Wipe all data</button>', "uninstall delete")]) },
    { id: "info", name: "Info", icon: ICONS.info, html:
      group("Updates", [item(
        '<div class="nb-version-row"><span class="nb-version"></span><button class="nb-check nb-gbtn" type="button">Check for updates</button></div>' +
        status("nb-update-status") + '<div class="nb-notes nb-update-notes" role="region" aria-label="Release notes" tabindex="0" hidden></div>', "version release notes about")]) +
      group("Community", [item(
        '<button class="nb-invite nb-gbtn nb-info-btn" type="button">' + ICONS.discord + "<span>Join our Discord</span></button>" +
        status("nb-invite-status"), "server invite support help chat")]) +
      group("Source code", [item(
        '<a class="nb-gbtn nb-info-btn" href="' + REPO_URL + '" target="_blank" rel="noopener noreferrer">' + ICONS.github + "<span>Nebula on GitHub</span></a>" +
        hint("Opens in your browser."), "repo repository open source link")]) }
  ];

  var WIDGETS = [
    { id: "time", name: "Time and date" },
    { id: "weather", name: "Weather" },
    { id: "discord", name: "Discord account" },
    { id: "lookup", name: "User lookup" },
    { id: "notes", name: "Notes" },
    { id: "timer", name: "Timer" }
  ];

  var MENU_HTML =
    '<div class="nb-win" role="dialog" aria-modal="true" aria-label="Nebula settings" tabindex="-1">' +
    '<aside class="nb-side"><div class="nb-side-title">Settings</div>' +
    '<label class="nb-place-search nb-search">' + ICONS.search + '<input class="nb-search-input" type="text" maxlength="60" placeholder="Search settings" spellcheck="false" autocomplete="off" aria-label="Search settings"></label>' +
    '<div class="nb-tabs" role="tablist" aria-orientation="vertical" aria-label="Settings"><span class="nb-tab-glow" aria-hidden="true"></span>' +
    TABS.map(function (tab) {
      return '<button class="nb-tab" type="button" role="tab" id="nb-tab-' + tab.id + '" aria-controls="nb-page-' + tab.id +
        '" data-id="' + tab.id + '" title="' + tab.name + '">' + tab.icon + "<span>" + tab.name + "</span></button>";
    }).join("") + "</div>" +
    '<button class="nb-me" type="button" aria-haspopup="dialog" aria-expanded="false"><img class="nb-me-pic" alt=""><span class="nb-me-text"><span class="nb-me-name"></span><span class="nb-me-user"></span></span></button></aside>' +
    '<div class="nb-body"><header class="nb-body-head"><h2 class="nb-body-title"></h2>' +
    '<button class="nb-win-close" type="button" title="Close" aria-label="Close settings">' + ICONS.close + "</button></header>" +
    TABS.map(function (tab) {
      return '<section class="nb-page" role="tabpanel" id="nb-page-' + tab.id + '" aria-labelledby="nb-tab-' + tab.id + '" hidden><h3 class="nb-page-title">' + tab.name + "</h3>" +
        (PAUSED_TABS.indexOf(tab.id) < 0 ? "" : '<p class="nb-paused" hidden>Full performance is on, so these are paused. They come back when you turn it off in the Performance tab.</p>') + tab.html + "</section>";
    }).join("") + '<p class="nb-no-match" role="status"></p></div>' +
    '<section class="nb-card" role="dialog" aria-label="Account info" tabindex="-1" hidden><div class="nb-card-head">' +
    '<div class="nb-card-id"><img class="nb-card-pic" alt=""><div class="nb-card-text"><span class="nb-card-name"></span><span class="nb-card-user"></span><span class="nb-card-status" hidden></span></div></div>' +
    '<button class="nb-card-close" type="button" title="Close" aria-label="Close account info">' + ICONS.close + '</button></div><dl class="nb-card-facts"></dl></section></div>';

  var currentTab = TABS[0].id;

  // Puts the highlight behind the open tab. It slides there, except when the window has just opened.
  function moveTabGlow(isInstant) {
    var glow = inMenu(".nb-tab-glow");
    var button = inMenu(".nb-tab.active");
    glow.classList.toggle("nb-shown", !!button);
    if (!button || !button.offsetWidth) return;
    if (isInstant) glow.style.transition = "none";
    glow.style.width = button.offsetWidth + "px";
    glow.style.height = button.offsetHeight + "px";
    glow.style.transform = "translate(" + button.offsetLeft + "px, " + button.offsetTop + "px)";
    if (!isInstant) return;
    glow.getBoundingClientRect();
    glow.style.transition = "";
  }

  // Opens a tab, ending any search.
  function showTab(id) {
    currentTab = id;
    inMenu(".nb-search-input").value = "";
    if (menuPanel.classList.contains("nb-searching")) filterSettings();
    TABS.forEach(function (tab) {
      var isCurrent = tab.id === id;
      var button = inMenu("#nb-tab-" + tab.id);
      button.classList.toggle("active", isCurrent);
      button.setAttribute("aria-selected", String(isCurrent));
      button.tabIndex = isCurrent ? 0 : -1;
      inMenu("#nb-page-" + tab.id).hidden = !isCurrent;
      if (isCurrent) inMenu(".nb-body-title").textContent = tab.name;
    });
    moveTabGlow();
  }

  // Shows every setting that has all the typed words in its own text, its section's or its tab's.
  function filterSettings() {
    var words = inMenu(".nb-search-input").value.toLowerCase().split(/\s+/).filter(Boolean);
    var isSearching = words.length > 0;
    var total = 0;
    menuPanel.classList.toggle("nb-searching", isSearching);
    TABS.forEach(function (tab) {
      var page = inMenu("#nb-page-" + tab.id);
      var found = 0;
      page.querySelectorAll(".nb-group").forEach(function (section) {
        var sectionText = [tab.name, section.querySelector(".nb-m-head").textContent, section.dataset.keys].join(" ");
        var foundHere = 0;
        section.querySelectorAll(".nb-item").forEach(function (entry) {
          var text = [sectionText, entry.textContent, entry.dataset.keys].join(" ").toLowerCase();
          var isMatch = words.every(function (word) { return text.indexOf(word) >= 0; });
          entry.classList.toggle("nb-unmatched", !isMatch);
          // Some only show once there is a picture to set them for.
          var hiddenPart = entry.closest("[hidden]");
          var isShown = !hiddenPart || !section.contains(hiddenPart);
          if (isMatch && isShown) foundHere++;
        });
        section.classList.toggle("nb-unmatched", isSearching && !foundHere);
        found += foundHere;
      });
      page.hidden = isSearching ? !found : tab.id !== currentTab;
      var isOpen = !isSearching && tab.id === currentTab;
      inMenu("#nb-tab-" + tab.id).classList.toggle("active", isOpen);
      inMenu("#nb-tab-" + tab.id).setAttribute("aria-selected", String(isOpen));
      total += found;
    });
    moveTabGlow();
    inMenu(".nb-body-title").textContent = isSearching ? "Search" : TABS.filter(function (tab) { return tab.id === currentTab; })[0].name;
    inMenu(".nb-no-match").textContent = isSearching && !total ? "Nothing found for “" + words.join(" ") + "”." : "";
    inMenu(".nb-body").scrollTop = 0;
  }

  var ARROW_STEPS = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };

  var pendingChoice = null;
  var choiceTimer = 0;

  // Makes the choice the arrow keys rest on, if it still waits.
  function settleChoice() {
    clearTimeout(choiceTimer);
    var choice = pendingChoice;
    pendingChoice = null;
    if (choice) choice.click();
  }

  // Arrow keys move through a group of choices and pick the one they rest on. Picking each one on
  // the way would restyle all of Discord over and over while a key is held.
  function moveBetweenChoices(event, step) {
    var choice = event.target.closest('[role="radiogroup"] [role="radio"]');
    if (!choice) return;
    event.preventDefault();
    var group = choice.closest('[role="radiogroup"]');
    var choices = Array.from(group.querySelectorAll('[role="radio"]'));
    var next = choices[(choices.indexOf(choice) + step + choices.length) % choices.length];
    if (pendingChoice && !group.contains(pendingChoice)) settleChoice();
    next.focus();
    pendingChoice = next;
    clearTimeout(choiceTimer);
    choiceTimer = setTimeout(settleChoice, CHOICE_SETTLE_MS);
  }

  function onMenuKey(event) {
    if (event.isComposing) return;
    if (event.key === "Tab") return keepTabInside(event, menuPanel);
    if (event.key === "Escape") {
      if (isProfileCardOpen()) {
        event.preventDefault();
        return closeProfileCard();
      }
      // The first Escape in a search only ends the search.
      if (event.target.closest(".nb-search") && event.target.value) {
        event.preventDefault();
        return showTab(currentTab);
      }
      return closePopoversWithEscape(event);
    }
    placeRows.forEach(function (row) { row.onKey(event); });
    var step = ARROW_STEPS[event.key];
    if (!step || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    moveBetweenTabs(event, step);
    moveBetweenChoices(event, step);
  }

  function moveBetweenTabs(event, step) {
    var button = event.target.closest(".nb-tab");
    if (!button) return;
    event.preventDefault();
    var index = TABS.findIndex(function (tab) { return tab.id === button.dataset.id; });
    var next = TABS[(index + step + TABS.length) % TABS.length];
    showTab(next.id);
    inMenu("#nb-tab-" + next.id).focus();
  }

  // The signed-in Discord user, in the corner of the settings window.
  function syncMe() {
    var profile = readProfile();
    var isSignedIn = !!profile && profile.isSignedIn;
    var picture = inMenu(".nb-me-pic");
    inMenu(".nb-me-name").textContent = isSignedIn ? profile.name : "Not signed in";
    inMenu(".nb-me-user").textContent = isSignedIn && profile.username ? "@" + profile.username : "";
    inMenu(".nb-me").title = isSignedIn ? "Account info" : "Not signed in";
    inMenu(".nb-me").disabled = !isSignedIn;
    picture.style.visibility = isSignedIn && profile.avatar ? "" : "hidden";
    if (isSignedIn && profile.avatar && picture.src !== profile.avatar) picture.src = profile.avatar;
  }

  // ---------------------------------------------------------------- account info

  var PREMIUM_NAMES = ["None", "Nitro Classic", "Nitro", "Nitro Basic"];
  var STATUS_NAMES = { online: "Online", idle: "Idle", dnd: "Do not disturb", offline: "Invisible", invisible: "Invisible", streaming: "Streaming" };
  var infoTimer = 0;

  // What a store answers, or undefined if Discord has changed it.
  function askStore(name, ask) {
    try {
      var store = discordPart(name);
      return store ? ask(store) : undefined;
    } catch (error) {
      return undefined;
    }
  }

  function yesNo(value) {
    return typeof value === "boolean" ? (value ? "On" : "Off") : "";
  }

  function accountAge(date) {
    var days = Math.max(0, Math.floor((Date.now() - date) / 86400000));
    var count = days < 60 ? days : days < 730 ? Math.floor(days / 30.44) : Math.floor(days / 365.25);
    var unit = days < 60 ? "day" : days < 730 ? "month" : "year";
    return count + " " + unit + (count === 1 ? "" : "s");
  }

  // One fact on the card. Facts Discord does not give are left out.
  function addInfo(label, value, extra) {
    if (value === undefined || value === null || value === "") return;
    var row = createElement("div", "nb-info");
    row.appendChild(createElement("dt", "", label));
    var text = createElement("dd", "", String(value));
    row.appendChild(text);
    if (extra) extra(text);
    inMenu(".nb-card-facts").appendChild(row);
  }

  // Emails and phone numbers stay covered until asked for, as others may see the screen.
  function addPrivateInfo(label, value) {
    if (typeof value !== "string" || !value) return;
    addInfo(label, "•••••••", function (text) {
      var button = createElement("button", "nb-card-btn", "Show");
      button.type = "button";
      button.setAttribute("aria-label", "Show " + label.toLowerCase());
      button.addEventListener("click", function () {
        var isHidden = button.textContent === "Show";
        text.firstChild.textContent = isHidden ? value : "•••••••";
        button.textContent = isHidden ? "Hide" : "Show";
        button.setAttribute("aria-label", button.textContent + " " + label.toLowerCase());
      });
      text.appendChild(button);
    });
  }

  function addCopyButton(value) {
    return function (text) {
      var button = createElement("button", "nb-card-btn", "Copy");
      button.type = "button";
      button.addEventListener("click", function () { copyText(value, button, "Copy"); });
      text.appendChild(button);
    };
  }

  // Shown on this page only. None of it is saved or sent anywhere.
  function fillProfileCard(profile) {
    var user = currentUser(findUserStore()) || {};
    var joined = profile.joined ? new Date(profile.joined) : null;
    inMenu(".nb-card-facts").textContent = "";
    inMenu(".nb-card-name").textContent = profile.name;
    inMenu(".nb-card-user").textContent = profile.username ? "@" + profile.username : "";
    inMenu(".nb-card-pic").src = profile.avatar;
    inMenu(".nb-card-status").hidden = true;
    addInfo("User ID", profile.id, addCopyButton(profile.id));
    addInfo("Joined Discord", joined && joined.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }));
    addPrivateInfo("Email", user.email);
    addPrivateInfo("Phone", user.phone);
    addInfo("Account age", joined && accountAge(joined));
    addInfo("Nitro", user.id && PREMIUM_NAMES[user.premiumType || 0]);
    addInfo("Two-factor login", yesNo(user.mfaEnabled));
    addInfo("Email verified", typeof user.verified === "boolean" ? (user.verified ? "Yes" : "No") : "");
    // Finding Discord's stores the first time takes a moment, so the card opens before that.
    clearTimeout(infoTimer);
    infoTimer = setTimeout(function () {
      if (!isProfileCardOpen() || !profile.id) return;
      var status = askStore("presence", function (store) { return store.getStatus(profile.id); });
      if (STATUS_NAMES[status]) {
        inMenu(".nb-card-status").textContent = STATUS_NAMES[status];
        inMenu(".nb-card-status").dataset.status = status;
        inMenu(".nb-card-status").hidden = false;
      }
      addInfo("Servers", askStore("guilds", function (store) { return store.getGuildCount(); }));
      addInfo("Friends", askStore("friends", function (store) { return store.getFriendIDs().length; }));
    }, 50);
  }

  function isProfileCardOpen() {
    return !inMenu(".nb-card").hidden;
  }

  function openProfileCard() {
    var profile = readProfile();
    if (!profile || profile.status !== "Signed in") return syncMe();
    inMenu(".nb-card").hidden = false;
    inMenu(".nb-me").setAttribute("aria-expanded", "true");
    fillProfileCard(profile);
    inMenu(".nb-card").focus({ preventScroll: true });
  }

  function closeProfileCard() {
    if (!isProfileCardOpen()) return;
    var hadFocus = inMenu(".nb-card").contains(document.activeElement);
    clearTimeout(infoTimer);
    inMenu(".nb-card").hidden = true;
    // Nothing private stays on the page.
    inMenu(".nb-card-facts").textContent = "";
    inMenu(".nb-me").setAttribute("aria-expanded", "false");
    if (hadFocus) inMenu(".nb-me").focus({ preventScroll: true });
  }

  function buildWidgetToggles() {
    WIDGETS.forEach(function (widget) {
      var row = createElement("label", "nb-m-row nb-item");
      row.dataset.keys = "dock card";
      row.appendChild(createElement("span", "", widget.name));
      var toggle = createElement("input", "nb-toggle nb-widget-toggle");
      toggle.type = "checkbox";
      toggle.setAttribute("role", "switch");
      toggle.dataset.id = widget.id;
      toggle.addEventListener("change", function () {
        settings.hiddenWidgets = WIDGETS.map(function (item) { return item.id; }).filter(function (id) {
          return id === widget.id ? !toggle.checked : settings.hiddenWidgets.indexOf(id) >= 0;
        });
        send("hidden-widgets:" + settings.hiddenWidgets.join(","));
      });
      row.appendChild(toggle);
      inMenu(".nb-m-widgets").appendChild(row);
    });
  }

  function inMenu(selector) {
    return menuPanel.querySelector(selector);
  }

  function showStatus(selector, text, isError) {
    var status = inMenu(selector);
    status.textContent = text;
    status.hidden = !text;
    status.classList.toggle("nb-error", !!isError);
  }

  function closePlaceRows() {
    placeRows.forEach(function (row) { row.setOpen(false); });
  }

  function renderThemeList() {
    var themes = THEMES.slice();
    if (settings.customColors) themes.push(themeById("custom"));
    themeList.textContent = "";
    themes.forEach(function (theme) {
      var option = createElement("button", "nb-opt");
      option.type = "button";
      option.setAttribute("role", "radio");
      option.dataset.id = theme.id;
      option.style.setProperty("--sw-bg", theme.bg);
      option.style.setProperty("--sw-accent", theme.accent);
      var label = createElement("span", "nb-opt-text");
      label.appendChild(createElement("span", "nb-opt-name", theme.name));
      label.appendChild(createElement("span", "nb-opt-blurb", theme.blurb));
      option.appendChild(createElement("span", "nb-swatch"));
      option.appendChild(label);
      option.appendChild(createElement("span", "nb-tick", "✓"));
      themeList.appendChild(option);
    });
    markSelected(themeList, ".nb-opt", currentTheme.id);
  }

  function syncColorPickers() {
    var colors = themeById(settings.themeId);
    backgroundPicker.value = colors.bg;
    accentPicker.value = colors.accent;
  }

  function pickedTheme() {
    return makeCustomTheme(backgroundPicker.value, accentPicker.value);
  }

  function previewPickedColors() {
    isPreviewingTheme = true;
    pickerPreview.show(themeVariables(pickedTheme()));
  }

  function previewColors(colors) {
    backgroundPicker.value = colors.bg;
    accentPicker.value = colors.accent;
    previewPickedColors();
  }

  // What the theme on screen looks like as a code, saved or not.
  function themeCode() {
    var theme = isPreviewingTheme ? pickedTheme() : currentTheme;
    return "NB1-" + theme.bg.slice(1) + "-" + theme.accent.slice(1);
  }

  function useThemeCode(event) {
    event.preventDefault();
    var match = THEME_CODE.exec(inMenu(".nb-code").value.trim());
    if (!match) return showStatus(".nb-code-status", "That is not a theme code. One looks like NB1-0d0a1f-a78bfa.", true);
    previewColors({ bg: "#" + match[1].toLowerCase(), accent: "#" + match[2].toLowerCase() });
    showStatus(".nb-code-status", "Previewing this theme. Save theme keeps it.");
  }

  // Notes about a preview no longer hold once another theme is chosen or saved.
  function clearThemeNotes() {
    showStatus(".nb-code-status", "");
    showStatus(".nb-match-status", "");
    inMenu(".nb-code").value = "";
  }

  function revertPreview() {
    if (!isPreviewingTheme) return;
    isPreviewingTheme = false;
    applyTheme(themeById(settings.themeId), false);
    syncColorPickers();
  }

  function saveCustomTheme() {
    var theme = pickedTheme();
    settings.customColors = { bg: theme.bg, accent: theme.accent };
    isPreviewingTheme = false;
    send("custom:" + JSON.stringify(settings.customColors));
    renderThemeList();
    applyTheme(theme, true);
    syncColorPickers();
    clearThemeNotes();
  }

  function syncToggles() {
    inMenu(".nb-glass-toggle").checked = settings.glass;
    showGlassLook(settings.glassLook);
    inMenu(".nb-wall-sides-toggle").checked = settings.wallSides;
    inMenu(".nb-home-logo-toggle").checked = settings.homeLogo;
    syncHomePicture();
    syncCursorPicture();
    inMenu(".nb-throttle-toggle").checked = settings.throttle;
    inMenu(".nb-throttle-toggle").disabled = settings.performance;
    inMenu(".nb-fast-toggle").checked = settings.performance;
    PAUSED_TABS.forEach(function (id) {
      var page = inMenu("#nb-page-" + id);
      page.querySelector(".nb-paused").hidden = !settings.performance;
      page.querySelectorAll(".nb-group").forEach(function (section) { section.inert = settings.performance; });
    });
    WINDOW_SWITCHES.forEach(function (entry) { inMenu(entry.control).checked = settings[entry.setting]; });
    inMenu(".nb-pin-set").hidden = settings.hasPin;
    inMenu(".nb-pin-change").hidden = inMenu(".nb-pin-remove").hidden = !settings.hasPin;
    showZoom(settings.zoom);
    menuPanel.querySelectorAll(".nb-seg").forEach(function (segment) {
      markSelected(segment, ".nb-seg-opt", settings[segment.dataset.setting]);
    });
    inMenu(".nb-version").textContent = settings.version ? "Nebula " + settings.version : "Nebula";
    inMenu(".nb-check").hidden = !settings.canUpdate;
    inMenu(".nb-dock-toggle").checked = settings.dock;
    menuPanel.querySelectorAll(".nb-widget-toggle").forEach(function (toggle) {
      toggle.checked = settings.hiddenWidgets.indexOf(toggle.dataset.id) < 0;
      toggle.disabled = !settings.dock;
    });
  }

  function setDock(isOn) {
    if (settings.performance) return;
    settings.dock = isOn;
    syncToggles();
    syncEdges();
    send("dock:" + (isOn ? "on" : "off"));
    lastProfileJson = "";
    syncProfileTimer();
    reportProfile();
  }

  var SEGMENT_MESSAGES = { clockHours: "clock-hours", tempUnit: "temp-unit", dockSide: "dock-side" };

  function chooseSegment(button) {
    var setting = button.parentElement.dataset.setting;
    // Saved with the picture.
    if (setting === "cursorPoint") return setCursorPoint(button.dataset.id);
    settings[setting] = button.dataset.id;
    syncToggles();
    placeRows.forEach(function (row) { row.sync(); });
    send(SEGMENT_MESSAGES[setting] + ":" + button.dataset.id);
  }

  // Click handlers, keyed by the class of the clicked control.
  var MENU_ACTIONS = {
    "nb-tab": function (button) { showTab(button.dataset.id); },
    "nb-win-close": function () { menuPopover.close(); },
    "nb-me": function () {
      if (isProfileCardOpen()) closeProfileCard();
      else openProfileCard();
    },
    "nb-card-close": closeProfileCard,
    "nb-glass-reset": function () {
      clearTimeout(glassSettleTimer);
      showGlassLook(GLASS_DEFAULTS);
      saveGlassLook(GLASS_DEFAULTS.slice());
    },
    "nb-wall-choose": function () { inMenu(".nb-wall-file").click(); },
    "nb-home-choose": function () { inMenu(".nb-home-file").click(); },
    "nb-cursor-choose": function () { inMenu(".nb-cursor-file").click(); },
    "nb-cursor-remove": function () {
      startPictureLoad("cursor");
      showStatus(".nb-cursor-status", "");
      setCursorPicture("");
      inMenu(".nb-cursor-choose").focus();
    },
    "nb-home-remove": function () {
      startPictureLoad("home");
      setHomePicture("");
    },
    "nb-wall-remove": function () {
      startPictureLoad("wall");
      send("background-clear");
    },
    "nb-opt": function (button) {
      isPreviewingTheme = false;
      applyTheme(themeById(button.dataset.id), true);
      syncColorPickers();
      clearThemeNotes();
    },
    "nb-save": saveCustomTheme,
    "nb-match": matchPicture,
    "nb-code-copy": function (button) { copyText(themeCode(), button, "Copy theme code"); },
    "nb-invite": function (button) {
      copyToClipboard(INVITE_URL, button, function (didCopy) {
        showStatus(".nb-invite-status", didCopy
          ? "The invite link was copied to your clipboard."
          : "The invite could not be copied. It is " + INVITE_URL, !didCopy);
      });
    },
    "nb-seg-opt": chooseSegment,
    "nb-new-window": function () { send("window:new"); },
    "nb-pin-set": function () { send("lock:set"); },
    "nb-pin-change": function () { send("lock:change"); },
    "nb-pin-remove": function () { send("lock:remove"); },
    "nb-zoom-reset": function () { setZoom(100); },
    "nb-check": function () {
      showUpdateStatus({ state: "checking" });
      send("update:check");
    },
    "nb-font": function (button) {
      applyFont(findById(FONTS, button.dataset.id));
      send("font:" + settings.fontId);
    },
    "nb-cursor-opt": function (button) {
      applyCursor(findById(cursors(), button.dataset.id));
      send("cursor:" + settings.cursorId);
    },
    "nb-home-sw": function (button) {
      applyHomeColor(button.dataset.id);
      send("home:" + settings.homeId);
    },
    // Nebula asks about these in a page of its own, which covers this one.
    "nb-restart": function () { send("setup:restart"); },
    "nb-export": function () {
      showDataStatus("");
      send("export");
    },
    "nb-import": function () {
      showDataStatus("");
      send("import");
    },
    "nb-wipe": function () { send("wipe:all"); }
  };

  // ---------------------------------------------------------------- weather and clock places

  var placeRows = [];
  var searchSequence = 0;
  var pendingSearch = null;

  function placeDetail(place) {
    return [place.region, place.country].filter(function (part, index, parts) {
      return part && part !== place.name && parts.indexOf(part) === index;
    }).join(", ");
  }

  function timeIn(timezone) {
    try {
      // Written as the dock's clock writes it.
      var format = { hour: settings.clockHours === "24" ? "2-digit" : "numeric", minute: "2-digit", timeZone: timezone };
      if (settings.clockHours !== "auto") {
        format.hourCycle = settings.clockHours === "12" ? "h12" : "h23";
        return new Date().toLocaleTimeString([], format);
      }
      var region = settings.region || {};
      format.hour = region.hour || "numeric";
      format.hourCycle = region.hourCycle;
      var locale = [];
      try {
        if (region.locale) locale = Intl.getCanonicalLocales(region.locale);
      } catch (error) { /* an old name only Windows knows */ }
      return new Date().toLocaleTimeString(locale, format);
    } catch (error) {
      return "";
    }
  }

  // A row showing the current place, which opens into a search box and its results.
  function createPlaceRow(options) {
    var row = createElement("div", "nb-place");
    row.innerHTML =
      '<button class="nb-place-head" type="button" aria-expanded="false"><span class="nb-place-icon">' + options.icon + "</span>" +
      '<span class="nb-place-text"><span class="nb-place-label"></span><span class="nb-place-value"></span></span>' +
      '<span class="nb-place-chevron">' + ICONS.chevron + "</span></button>" +
      '<div class="nb-place-body" inert><div class="nb-place-inner"><label class="nb-place-search">' + ICONS.search +
      '<input type="text" maxlength="80" placeholder="Search for a city" aria-label="Search for a city" spellcheck="false" autocomplete="off"></label>' +
      '<p class="nb-place-status" role="status"></p><div class="nb-place-list" role="group" aria-label="Places"></div></div></div>';
    var head = row.querySelector(".nb-place-head");
    var body = row.querySelector(".nb-place-body");
    var input = row.querySelector("input");
    var list = row.querySelector(".nb-place-list");
    var statusText = row.querySelector(".nb-place-status");
    var value = row.querySelector(".nb-place-value");
    var timer = 0;
    // Whether the list answers what is typed now, rather than an earlier query.
    var isListCurrent = false;
    // Old results stay up while a new search runs, so the list does not flicker.
    var hasResults = false;
    row.querySelector(".nb-place-label").textContent = options.label;

    function isChosen(place) {
      var chosen = settings[options.setting];
      if (!place || !chosen) return !place && !chosen;
      return place.latitude === chosen.latitude && place.longitude === chosen.longitude;
    }

    function addOption(place, name, detail, note) {
      var option = createElement("button", "nb-place-opt" + (isChosen(place) ? " active" : ""));
      option.type = "button";
      if (isChosen(place)) option.setAttribute("aria-current", "true");
      var text = createElement("span", "nb-place-text");
      text.appendChild(createElement("span", "nb-place-name", name));
      if (detail) text.appendChild(createElement("span", "nb-place-detail", detail));
      option.appendChild(text);
      if (note) option.appendChild(createElement("span", "nb-place-note", note));
      var tick = createElement("span", "nb-place-tick", "✓");
      tick.setAttribute("aria-hidden", "true");
      option.appendChild(tick);
      option.addEventListener("click", function () {
        settings[options.setting] = place;
        send(options.message + ":" + (place ? JSON.stringify(place) : "auto"));
        api.sync();
        api.setOpen(false);
        head.focus();
      });
      list.appendChild(option);
    }

    function addPlace(place) {
      addOption(place, place.name, placeDetail(place), options.showsTime ? timeIn(place.timezone) : "");
    }

    function showDefaults() {
      hasResults = false;
      // Enter picks from search results only, never the default at the top.
      isListCurrent = false;
      say("");
      list.textContent = "";
      addOption(null, options.automatic, options.automaticDetail, "");
      if (settings[options.setting]) addPlace(settings[options.setting]);
    }

    // The list shows by itself how much was found, so that is only read out.
    function say(text, isUnseen) {
      statusText.textContent = text;
      statusText.classList.toggle("nb-unseen", !!isUnseen);
    }

    function showMessage(text) {
      hasResults = false;
      list.textContent = "";
      say(text);
    }

    function search() {
      var query = input.value.trim();
      var id = ++searchSequence;
      pendingSearch = {
        id: id,
        show: function (reply) {
          if (reply.error) return showMessage(reply.error);
          if (!reply.places.length) return showMessage("No places found for “" + query + "”.");
          list.textContent = "";
          reply.places.forEach(addPlace);
          say(reply.places.length + (reply.places.length === 1 ? " place found" : " places found"), true);
          hasResults = true;
          isListCurrent = true;
        }
      };
      send("place-search:" + JSON.stringify({ id: id, query: query }));
    }

    var api = {
      element: row,
      sync: function () {
        var place = settings[options.setting];
        value.textContent = place ? [place.name, place.country].filter(Boolean).join(", ") : options.automatic;
        if (!input.value.trim()) showDefaults();
      },
      setOpen: function (isOpen) {
        row.classList.toggle("open", isOpen);
        head.setAttribute("aria-expanded", String(isOpen));
        body.inert = !isOpen;
        clearTimeout(timer);
        pendingSearch = null;
        if (!isOpen) return;
        input.value = "";
        showDefaults();
        input.focus({ preventScroll: true });
      },
      onKey: function (event) {
        if (event.target === input && event.key === "Enter" && isListCurrent) list.querySelector(".nb-place-opt").click();
      }
    };

    head.addEventListener("click", function () {
      var shouldOpen = !row.classList.contains("open");
      placeRows.forEach(function (other) { if (other !== api) other.setOpen(false); });
      api.setOpen(shouldOpen);
    });
    input.addEventListener("input", function () {
      clearTimeout(timer);
      pendingSearch = null;
      isListCurrent = false;
      if (!input.value.trim()) return showDefaults();
      if (!hasResults) showMessage("Searching…");
      timer = setTimeout(search, PLACE_SEARCH_DELAY_MS);
    });
    api.sync();
    return api;
  }

  expose("__nebulaPlaces", function (reply) {
    // Answers to searches that have since changed are ignored.
    if (!pendingSearch || pendingSearch.id !== reply.id) return;
    var search = pendingSearch;
    pendingSearch = null;
    search.show(reply);
  });

  function buildPlaceRows() {
    placeRows = [
      createPlaceRow({
        setting: "weatherPlace", message: "weather-place", label: "Weather", icon: ICONS.pin,
        automatic: "Automatic", automaticDetail: "Near you. Sends your IP address to ipapi.co"
      }),
      createPlaceRow({
        setting: "clockPlace", message: "clock-place", label: "Time", icon: ICONS.clock, showsTime: true,
        automatic: "This PC", automaticDetail: "Same as the Windows clock"
      })
    ];
    placeRows.forEach(function (row) { inMenu(".nb-m-places").appendChild(row.element); });
  }

  // ---------------------------------------------------------------- export and import

  function showDataStatus(text, isError) {
    showStatus(".nb-backup-status", text, isError);
  }

  expose("__nebulaData", function (status) {
    if (!menuPanel) return;
    // The file dialog may have closed the menu; bring it back for the answer.
    if (status.error || status.done) {
      menuPopover.open();
      showTab("data");
    }
    showDataStatus(status.error || status.done || "", !!status.error);
    inMenu(".nb-backup-status").scrollIntoView({ block: "nearest" });
  });

  function buildMenu(trigger) {
    menuPanel = createElement("div");
    menuPanel.id = "nb-menu";
    menuPanel.innerHTML = MENU_HTML;
    document.body.appendChild(menuPanel);

    themeList = inMenu(".nb-m-list");
    backgroundPicker = createColorField("Background", THEMES.map(function (theme) { return theme.bg; }));
    accentPicker = createColorField("Accent");
    inMenu(".nb-pick-bg").prepend(backgroundPicker);
    inMenu(".nb-pick-accent").prepend(accentPicker);
    fontPicker = inMenu(".nb-m-fonts");
    cursorPicker = inMenu(".nb-m-cursors");
    homePicker = inMenu(".nb-m-homes");
    renderThemeList();
    renderFontPicker();
    ownFontPicker = inMenu(".nb-font-own");
    renderOwnFonts();
    renderHomePicker();
    syncColorPickers();
    buildWidgetToggles();
    syncToggles();
    applyBlur();
    showTab(TABS[0].id);
    buildPlaceRows();

    menuPanel.addEventListener("click", function (event) {
      if (pendingChoice) settleChoice();
      var button = event.target.closest("button");
      if (!button) return;
      for (var i = 0; i < button.classList.length; i++) {
        var action = MENU_ACTIONS[button.classList[i]];
        if (action) return action(button);
      }
    });
    pickerPreview = createColorPreview([menuPanel, document.getElementById("nb-titlebar")], function () {
      applyTheme(pickedTheme(), false);
    });
    [backgroundPicker, accentPicker].forEach(function (picker) {
      picker.addEventListener("input", function () {
        clearThemeNotes();
        previewPickedColors();
      });
      picker.addEventListener("change", pickerPreview.finish);
    });
    inMenu(".nb-glass-toggle").addEventListener("change", function (event) {
      setGlass(event.target.checked);
    });
    wireGlassSliders();
    inMenu(".nb-wall-sides-toggle").addEventListener("change", function (event) {
      setWallSides(event.target.checked);
    });
    inMenu(".nb-home-logo-toggle").addEventListener("change", function (event) {
      applyHomeLogo(event.target.checked);
      send("home-logo:" + (settings.homeLogo ? "on" : "off"));
    });
    inMenu(".nb-throttle-toggle").addEventListener("change", function (event) {
      settings.throttle = event.target.checked;
      send("throttle:" + (settings.throttle ? "on" : "off"));
      updateSlowdown();
    });
    // Nebula saves it, then sends every setting back with the looks left out or put back in.
    inMenu(".nb-fast-toggle").addEventListener("change", function (event) {
      send("performance:" + (event.target.checked ? "on" : "off"));
    });
    inMenu(".nb-dock-toggle").addEventListener("change", function (event) { setDock(event.target.checked); });
    wireWindowSettings();
    inMenu(".nb-search-input").addEventListener("input", filterSettings);
    inMenu(".nb-code-form").addEventListener("submit", useThemeCode);

    inMenu(".nb-wall-file").addEventListener("change", function (event) {
      var file = event.target.files[0];
      // Cleared so that picking the same file again still counts as a change.
      event.target.value = "";
      if (file) useBackgroundFile(file);
    });
    ownFontPicker.addEventListener("change", function () {
      applyFont(fontById(OWN_FONT + ownFontPicker.value));
      send("font:" + settings.fontId);
    });
    inMenu(".nb-cursor-file").addEventListener("change", function (event) {
      var file = event.target.files[0];
      event.target.value = "";
      if (file) useCursorFile(file);
    });
    inMenu(".nb-home-file").addEventListener("change", function (event) {
      var file = event.target.files[0];
      event.target.value = "";
      if (file) useHomePictureFile(file);
    });
    inMenu(".nb-wall-blur").addEventListener("input", function (event) {
      settings.blur = Number(event.target.value);
      applyBlur();
    });
    inMenu(".nb-wall-blur").addEventListener("change", function () { send("background-blur:" + settings.blur); });
    // The area around the window counts as outside it.
    menuPanel.addEventListener("mousedown", function (event) {
      if (!event.target.closest(".nb-card, .nb-me")) closeProfileCard();
      if (event.target === menuPanel) menuPopover.close();
    });
    // A click on the button leaves the focus where it was, to be given back on closing.
    trigger.addEventListener("mousedown", function (event) { event.preventDefault(); });
    var focusKeeper = createFocusKeeper(menuPanel);
    menuPopover = createPopover(menuPanel, trigger, {
      onOpen: function () {
        focusKeeper.remember();
        syncMe();
        closePlaceRows();
        showDataStatus("");
        showStatus(".nb-invite-status", "");
        if (!isLoadingWall) showWallStatus("");
        clearThemeNotes();
        send("font-list");
        syncInert();
        moveTabGlow(true);
        inMenu(".nb-win").focus({ preventScroll: true });
      },
      beforeClose: function () {
        settleChoice();
        // Closing puts the saved theme back, so a colour still being tried is not applied first.
        pickerPreview.cancel();
      },
      onClose: function () {
        closeProfileCard();
        syncInert();
        revertPreview();
        closePlaceRows();
        showTab(currentTab);
        focusKeeper.restore();
      }
    });
  }

  function copyText(text, button, label) {
    copyToClipboard(text, button, function (didCopy) {
      button.textContent = didCopy ? "Copied" : "Copy failed";
      setTimeout(function () { button.textContent = label; }, 1500);
    });
  }

  function copyToClipboard(text, button, showResult) {
    function copyWithSelection() {
      var area = createElement("textarea");
      area.value = text;
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      var didCopy = false;
      try { didCopy = document.execCommand("copy"); } catch (error) { didCopy = false; }
      area.remove();
      button.focus({ preventScroll: true });
      showResult(didCopy);
    }
    if (!navigator.clipboard || !navigator.clipboard.writeText) return copyWithSelection();
    navigator.clipboard.writeText(text).then(function () { showResult(true); }, copyWithSelection);
  }

  // ---------------------------------------------------------------- accounts

  var ACCOUNTS_HTML =
    '<div class="nb-acc-head">Accounts</div>' +
    '<div class="nb-acc-list"></div>' +
    '<div class="nb-acc-add">' +
    '<button class="nb-acc-save nb-gbtn nb-primary" type="button">Add account</button>' +
    '<div class="nb-acc-error" role="alert"></div></div>';

  var showAccounts = null;
  expose("__nebulaSetAccounts", function (status) { if (showAccounts) showAccounts(status); });

  // Opens the panel to say that a login could not be filled in.
  var showLoginFailure = null;

  function buildAccounts(trigger) {
    var panel = createElement("div");
    panel.id = "nb-accounts";
    panel.tabIndex = -1;
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-label", "Accounts");
    panel.innerHTML = ACCOUNTS_HTML;
    document.body.appendChild(panel);

    var list = panel.querySelector(".nb-acc-list");
    var errorBox = panel.querySelector(".nb-acc-error");
    // Stays up while the list is filled in again.
    var loginError = "";

    // The account in use has nothing to switch to, so its row is not a button.
    function accountRow(account) {
      var row = createElement("div", "nb-acc-row");
      var label = createElement(account.isCurrent ? "div" : "button", "nb-acc-switch");
      if (!account.isCurrent) {
        label.type = "button";
        label.dataset.op = "switch";
        label.dataset.id = account.id;
      }
      label.title = (account.isCurrent ? "" : "Switch to ") + account.name + " (" + account.email + ")";
      label.appendChild(createElement("span", "nb-acc-letter", (account.name.charAt(0) || "?").toUpperCase()));
      var text = createElement("span", "nb-acc-text");
      text.appendChild(createElement("span", "nb-acc-name", account.name));
      if (account.isCurrent) {
        row.classList.add("nb-current");
        text.appendChild(createElement("span", "nb-acc-current", "Signed in"));
      }
      label.appendChild(text);
      var removeButton = createElement("button", "nb-acc-remove", "✕");
      removeButton.type = "button";
      removeButton.dataset.op = "remove";
      removeButton.dataset.id = account.id;
      removeButton.title = "Remove " + account.name;
      removeButton.setAttribute("aria-label", removeButton.title);
      row.appendChild(label);
      row.appendChild(removeButton);
      return row;
    }

    showAccounts = function (status) {
      var accounts = status.accounts || [];
      errorBox.textContent = status.error || loginError;
      list.textContent = "";
      if (!accounts.length) list.appendChild(createElement("div", "nb-acc-empty", "No saved accounts yet."));
      accounts.forEach(function (account) { list.appendChild(accountRow(account)); });
    };

    // Nebula compares the email with the saved ones, as the page does not get those whole.
    function askForList() {
      var user = currentUser(findUserStore());
      send(JSON.stringify({ op: "list", email: user && typeof user.email === "string" ? user.email : "" }));
    }

    // A click on the button leaves the focus where it was, to be given back on closing.
    trigger.addEventListener("mousedown", function (event) { event.preventDefault(); });
    var focusKeeper = createFocusKeeper(panel);
    var popover = createPopover(panel, trigger, {
      onOpen: function () {
        focusKeeper.remember();
        errorBox.textContent = "";
        askForList();
        panel.focus({ preventScroll: true });
      },
      onClose: function () {
        loginError = "";
        focusKeeper.restore();
      }
    });

    showLoginFailure = function () {
      popover.open();
      loginError = "Discord's login form did not show up, so Nebula could not sign you in. Try to switch again.";
      errorBox.textContent = loginError;
    };

    // Nebula asks for the password, and whether to go on, in a page of its own.
    panel.addEventListener("click", function (event) {
      var button = event.target.closest("button");
      if (!button) return;
      if (button.classList.contains("nb-acc-save")) return send(JSON.stringify({ op: "add" }));
      if (!button.dataset.id) return;
      var request = { op: button.dataset.op, id: button.dataset.id };
      if (request.op !== "switch") return send(JSON.stringify(request));
      popover.close();
      // Signing out clears what Vencord saved, so Nebula gets all of it first and puts it back.
      var signOut = function () { send(JSON.stringify(request)); };
      if (window.__nebulaVencordFlush) window.__nebulaVencordFlush(signOut);
      else signOut();
    });
  }

  // ---------------------------------------------------------------- message friends

  var MESSENGER_HTML =
    '<div class="nb-dm-head"><h2>Message friends</h2><p>Each friend gets it as a normal direct message.</p></div>' +
    '<div class="nb-dm-body"><textarea class="nb-dm-text" maxlength="2000" placeholder="Write your message" aria-label="Message"></textarea>' +
    '<label class="nb-dm-search">' + ICONS.search + '<input class="nb-dm-find" type="text" maxlength="60" placeholder="Find a friend" aria-label="Find a friend" spellcheck="false" autocomplete="off"></label></div>' +
    '<div class="nb-dm-bar"><span class="nb-dm-count"></span><button class="nb-dm-clear" type="button" hidden>Clear</button></div>' +
    '<p class="nb-dm-none" role="status"></p><div class="nb-dm-list" role="group" aria-label="Friends"></div>' +
    '<div class="nb-dm-foot"><div class="nb-dm-status" role="status"></div>' +
    '<button class="nb-dm-stop nb-gbtn" type="button" hidden>Stop</button>' +
    '<button class="nb-dm-send nb-gbtn nb-primary" type="button" disabled>Send</button></div>';

  // Messages go out one at a time with a rest between them, as Discord treats bursts as spam.
  var DM_REST_MS = 2000;
  // Discord holds messages back when there are too many. After this long the rest are not sent.
  var DM_WAIT_MS = 60000;

  function findMessaging() {
    return ["friends", "channels", "messages"].every(discordPart) && !!currentUser(findUserStore());
  }

  function isFriend(id) {
    return discordPart("friends").isFriend(id);
  }

  function readFriends() {
    var friendStore = discordPart("friends");
    return friendStore.getFriendIDs().map(function (id) {
      var user = findUserStore().getUser(id);
      if (!user) return null;
      var nickname = typeof friendStore.getNickname === "function" ? friendStore.getNickname(id) : "";
      return { id: id, name: nickname || user.globalName || user.username, username: user.username, avatar: avatarUrl(user) };
    }).filter(Boolean).sort(function (first, second) { return first.name.localeCompare(second.name); });
  }

  // Opens the friend's chat in the background and sends through Discord's own code.
  function sendToFriend(id, text) {
    var timer = 0;
    var tooLong = new Promise(function (resolve, reject) {
      timer = setTimeout(function () { reject({ isHeldBack: true }); }, DM_WAIT_MS);
    });
    // Started in a promise, so that it counts as failed if Discord's code throws or answers with none.
    var sending = Promise.resolve().then(function () {
      return discordPart("channels").getOrEnsurePrivateChannel(id);
    }).then(function (channelId) {
      var message = { content: text, tts: false, invalidEmojis: [], validNonShortcutEmojis: [] };
      return discordPart("messages").sendMessage(channelId, message, false, {});
    });
    return Promise.race([sending, tooLong]).finally(function () { clearTimeout(timer); });
  }

  // Whether Discord refused the sender, not just this one friend.
  function endsSending(failure) {
    var body = failure && failure.body;
    return !!failure && (failure.isHeldBack || failure.status === 401 || failure.status === 429 || !!(body && body.captcha_key));
  }

  function countFriends(count) {
    return count + (count === 1 ? " friend" : " friends");
  }

  function buildMessenger(trigger) {
    var panel = createElement("div");
    panel.id = "nb-dm";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-label", "Message friends");
    panel.innerHTML = MESSENGER_HTML;
    document.body.appendChild(panel);

    var textBox = panel.querySelector(".nb-dm-text");
    var findBox = panel.querySelector(".nb-dm-find");
    var list = panel.querySelector(".nb-dm-list");
    var noneText = panel.querySelector(".nb-dm-none");
    var statusBox = panel.querySelector(".nb-dm-status");
    var stopButton = panel.querySelector(".nb-dm-stop");
    var sendButton = panel.querySelector(".nb-dm-send");
    var countText = panel.querySelector(".nb-dm-count");
    var clearButton = panel.querySelector(".nb-dm-clear");
    var picked = new Set();
    // The messages going out now, if any.
    var run = null;
    var loadTimer = 0;

    function showStatusText(text, isError) {
      statusBox.textContent = text;
      statusBox.classList.toggle("nb-bad", !!isError);
    }

    function syncSendButton() {
      sendButton.disabled = !picked.size || !textBox.value.trim();
    }

    function sync() {
      list.querySelectorAll("input").forEach(function (box) {
        box.checked = picked.has(box.value);
        box.disabled = !!run;
      });
      syncControls();
    }

    // Everything but the list, which can be long.
    function syncControls() {
      textBox.disabled = !!run;
      stopButton.hidden = !run;
      sendButton.hidden = !!run;
      syncSendButton();
      sendButton.textContent = picked.size ? "Send to " + countFriends(picked.size) : "Send";
      countText.textContent = picked.size ? picked.size + " selected" : "Friends";
      clearButton.hidden = !picked.size || !!run;
      trigger.classList.toggle("nb-busy", !!run);
    }

    function friendRow(friend) {
      var row = createElement("label", "nb-dm-row");
      row.dataset.keys = (friend.name + " " + friend.username).toLowerCase();
      var box = createElement("input");
      box.type = "checkbox";
      box.value = friend.id;
      var picture = createElement("img");
      picture.alt = "";
      picture.loading = "lazy";
      picture.src = friend.avatar;
      var text = createElement("span", "nb-dm-name", friend.name);
      text.appendChild(createElement("small", "", "@" + friend.username));
      [picture, text, box].forEach(function (part) { row.appendChild(part); });
      return row;
    }

    function filterFriends() {
      var wanted = findBox.value.trim().toLowerCase();
      var rows = Array.from(list.querySelectorAll(".nb-dm-row"));
      rows.forEach(function (row) { row.hidden = row.dataset.keys.indexOf(wanted) < 0; });
      var hasMatch = rows.some(function (row) { return !row.hidden; });
      noneText.textContent = rows.length && !hasMatch ? "No friend by that name." : "";
    }

    function showFriends() {
      clearTimeout(loadTimer);
      list.textContent = noneText.textContent = "";
      var friends = findMessaging() ? readFriends() : null;
      // Opened before Discord was ready, so look again until it is.
      if (!friends && popover.isOpen()) loadTimer = setTimeout(showFriends, 1000);
      if (!friends || !friends.length) {
        list.appendChild(createElement("div", "nb-acc-empty", friends ? "No friends to message yet." : "Discord is still loading, or you are signed out."));
        return sync();
      }
      if (!run) picked.forEach(function (id) { if (!isFriend(id)) picked.delete(id); });
      friends.forEach(function (friend) { list.appendChild(friendRow(friend)); });
      filterFriends();
      sync();
    }

    function finish(message, isError) {
      run = null;
      if (!picked.size) textBox.value = "";
      trigger.classList.toggle("nb-attention", !popover.isOpen());
      showStatusText(message, isError);
      sync();
    }

    // Whoever got the message is unticked, so sending again only reaches the rest.
    function sendNext() {
      var current = run;
      var user = currentUser(findUserStore());
      if (!user || user.id !== current.userId) return finish("Stopped, because the account changed.", true);
      if (current.isStopped) return finish("Stopped. Sent to " + countFriends(current.sent) + ".");
      if (!current.queue.length) {
        if (!current.failed) return finish("Sent to " + countFriends(current.sent) + ".");
        return finish("Sent to " + countFriends(current.sent) + "." + (picked.size ? " It did not reach the ones still ticked." : "") +
          (current.unfriended ? " Left out " + current.unfriended + " no longer on your friends list." : ""), true);
      }
      var id = current.queue.shift();
      showStatusText("Sending " + (current.sent + current.failed + 1) + " of " + current.total + "…");
      if (!isFriend(id)) {
        picked.delete(id);
        current.failed++;
        current.unfriended++;
        return sendNext();
      }
      sendToFriend(id, current.text).then(function (response) {
        if (response && response.ok === false) throw response;
        current.sent++;
        picked.delete(id);
        sync();
      }).catch(function (failure) {
        current.failed++;
        // It may still arrive, so it is not offered again.
        if (failure && failure.isHeldBack) picked.delete(id);
        current.isRefused = endsSending(failure);
      }).then(function () {
        if (current.isRefused) return finish("Discord is holding messages back, so Nebula stopped after " + countFriends(current.sent) + ". Check your chats, then try again later.", true);
        if (!current.queue.length || current.isStopped) return sendNext();
        current.timer = setTimeout(function () {
          current.timer = 0;
          sendNext();
        }, DM_REST_MS);
      });
    }

    function startSending() {
      var text = textBox.value.trim();
      if (run || !text || !picked.size || !findMessaging()) return;
      run = { text: text, queue: Array.from(picked), total: picked.size, sent: 0, failed: 0, unfriended: 0, userId: currentUser(findUserStore()).id };
      sync();
      stopButton.focus({ preventScroll: true });
      sendNext();
    }

    function stopSending() {
      if (!run) return;
      run.isStopped = true;
      showStatusText("Stopping…");
      if (!run.timer) return;
      clearTimeout(run.timer);
      sendNext();
    }

    trigger.addEventListener("mousedown", function (event) { event.preventDefault(); });
    var focusKeeper = createFocusKeeper(panel);
    var popover = createPopover(panel, trigger, {
      onOpen: function () {
        focusKeeper.remember();
        trigger.classList.remove("nb-attention");
        showFriends();
        textBox.focus({ preventScroll: true });
      },
      onClose: function () {
        clearTimeout(loadTimer);
        if (!run) showStatusText("");
        focusKeeper.restore();
      }
    });

    list.addEventListener("change", function (event) {
      if (event.target.checked) picked.add(event.target.value);
      else picked.delete(event.target.value);
      syncControls();
    });
    textBox.addEventListener("input", syncSendButton);
    findBox.addEventListener("input", filterFriends);
    clearButton.addEventListener("click", function () {
      picked.clear();
      sync();
      findBox.focus({ preventScroll: true });
    });
    sendButton.addEventListener("click", startSending);
    stopButton.addEventListener("click", stopSending);
  }

  // Sets a value the way typing would, so Discord's form notices it.
  function setInputValue(input, value) {
    var setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  // Waits for Discord's login form, which takes a while on a slow connection.
  function fillLogin(credentials) {
    var fillTimer = 0;
    var observer = new MutationObserver(fillSoon);
    var giveUpTimer = setTimeout(function () {
      stop();
      if (isLoginPage() && showLoginFailure) showLoginFailure();
    }, LOGIN_WAIT_MS);

    function stop() {
      observer.disconnect();
      clearTimeout(fillTimer);
      clearTimeout(giveUpTimer);
    }

    function findOutsideNebula(selector) {
      return Array.from(document.querySelectorAll(selector)).filter(function (input) {
        return !input.closest("#nb-accounts, #nb-menu");
      })[0];
    }

    // The form comes in many small steps, and is left a moment to finish.
    function fillSoon() {
      if (!fillTimer) fillTimer = setTimeout(fill, 250);
    }

    function fill() {
      fillTimer = 0;
      // The page to create an account has the same fields.
      if (!isLoginPage()) return;
      var email = findOutsideNebula('input[name="email"]') || findOutsideNebula('input[type="email"]');
      var password = findOutsideNebula('input[name="password"]') || findOutsideNebula('input[type="password"]');
      if (!email || !password) return;
      stop();
      setInputValue(email, credentials.email);
      setInputValue(password, credentials.password);
      // Without a form of its own, any button found could belong to something else.
      var submit = password.form && password.form.querySelector('button[type="submit"]');
      if (submit) setTimeout(function () { submit.click(); }, 150);
    }

    observer.observe(document.documentElement, { childList: true, subtree: true });
    fillSoon();
  }
  expose("__nebulaFill", fillLogin);

  // ---------------------------------------------------------------- updates

  // The newest version found, whose notes the prompt may lack.
  var foundUpdate = null;

  function plainVersion(version) {
    return String(version || "").replace(/^v/, "");
  }

  function showUpdateStatus(status) {
    var isFound = status.state === "found";
    if (isFound) foundUpdate = status;
    inMenu(".nb-check").disabled = status.state === "checking";
    showStatus(".nb-update-status", {
      checking: "Checking for updates…",
      none: "You have the newest version.",
      found: "Nebula " + plainVersion(status.version) + " is available.",
      error: status.error || "The check did not work. Try again later."
    }[status.state] || "", status.state === "error");
    var notes = inMenu(".nb-update-notes");
    notes.textContent = (isFound && status.notes) || "";
    notes.hidden = !notes.textContent;
  }

  expose("__nebulaUpdateStatus", onceBuilt(showUpdateStatus));

  // ---------------------------------------------------------------- update prompt

  var updatePrompt = null;

  function buildUpdatePrompt() {
    var panel = createElement("div");
    panel.id = "nb-update";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "true");
    panel.setAttribute("aria-labelledby", "nb-u-title");
    panel.setAttribute("aria-describedby", "nb-u-sub");
    panel.innerHTML =
      '<div class="nb-u-card" tabindex="-1"><div class="nb-u-badge">' + ICONS.download + "</div>" +
      '<div class="nb-u-title" id="nb-u-title">Update available</div>' +
      '<div class="nb-u-sub" id="nb-u-sub" role="status"></div>' +
      '<div class="nb-u-error" role="alert" hidden></div>' +
      '<div class="nb-notes nb-u-notes" role="region" aria-label="Release notes" tabindex="0" hidden></div>' +
      '<div class="nb-u-bar" role="progressbar" aria-label="Download" aria-valuemin="0" aria-valuemax="100"><i></i></div>' +
      '<div class="nb-u-percent" aria-hidden="true"></div>' +
      '<div class="nb-u-row">' +
      '<button class="nb-u-later nb-gbtn" type="button">Later</button>' +
      '<button class="nb-u-now nb-gbtn nb-primary" type="button">Update now</button></div></div>';
    document.body.appendChild(panel);

    var message = panel.querySelector(".nb-u-sub");
    var errorBox = panel.querySelector(".nb-u-error");
    var updateButton = panel.querySelector(".nb-u-now");
    var laterButton = panel.querySelector(".nb-u-later");
    var card = panel.querySelector(".nb-u-card");
    var notesBox = panel.querySelector(".nb-u-notes");
    var bar = panel.querySelector(".nb-u-bar");
    var percentText = panel.querySelector(".nb-u-percent");
    var focusKeeper = createFocusKeeper(panel);
    var isTest = false;
    var testTimer = 0;

    function isOpen() {
      return panel.classList.contains("open");
    }

    function open() {
      if (!isOpen()) {
        focusKeeper.remember();
        panel.classList.add("open");
        syncInert();
      }
      // The card rather than a button, so a key meant for the chat cannot answer the prompt.
      card.focus({ preventScroll: true });
    }

    function close() {
      panel.classList.remove("open");
      syncInert();
      focusKeeper.restore();
    }

    function setBusy(isBusy) {
      panel.classList.toggle("busy", isBusy);
      updateButton.disabled = isBusy;
      // A download can take long, so the prompt can always be put away.
      laterButton.textContent = isBusy ? "Hide" : "Later";
    }

    // Until the first figure arrives, the bar only shows that something is happening.
    function setProgress(percent) {
      var isKnown = percent !== null;
      percent = Math.min(100, Math.max(0, Math.round(percent || 0)));
      bar.classList.toggle("nb-known", isKnown);
      bar.style.setProperty("--done", percent + "%");
      if (isKnown) bar.setAttribute("aria-valuenow", percent);
      else bar.removeAttribute("aria-valuenow");
      percentText.textContent = isKnown ? percent + "%" : "";
    }

    function show(text, errorText, buttonLabel) {
      clearTimeout(testTimer);
      setBusy(false);
      setProgress(null);
      message.textContent = text;
      errorBox.textContent = errorText;
      errorBox.hidden = !errorText;
      updateButton.textContent = buttonLabel;
      open();
    }

    function postpone() {
      close();
      // A test prompt has no real update behind it, so nothing is sent.
      if (!isTest) send("update:no");
    }

    // Hiding leaves the download running.
    function dismiss() {
      if (panel.classList.contains("busy")) close();
      else postpone();
    }

    laterButton.addEventListener("click", dismiss);
    updateButton.addEventListener("click", function () {
      setBusy(true);
      // A disabled button loses the focus.
      card.focus({ preventScroll: true });
      errorBox.hidden = true;
      if (isTest) {
        message.textContent = "Test only. Nothing was downloaded.";
        testTimer = setTimeout(close, 1200);
        return;
      }
      message.textContent = "Downloading the new version. Nebula restarts when it is ready.";
      send("update:yes");
    });

    return {
      isOpen: isOpen,
      onKey: function (event) {
        if (event.key === "Tab") return keepTabInside(event, panel);
        if (event.key !== "Escape") return;
        event.preventDefault();
        if (!event.repeat) dismiss();
      },
      offer: function (info) {
        isTest = !!info.test;
        var isKnown = foundUpdate && plainVersion(foundUpdate.version) === plainVersion(info.version);
        notesBox.textContent = info.notes || (isKnown && foundUpdate.notes) || "";
        notesBox.hidden = !notesBox.textContent;
        if (!isTest) showUpdateStatus({ state: "found", version: info.version, notes: notesBox.textContent });
        show("Nebula " + plainVersion(info.version) + " is ready. You have " + info.current + ". Update now, or later.", "", "Update now");
      },
      progress: function (percent) {
        if (panel.classList.contains("busy")) setProgress(percent);
      },
      fail: function (errorText) {
        show("The update did not install. You can try again later.", errorText, "Try again");
      }
    };
  }

  function getUpdatePrompt() {
    if (!updatePrompt) updatePrompt = buildUpdatePrompt();
    return updatePrompt;
  }

  expose("__nebulaUpdate", onceBuilt(function (info) { getUpdatePrompt().offer(info); }));
  expose("__nebulaUpdateProgress", onceBuilt(function (percent) { getUpdatePrompt().progress(percent); }));
  expose("__nebulaUpdateError", onceBuilt(function (errorText) { getUpdatePrompt().fail(errorText); }));

  // ---------------------------------------------------------------- title bar

  function titlebarButton(className, action, label, icon, opensDialog) {
    return '<button type="button" class="' + className + '" data-act="' + action + '" title="' + label +
      '" aria-label="' + label + '"' + (opensDialog ? ' aria-haspopup="dialog"' : "") + ">" + icon + "</button>";
  }

  var maximizeButton = null;

  expose("__nebulaMaximized", function (isNowMaximized) {
    if (!maximizeButton) return;
    isMaximized = isNowMaximized;
    syncEdges();
    maximizeButton.innerHTML = isMaximized ? ICONS.restore : ICONS.maximize;
    maximizeButton.title = isMaximized ? "Restore" : "Maximize";
    maximizeButton.setAttribute("aria-label", maximizeButton.title);
  });

  function buildTitlebar() {
    var bar = createElement("div");
    bar.id = "nb-titlebar";
    bar.innerHTML =
      titlebarButton("nb-settings", "settings", "Nebula settings", ICONS.settings, true) +
      '<div class="nb-brand"><span class="nb-dot"></span>Nebula</div><div class="nb-spacer"></div>' +
      // Only the client that F12 opened can close itself.
      (window.__nebulaIsSplit ? titlebarButton("nb-unsplit", "unsplit", "Close split", ICONS.close) : "") +
      titlebarButton("nb-lock", "lock", "Lock Nebula", ICONS.lock) +
      titlebarButton("nb-message", "message", "Message friends", ICONS.message, true) +
      titlebarButton("nb-account", "accounts", "Accounts", '<span class="nb-avatar">' + ICONS.user + "</span>", true) +
      '<span class="nb-sep"></span>' +
      titlebarButton("nb-wc", "minimize", "Minimize", ICONS.minimize) +
      titlebarButton("nb-wc", "maximize", "Maximize", ICONS.maximize) +
      titlebarButton("nb-wc nb-close", "close", "Close", ICONS.close);
    document.body.appendChild(bar);

    maximizeButton = bar.querySelector('[data-act="maximize"]');

    bar.addEventListener("mousedown", function (event) {
      if (event.button !== 0 || event.target.closest("button")) return;
      moveWindow(event);
    });
    bar.querySelectorAll(".nb-wc, .nb-unsplit, .nb-lock").forEach(function (button) {
      button.addEventListener("click", function () { send(button.dataset.act); });
    });
    return bar;
  }

  // ---------------------------------------------------------------- startup

  // The theme settings as text, to tell whether they changed.
  function savedTheme() {
    var colors = settings.customColors;
    return settings.themeId + (colors ? " " + colors.bg + " " + colors.accent : "");
  }

  // Re-applies everything when Nebula reports settings changed elsewhere.
  expose("__nebulaApply", function (prefs) {
    if (!menuPanel) return;
    var wasFast = settings.performance;
    var themeBefore = savedTheme();
    settings = readSettings(prefs);
    var isSameTheme = savedTheme() === themeBefore;
    // Colours being tried here stay when something else changed.
    var keepsPreview = isPreviewingTheme && isSameTheme;
    if (!keepsPreview) {
      isPreviewingTheme = false;
      currentTheme = themeById(settings.themeId);
    }
    markRoot();
    if (settings.performance !== wasFast) announceMotion();
    noteInput();
    applyCursor(findById(cursors(), settings.cursorId));
    applyFont(fontById(settings.fontId));
    applyHomeColor(settings.homeId);
    applyHomeLogo(settings.homeLogo);
    applyHomePicture(settings.homePicture);
    applyBlur();
    applyGlassLook();
    // Discord's own colours were not followed under full performance.
    if (settings.performance !== wasFast) retheme(true);
    if (keepsPreview) {
      lastPaletteJson = "";
      retheme(false);
    } else {
      applyTheme(currentTheme, false);
    }
    if (!isSameTheme) {
      renderThemeList();
      syncColorPickers();
    }
    syncToggles();
    placeRows.forEach(function (row) { row.sync(); });
    syncProfileTimer();
    syncEdges();
    updateSlowdown();
  });

  function addStyle(id, css) {
    var style = createElement("style");
    style.id = id;
    style.textContent = css;
    document.head.appendChild(style);
    return style;
  }

  function followPointerOnGlassButtons() {
    document.addEventListener("pointermove", function (event) {
      if (settings.performance) return;
      var button = event.target.closest && event.target.closest(".nb-gbtn, #nb-titlebar button");
      if (!button) return;
      var box = button.getBoundingClientRect();
      button.style.setProperty("--mx", (event.clientX - box.left) + "px");
      button.style.setProperty("--my", (event.clientY - box.top) + "px");
    }, { passive: true });
  }

  // Discord rewrites the root element and the head as it runs, so keep Nebula's changes in place.
  function watchDiscordStyles() {
    var lastClassName = rootElement.className;
    new MutationObserver(function () {
      if (rootElement.className === lastClassName) return;
      markRoot();
      lastClassName = rootElement.className;
      queueRescan();
    }).observe(rootElement, { attributes: true, attributeFilter: ["class"] });

    styleObserver = new MutationObserver(function () { retheme(false); });
    styleObserver.observe(rootElement, { attributes: true, attributeFilter: ["style"] });

    new MutationObserver(function (records) {
      var addedStylesheet = records.some(function (record) {
        return Array.prototype.some.call(record.addedNodes, function (node) {
          return node.nodeName === "STYLE" || node.nodeName === "LINK";
        });
      });
      if (addedStylesheet) queueRescan();
    }).observe(document.head, { childList: true });

    // Vencord keeps its styles, themes and the user's own CSS in an element beside the head, and
    // changes the text of the ones that are there.
    var vencordObserver = new MutationObserver(queueRescan);
    var isVencordWatched = false;
    function watchVencordStyles() {
      var container = rootElement.querySelector(":scope > vencord-root");
      if (!container || isVencordWatched) return;
      isVencordWatched = true;
      vencordObserver.observe(container, { childList: true, subtree: true, characterData: true });
      queueRescan();
    }
    new MutationObserver(watchVencordStyles).observe(rootElement, { childList: true });
    watchVencordStyles();

    // A linked stylesheet, or one that imports others, only has its colours once it has loaded.
    rootElement.addEventListener("load", function (event) {
      var sheet = event.target.sheet;
      if (!sheet || /^nb-/.test(event.target.id)) return;
      if (event.target.nodeName === "LINK" || (event.target.nodeName === "STYLE" && describeImports(sheet.cssRules))) queueRescan();
    }, true);
  }

  function build() {
    rootElement = document.documentElement;
    // Theme rules come last so they win over the default colours.
    addStyle("nb-chrome-css", chromeCss + "\n" + THEMES.concat(PERFORMANCE_THEME).map(themeRule).join("\n"));
    // It is on the page now, so its text is not kept a second time.
    chromeCss = "";
    customThemeStyle = addStyle("nb-custom-css", currentTheme.id === "custom" ? themeRule(currentTheme) : "");
    nestedThemeStyle = addStyle("nb-nested-css", "");
    cursorStyle = addStyle("nb-cursor-css", "");
    fontStyle = addStyle("nb-font-css", "");
    glassStyle = addStyle("nb-glass-css", "");
    homePictureStyle = addStyle("nb-home-css", "");
    applyGlassLook();
    rootElement.setAttribute("data-nb-theme", currentTheme.id);
    markRoot();

    buildAmbientLayer();
    buildWall();
    var titlebar = buildTitlebar();
    buildEdges(titlebar);
    buildMenu(titlebar.querySelector(".nb-settings"));
    buildAccounts(titlebar.querySelector(".nb-account"));
    buildMessenger(titlebar.querySelector(".nb-message"));
    wireCursorDrag();
    applyCursor(findById(cursors(), settings.cursorId));
    applyFont(fontById(settings.fontId));
    applyHomeColor(settings.homeId);
    applyHomeLogo(settings.homeLogo);
    applyHomePicture(settings.homePicture);
    wirePopoverDismissal();
    followPointerOnGlassButtons();
    watchInput();
    window.addEventListener("resize", function () { if (menuPopover.isOpen()) moveTabGlow(true); });

    retheme(true);
    watchDiscordStyles();
    send("background-get");
    syncProfileTimer();
    if (isLoginPage()) send(JSON.stringify({ op: "login-page" }));

    function reportReady() {
      retheme(true);
      send("app:ready");
    }
    if (document.readyState === "complete") reportReady();
    else window.addEventListener("load", reportReady, { once: true });

    document.addEventListener("visibilitychange", updateSlowdown);
    document.addEventListener("fullscreenchange", reportFullscreen);
    window.addEventListener("focus", function (event) {
      if (event.target === window) send("focus");
    });
    if (document.hasFocus()) send("focus");

    isBuilt = true;
    waitingCalls.splice(0).forEach(function (call) { call(); });

    // Extension point for the dev menu. No other script is handed these functions.
    if (!hasDevMenu) return;
    document.dispatchEvent(new CustomEvent("nebula:ready", {
      detail: { titlebar: titlebar, createPopover: createPopover, createColorPreview: createColorPreview, createColorField: createColorField, copyText: copyText }
    }));
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", build, { once: true });
  else build();
})();
