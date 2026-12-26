// Nebula's in-page UI: title bar, settings and account menus, theming, cursor,
// update prompt, background picture, and the profile and user lookup for the right dock.
// Nebula defines `window.__nebulaPrefs` and `window.__nebulaStyle` before this runs.
(function () {
  "use strict";

  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.top !== window || window.__nebulaChrome) return;
  window.__nebulaChrome = true;
  // Discord removes `localStorage` from the page later on.
  var storage = null;
  try { storage = window.localStorage; } catch (error) { storage = null; }

  // ---------------------------------------------------------------- constants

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

  var CURSORS = [
    { id: "system", name: "System", shape: '<path d="M9 4v18l4.6-4.4 3 6.4 2.6-1.2-3-6.3H22z" fill="currentColor" stroke-width="1"/>' },
    { id: "cross", name: "Cross", shape: '<path d="M16 3v9.5M16 19.5V29M3 16h9.5M19.5 16H29"/>' },
    { id: "dot", name: "Dot", shape: '<circle cx="16" cy="16" r="3.2" fill="currentColor" stroke="none"/>' },
    { id: "ring", name: "Ring", shape: '<circle cx="16" cy="16" r="9"/>' },
    { id: "corners", name: "Corners", shape: '<path d="M5 12V5h7M20 5h7v7M27 20v7h-7M12 27H5v-7"/>' }
  ];

  var HOME_COLORS = [
    { id: "default", name: "Discord logo" },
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
    minimize: '<svg viewBox="0 0 10 10"><path d="M1 5.5h8"/></svg>',
    maximize: '<svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7"/></svg>',
    restore: '<svg viewBox="0 0 10 10"><path d="M3.5 1.5h5v5"/><path d="M1.5 3.5h5v5h-5z"/></svg>',
    close: '<svg viewBox="0 0 10 10"><path d="M1.5 1.5l7 7M8.5 1.5l-7 7"/></svg>',
    user: '<svg viewBox="0 0 16 16"><circle cx="8" cy="5.5" r="2.8"/><path d="M2.8 14c.6-2.6 2.6-4 5.2-4s4.6 1.4 5.2 4"/></svg>',
    gear: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="2.3"/><path d="M8 1.6v2.1M8 12.3v2.1M1.6 8h2.1M12.3 8h2.1M3.4 3.4l1.5 1.5M11.1 11.1l1.5 1.5M3.4 12.6l1.5-1.5M11.1 4.9l1.5-1.5"/></svg>',
    pin: '<svg viewBox="0 0 16 16"><path d="M8 14.2S3.2 10 3.2 6.6a4.8 4.8 0 0 1 9.6 0C12.8 10 8 14.2 8 14.2z"/><circle cx="8" cy="6.6" r="1.7"/></svg>',
    clock: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.8"/><path d="M8 4.8V8l2.2 1.5"/></svg>',
    search: '<svg viewBox="0 0 16 16"><circle cx="7" cy="7" r="4.2"/><path d="M10.2 10.2 13.4 13.4"/></svg>',
    chevron: '<svg viewBox="0 0 16 16"><path d="M4.5 6.2 8 9.7l3.5-3.5"/></svg>',
    theme: '<svg viewBox="0 0 16 16"><path d="M8 2.2a5.8 5.8 0 1 0 0 11.6c1 0 1.4-.7 1.1-1.5-.4-1.1.3-2 1.4-2h1.2c1.3 0 2.1-.9 2.1-2.2C13.8 4.7 11.2 2.2 8 2.2z"/><path d="M5.2 7.5h.01M7.3 5.1h.01M10.3 5.6h.01"/></svg>',
    look: '<svg viewBox="0 0 16 16"><rect x="2.2" y="3" width="11.6" height="10" rx="2"/><path d="m2.6 11.2 3-3 2.6 2.6 2-2 3.2 3"/><circle cx="10.6" cy="6" r=".9"/></svg>',
    widgets: '<svg viewBox="0 0 16 16"><rect x="2.4" y="2.4" width="4.6" height="4.6" rx="1.2"/><rect x="9" y="2.4" width="4.6" height="4.6" rx="1.2"/><rect x="2.4" y="9" width="4.6" height="4.6" rx="1.2"/><rect x="9" y="9" width="4.6" height="4.6" rx="1.2"/></svg>',
    power: '<svg viewBox="0 0 16 16"><path d="M8.8 1.8 3.6 9h3.8l-.6 5.2L12.4 7H8.4z"/></svg>',
    data: '<svg viewBox="0 0 16 16"><ellipse cx="8" cy="4" rx="5" ry="1.9"/><path d="M3 4v8c0 1.05 2.24 1.9 5 1.9s5-.85 5-1.9V4M3 8c0 1.05 2.24 1.9 5 1.9S13 9.05 13 8"/></svg>',
    download: '<svg viewBox="0 0 16 16"><path d="M8 2.5v7.6M4.9 7.1 8 10.2l3.1-3.1M3 13.5h10"/></svg>'
  };

  // Discord variables that turn slightly see-through under liquid glass.
  var GLASS_SURFACE = /^--(background|bg)-(primary|secondary|tertiary|base-)/;
  // Text and icons drawn on top of the accent colour.
  var ON_ACCENT = /^--(control-primary|button-filled-brand|badge-primary)-(text|icon)/;
  // Below this contrast the light account symbol is hard to see on the accent colour.
  var MIN_SYMBOL_CONTRAST = 3;
  var PLACE_SEARCH_DELAY_MS = 250;
  // How long a colour picker rests before the whole page takes its colour.
  var COLOR_SETTLE_MS = 250;
  var THROTTLED_FRAME_MS = 100;
  var IDLE_CHECK_MS = 1000;
  var PROFILE_POLL_MS = 3000;
  var DISCORD_EPOCH_MS = 1420070400000n;
  // Searching all of Discord's code takes a moment, so a failed search waits before the next.
  var STORE_SEARCH_WAIT_MS = 10000;
  // Larger pictures are shrunk to this. More would only cost memory.
  var MAX_BACKGROUND_SIDE = 2560;
  // How solid Discord's surfaces stay over a background picture. They stack two deep.
  var WALL_BASE_ALPHA = 0.3;
  var WALL_SURFACE_ALPHA = 0.45;
  var GLASS_ALPHA = 0.72;
  // Text is lifted as if on a surface at least this bright, as pictures shine through.
  var WALL_LUMINANCE = 0.05;

  // ---------------------------------------------------------------- state

  function readSettings(prefs) {
    return {
      themeId: prefs.theme || "nebula",
      customColors: prefs.custom || null,
      throttle: prefs.throttle !== false,
      cursorId: prefs.cursor || "system",
      glass: prefs.glass === true,
      homeId: prefs.home || "default",
      dock: prefs.dock === true,
      hiddenWidgets: prefs.hiddenWidgets || [],
      blur: prefs.blur || 0,
      weatherPlace: prefs.weatherPlace || null,
      clockPlace: prefs.clockPlace || null
    };
  }

  var settings = readSettings(window.__nebulaPrefs || {});
  var currentTheme = themeById(settings.themeId);
  var isPreviewingTheme = false;
  var rootElement = null;

  // ---------------------------------------------------------------- helpers

  function send(message) {
    if (window.ipc) window.ipc.postMessage(message);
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
    container.querySelectorAll(selector).forEach(function (button) {
      var isSelected = button.dataset.id === selectedId;
      button.classList.toggle("active", isSelected);
      button.setAttribute("aria-checked", String(isSelected));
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
  }

  window.requestAnimationFrame = function (callback) {
    if (!isSlowed) return nativeRequestFrame(callback);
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

  // CSS animations never ask for frames, so they are paused and moved on by hand instead.
  var heldAnimations = new Set();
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
    heldAnimations.forEach(function (animation) {
      if (!live.has(animation) || animation.playState !== "paused" || !animation.effect) {
        heldAnimations.delete(animation);
        return;
      }
      var next = animation.currentTime + elapsed * animation.playbackRate;
      var end = animation.effect.getComputedTiming().endTime;
      if (next <= 0 || next >= end) {
        // Finishing it properly lets Discord hear that it ended.
        heldAnimations.delete(animation);
        animation.finish();
      } else {
        animation.currentTime = next;
      }
    });
    live.forEach(function (animation) {
      if (animation.playState !== "running" || animation.timeline !== document.timeline) return;
      if (!animation.effect || !animation.playbackRate || typeof animation.currentTime !== "number") return;
      animation.pause();
      heldAnimations.add(animation);
    });
    // With nothing to move on, the events below bring the quick timer back.
    setStepPace(heldAnimations.size ? THROTTLED_FRAME_MS : IDLE_CHECK_MS);
  }

  function releaseAnimations() {
    heldAnimations.forEach(function (animation) {
      if (animation.playState === "paused") animation.play();
    });
    heldAnimations.clear();
  }

  function updateSlowdown() {
    var shouldSlow = settings.throttle && (!isForeground || document.hidden);
    if (shouldSlow === isSlowed) return;
    isSlowed = shouldSlow;
    if (ambientLayer) ambientLayer.classList.toggle("nb-idle", isSlowed);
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

  window.__nebulaForeground = function (isInFront) {
    isForeground = isInFront;
    updateSlowdown();
  };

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
  var UNPARSED_SENTINEL = "#010203";

  // Any CSS colour to [red, green, blue, alpha], or null if it is not a colour.
  function readColor(value) {
    colorParser.fillStyle = UNPARSED_SENTINEL;
    colorParser.fillStyle = value;
    var normalized = colorParser.fillStyle;
    if (normalized === UNPARSED_SENTINEL) return null;
    if (normalized.charAt(0) === "#") return hexToRgb(normalized).concat(1);
    var numbers = (normalized.match(/-?[\d.]+/g) || []).map(Number);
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
    if (id === "custom" && settings.customColors) {
      return makeCustomTheme(settings.customColors.bg, settings.customColors.accent);
    }
    return findById(THEMES, id);
  }

  function themeVariables(theme) {
    return {
      "--nb-bg": theme.bg,
      "--nb-panel": theme.panel,
      "--nb-accent": theme.accent,
      "--nb-text": theme.text,
      "--nb-muted": theme.muted,
      "--nb-glow": theme.accent + "59"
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

  function setsRootVariables(rules) {
    return Array.prototype.some.call(rules, function (rule) {
      if (rule instanceof CSSStyleRule) {
        var isOnRoot = true;
        try { isOnRoot = rootElement.matches(rule.selectorText); } catch (error) { /* assume it is */ }
        if (!isOnRoot) return false;
        return (rule.cssRules && rule.cssRules.length > 0) || Array.prototype.some.call(rule.style, function (name) {
          return name === "color-scheme" || (name.indexOf("--") === 0 && name.indexOf("--nb-") !== 0);
        });
      }
      if (rule instanceof CSSKeyframesRule || rule instanceof CSSFontFaceRule) return false;
      if (rule.cssRules) return setsRootVariables(rule.cssRules);
      return true;
    });
  }

  function describeSheet(sheet, previous) {
    var rules = null;
    try { rules = sheet.cssRules; } catch (error) { /* another site's sheet cannot be read */ }
    var mark = (rules ? rules.length : -1) + "|" + sheet.disabled + "|" + sheet.media.mediaText;
    if (previous && previous.mark === mark) return previous;
    // The first sheets are covered by the first read, so they are not looked through.
    return {
      mark: mark,
      setsColors: !knownSheets || !rules || setsRootVariables(rules),
      // An import can finish loading later without the sheet itself changing.
      hasImport: !!rules && Array.prototype.some.call([0, 1, 2, 3], function (i) { return rules[i] instanceof CSSImportRule; })
    };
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
      if (entry.hasImport || (entry !== old && (entry.setsColors || (old && old.setsColors)))) change = "colors";
      else if (entry !== old && change === "same") change = "other";
    });
    before.forEach(function (entry, sheet) {
      if (!now.has(sheet) && entry.setsColors) change = "colors";
    });
    knownSheets = now;
    return change;
  }

  // Everything but the stylesheets that Discord's colours depend on. Nebula's own marks do not count.
  function pageState() {
    var parts = [window.innerWidth, window.innerHeight, window.devicePixelRatio];
    PAGE_QUERIES.forEach(function (query) { parts.push(query.matches); });
    parts.push(Array.from(rootElement.classList).filter(function (name) { return name.indexOf("nb-") !== 0; }).sort().join(" "));
    Array.from(rootElement.attributes).forEach(function (attribute) {
      if (["class", "style", "data-nb-theme"].indexOf(attribute.name) < 0) parts.push(attribute.name + "=" + attribute.value);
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
    var isDark = main < 50;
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
        return [accent[0], accent[1], interpolate(accentPoints, lightness)];
      }
    };
  }

  function surfaceAlpha(name) {
    if (hasWall) return /(lowest|tertiary)$/.test(name) ? WALL_BASE_ALPHA : WALL_SURFACE_ALPHA;
    return settings.glass ? GLASS_ALPHA : 1;
  }

  // What every variable should be, worked out once per palette, theme and look.
  var plan = { colors: null, look: "", wanted: {} };
  var settledStyle = "";

  function planColors(theme) {
    var mapping = themeMapping(theme);
    var raised = mapping.neutral(originalLightness("--background-surface-highest", 18.4));
    var surfaceLuminance = Math.max(relativeLuminance(raised[0], raised[1], raised[2]), hasWall ? WALL_LUMINANCE : 0);
    var accentLuminance = relativeLuminance.apply(null, hexToHsl(theme.accent));
    var needsDarkText = contrastRatio(accentLuminance, 1) < contrastRatio(accentLuminance, 0);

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
      if (lightness > 50) {
        while (mapped[2] < 100 && contrastRatio(relativeLuminance(mapped[0], mapped[1], mapped[2]), surfaceLuminance) < 4.5) {
          mapped[2] = Math.min(100, mapped[2] + 0.5);
        }
      }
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
    var look = [theme.bg, theme.panel, theme.accent, theme.hue, theme.tint, hasWall, settings.glass].join();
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

  // `rescan` re-reads Discord's palette, for when its stylesheets changed.
  function retheme(rescan) {
    if (rescan) refreshOriginalColors();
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
    var json = JSON.stringify({ accent: currentTheme.accent, bg: discordBackground(), glass: settings.glass });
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

  // ---------------------------------------------------------------- cursor

  var cursorElement = null;
  var cursorPicker = null;
  var isCustomCursor = false;

  // Set while Windows moves the window: the page hears nothing then, so the cursor stays put.
  var isMovingWindow = false;

  function hideCursor() {
    if (!isMovingWindow) cursorElement.classList.remove("nb-show");
  }

  function startWindowDrag() {
    isMovingWindow = true;
    send("drag");
  }

  function applyCursor(cursor) {
    settings.cursorId = cursor.id;
    isCustomCursor = cursor.id !== "system";
    document.body.classList.toggle("nb-cursor-on", isCustomCursor);
    if (isCustomCursor) cursorElement.innerHTML = '<svg viewBox="0 0 32 32">' + cursor.shape + "</svg>";
    else hideCursor();
    markSelected(cursorPicker, ".nb-cur", cursor.id);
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

  function buildCursor() {
    cursorElement = createElement("div");
    cursorElement.id = "nb-cursor";
    cursorElement.setAttribute("aria-hidden", "true");
    document.body.appendChild(cursorElement);
    document.addEventListener("mousemove", function (event) {
      if (!isCustomCursor) return;
      isMovingWindow = false;
      cursorElement.style.transform = "translate(" + event.clientX + "px," + event.clientY + "px)";
      cursorElement.classList.add("nb-show");
    }, { passive: true });
    document.documentElement.addEventListener("mouseleave", hideCursor);
    // Discord marks its own top bar as a native drag area, where Windows takes the mouse and
    // the page stops hearing it move. chrome.css turns that off while a cursor is drawn, so
    // dragging the window by that bar is done here instead.
    document.addEventListener("mousedown", function (event) {
      if (!isCustomCursor || event.button !== 0 || event.target.closest("#nb-titlebar")) return;
      if (isNativeDragArea(event.target)) startWindowDrag();
    });
    // Embedded frames show their own pointer and report no movement.
    document.addEventListener("mouseover", function (event) {
      if (event.target.tagName === "IFRAME") hideCursor();
    }, { passive: true });
  }

  function renderCursorPicker() {
    cursorPicker.textContent = "";
    CURSORS.forEach(function (cursor) {
      var button = createElement("button", "nb-cur");
      button.type = "button";
      button.setAttribute("role", "radio");
      button.dataset.id = cursor.id;
      button.title = cursor.name;
      button.innerHTML = '<svg viewBox="0 0 32 32">' + cursor.shape + "</svg>";
      button.appendChild(createElement("span", "", cursor.name));
      cursorPicker.appendChild(button);
    });
  }

  // ---------------------------------------------------------------- home button colour

  var homePicker = null;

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
      if (home.color) button.style.setProperty("--sw", home.color);
      homePicker.appendChild(button);
    });
  }

  // ---------------------------------------------------------------- liquid glass

  function setGlass(isOn) {
    settings.glass = isOn;
    rootElement.classList.toggle("nb-glass", isOn);
    send("glass:" + (isOn ? "on" : "off"));
    retheme(true);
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
    inMenu(".nb-blur").value = settings.blur;
    inMenu(".nb-blur-value").textContent = settings.blur ? settings.blur + " px" : "Off";
  }

  // A blob keeps the picture as bytes, where a data URL would stay in memory as text.
  function pictureUrl(dataUrl) {
    var parts = dataUrl.split(",");
    var binary = atob(parts[1]);
    var bytes = new Uint8Array(binary.length);
    for (var i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return URL.createObjectURL(new Blob([bytes], { type: parts[0].slice(5).split(";")[0] }));
  }

  function showWallStatus(text, isError) {
    var status = inMenu(".nb-wall-status");
    status.textContent = text;
    status.hidden = !text;
    status.classList.toggle("nb-error", !!isError);
  }

  function syncWallControls() {
    inMenu(".nb-wall-choose").textContent = hasWall ? "Change picture" : "Choose picture";
    inMenu(".nb-wall-remove").hidden = !hasWall;
    inMenu(".nb-blur-row").hidden = !hasWall;
  }

  window.__nebulaBackground = function (dataUrl) {
    if (!menuPanel) return;
    if (wallUrl) URL.revokeObjectURL(wallUrl);
    wallUrl = dataUrl ? pictureUrl(dataUrl) : "";
    hasWall = !!wallUrl;
    wallImage.style.backgroundImage = hasWall ? 'url("' + wallUrl + '")' : "";
    rootElement.classList.toggle("nb-has-wall", hasWall);
    showWallStatus("");
    syncWallControls();
    retheme(false);
  };

  window.__nebulaBackgroundError = function (text) {
    if (menuPanel) showWallStatus(text, true);
  };

  // The picture is laid out across the whole window, and each view shows its own part.
  window.__nebulaSpan = function (span) {
    if (!wallImage) return;
    wallImage.style.setProperty("--span-x", -span.x + "px");
    wallImage.style.setProperty("--span-width", span.width + "px");
  };

  function encodePicture(bitmap) {
    var scale = Math.min(1, MAX_BACKGROUND_SIDE / Math.max(bitmap.width, bitmap.height));
    var canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    canvas.getContext("2d").drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return new Promise(function (resolve, reject) {
      canvas.toBlob(function (blob) {
        canvas.width = canvas.height = 0;
        if (!blob) return reject(new Error("the picture could not be encoded"));
        var reader = new FileReader();
        reader.onload = function () { resolve(reader.result); };
        reader.onerror = reject;
        reader.readAsDataURL(blob);
      }, "image/webp", 0.88);
    });
  }

  function useBackgroundFile(file) {
    showWallStatus("Loading…");
    createImageBitmap(file).then(encodePicture).then(function (dataUrl) {
      send("background-set:" + dataUrl);
    }).catch(function () {
      showWallStatus("Nebula cannot read that file as a picture.", true);
    });
  }

  // ---------------------------------------------------------------- profile for the dock

  var userStore = null;
  var restApi = null;
  var nextStoreSearchAt = 0;
  var lastProfileJson = "";
  var profileTimer = 0;

  function hasFunctions(object, names) {
    return names.every(function (name) { return typeof object[name] === "function"; });
  }

  // Some of Discord's objects answer to every name, so one that knows this is not a match.
  function answersToAnything(object) {
    return object.nebulaNoSuchName !== undefined;
  }

  // Looks through Discord's loaded code for an object that has all of the given functions.
  function findExport(names) {
    var loaders = [];
    try {
      // Discord runs several loaders at once, and each one answers with its own modules.
      window.webpackChunkdiscord_app.push([[Symbol("nebula")], {}, function (loader) { loaders.push(loader); }]);
    } catch (error) { /* Discord's loader is not ready yet */ }
    for (var i = 0; i < loaders.length; i++) {
      for (var key in loaders[i].c) {
        try {
          var exported = loaders[i].c[key].exports;
          if (!exported || typeof exported !== "object" || exported === window) continue;
          var found = [exported].concat(Object.values(exported)).find(function (candidate) {
            return candidate && typeof candidate === "object" && hasFunctions(candidate, names) && !answersToAnything(candidate);
          });
          if (found) return found;
        } catch (error) { /* some exports throw when read */ }
      }
    }
    return null;
  }

  function findUserStore() {
    if (userStore || performance.now() < nextStoreSearchAt) return userStore;
    userStore = findExport(["getCurrentUser", "getUser"]);
    nextStoreSearchAt = performance.now() + STORE_SEARCH_WAIT_MS;
    return userStore;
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

  // The signed-in user, a "signed out" placeholder, or null while Discord loads.
  function readProfile() {
    var panel = document.querySelector('section[class*="panels_"]') || document.querySelector('[class*="panels_"]');
    var store = findUserStore();
    var user = currentUser(store);
    var profile = {
      name: user ? user.globalName || user.username || "" : "",
      username: user ? user.username || "" : "",
      id: user ? user.id : "",
      joined: "",
      avatar: "",
      status: "Signed in"
    };
    var isLoggedOut = location.pathname.indexOf("/login") === 0 || (!user && !panel && !!store);
    if (!user && isLoggedOut) {
      profile.name = "N/A";
      profile.status = "Signed out";
      return profile;
    }
    if (panel) {
      var image = panel.querySelector('img[class*="avatar"]') || panel.querySelector("img");
      profile.avatar = image ? image.src : "";
      if (!profile.name) {
        var label = panel.querySelector('[class*="nameTag"] :is(div, span)');
        profile.name = label ? label.textContent.trim() : "";
      }
      if (!profile.id) {
        var match = /avatars\/(\d{15,})\//.exec(profile.avatar);
        if (match) profile.id = match[1];
      }
    }
    if (!profile.avatar && user) profile.avatar = avatarUrl(user);
    if (!profile.name) return null;
    if (profile.id) profile.joined = accountCreatedAt(profile.id);
    return profile;
  }

  // The dock shows the first client's user, so the second one has nothing to report.
  function wantsProfile() {
    return settings.dock && !window.__nebulaIsSplit;
  }

  function reportProfile() {
    if (!wantsProfile()) return;
    var profile = readProfile();
    if (!profile) return;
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
  window.__nebulaLookup = function (id) {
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
        joined: accountCreatedAt(id)
      });
    }
    var store = findUserStore();
    var known = null;
    try { known = store && store.getUser(id); } catch (error) { /* ask Discord instead */ }
    if (known && known.username) return describe(known);
    restApi = restApi || findExport(["get", "post", "put", "patch", "del"]);
    if (!restApi) return answer({ error: "Discord is still loading. Try again in a moment." });
    restApi.get({ url: "/users/" + id }).then(function (response) {
      describe(response.body);
    }).catch(function (failure) {
      answer({ error: lookupError(failure) });
    });
  };

  function syncProfileTimer() {
    if (wantsProfile() && !profileTimer) {
      profileTimer = setInterval(reportProfile, PROFILE_POLL_MS);
    } else if (!wantsProfile() && profileTimer) {
      clearInterval(profileTimer);
      profileTimer = 0;
    }
  }

  // ---------------------------------------------------------------- popover menus

  var popovers = [];

  // A panel opened from a title bar button. Only one is open at a time.
  function createPopover(panel, trigger, hooks) {
    var popover = {
      isOpen: function () { return panel.classList.contains("open"); },
      open: function () {
        popovers.forEach(function (other) { if (other !== popover) other.close(); });
        panel.classList.add("open");
        trigger.setAttribute("aria-expanded", "true");
        if (hooks && hooks.onOpen) hooks.onOpen();
      },
      close: function () {
        if (!popover.isOpen()) return;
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
    trigger.addEventListener("click", popover.toggle);
    popovers.push(popover);
    return popover;
  }

  function wirePopoverDismissal() {
    document.addEventListener("mousedown", function (event) {
      popovers.forEach(function (popover) {
        if (!popover.contains(event.target)) popover.close();
      });
    });
    // Escape would otherwise also reach Discord, which marks the open channel as read.
    window.addEventListener("keydown", function (event) {
      if (event.key !== "Escape" || !popovers.some(function (popover) { return popover.isOpen(); })) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      popovers.forEach(function (popover) { popover.close(); });
    }, true);
  }

  // ---------------------------------------------------------------- settings menu

  var menuPanel = null;
  var menuPopover = null;
  var themeList = null;
  var pickerPreview = null;
  var backgroundPicker = null;
  var accentPicker = null;

  var TABS = [
    { id: "themes", name: "Themes", icon: ICONS.theme, html:
      '<div class="nb-m-head">Theme</div><div class="nb-m-list" role="radiogroup" aria-label="Theme"></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Make your own</div>' +
      '<div class="nb-m-custom">' +
      '<label class="nb-pick"><input class="nb-color nb-c-bg" type="color" title="Background">Background</label>' +
      '<label class="nb-pick"><input class="nb-color nb-c-accent" type="color" title="Accent">Accent</label>' +
      '<button class="nb-save nb-gbtn nb-primary" type="button">Save theme</button></div>' +
      '<p class="nb-m-hint">Pick two colours to preview them. Save keeps them.</p>' },
    { id: "look", name: "Appearance", icon: ICONS.look, html:
      '<div class="nb-m-head">Background picture</div>' +
      '<div class="nb-data-btns"><button class="nb-wall-choose nb-gbtn" type="button">Choose picture</button>' +
      '<button class="nb-wall-remove nb-gbtn" type="button" hidden>Remove</button></div>' +
      '<input class="nb-wall-file" type="file" accept="image/*" hidden>' +
      '<label class="nb-blur-row" hidden><span>Blur</span><input class="nb-blur" type="range" min="0" max="40" step="1"><span class="nb-blur-value"></span></label>' +
      '<p class="nb-wall-status nb-data-status" role="status" hidden></p>' +
      '<p class="nb-m-hint">Shown behind Discord instead of a solid colour. Animated pictures stay still.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Look</div>' +
      '<label class="nb-m-row"><span>Liquid glass</span><input class="nb-toggle nb-glass-toggle" type="checkbox" role="switch"></label>' +
      '<p class="nb-m-hint">Frosted, see-through panels in your theme colours.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Cursor</div><div class="nb-m-cursors" role="radiogroup" aria-label="Cursor"></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Discord home button</div><div class="nb-m-homes" role="radiogroup" aria-label="Discord home button"></div>' },
    { id: "widgets", name: "Widgets", icon: ICONS.widgets, html:
      '<div class="nb-m-head">Right dock</div>' +
      '<label class="nb-m-row"><span>Show the right dock</span><input class="nb-toggle nb-dock-toggle" type="checkbox" role="switch"></label>' +
      '<p class="nb-m-hint">A panel on the right side of the window. Drag its widgets to reorder them.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Widgets</div><div class="nb-m-widgets"></div>' +
      '<p class="nb-m-hint">With every widget off, the dock is an empty panel.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Locations</div><div class="nb-m-places"></div>' },
    { id: "power", name: "Performance", icon: ICONS.power, html:
      '<div class="nb-m-head">Power</div>' +
      '<label class="nb-m-row"><span>Slow to 10 FPS when tabbed out</span><input class="nb-toggle nb-throttle-toggle" type="checkbox" role="switch"></label>' +
      '<p class="nb-m-hint">Saves CPU and GPU while Nebula is in the background.</p>' },
    { id: "data", name: "Data & setup", icon: ICONS.data, html:
      '<div class="nb-m-head">Setup</div>' +
      '<button class="nb-restart nb-gbtn" type="button">Restart set up</button>' +
      '<div class="nb-confirm nb-restart-confirm" hidden><span>Are you sure? Setup opens again. Your saved accounts are kept.</span>' +
      '<div class="nb-confirm-btns"><button class="nb-yes nb-gbtn nb-primary" type="button">Yes</button><button class="nb-no nb-gbtn" type="button">No</button></div></div>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Data</div>' +
      '<div class="nb-data-btns nb-backup-btns"><button class="nb-export nb-gbtn" type="button">Export data</button>' +
      '<button class="nb-import nb-gbtn" type="button">Import data</button></div>' +
      '<form class="nb-data-form" hidden><span class="nb-data-text"></span>' +
      '<input class="nb-data-pass" type="password" maxlength="1024" placeholder="Password" autocomplete="off" aria-label="Password">' +
      '<div class="nb-confirm-btns"><button class="nb-data-go nb-gbtn nb-primary" type="submit"></button><button class="nb-data-cancel nb-gbtn" type="button">Cancel</button></div></form>' +
      '<p class="nb-backup-status nb-data-status" role="status" hidden></p>' +
      '<p class="nb-m-hint">Exports leave out your background picture.</p>' +
      '<div class="nb-m-sep"></div><div class="nb-m-head">Remove Nebula</div>' +
      '<button class="nb-wipe nb-gbtn nb-danger" type="button">Wipe all data</button>' +
      '<div class="nb-confirm nb-wipe-confirm" hidden><span>This deletes everything Nebula saved: accounts, Discord logins and settings. It also removes Nebula, its shortcuts and every copy of Nebula.exe. Nothing can be undone.</span>' +
      '<div class="nb-confirm-btns"><button class="nb-wipe-yes nb-gbtn nb-danger" type="button">Continue</button><button class="nb-wipe-no nb-gbtn" type="button">Cancel</button></div></div>' +
      '<div class="nb-wipe-cmd" hidden><span>Open powershell as administrator and run this</span>' +
      '<div class="nb-cmd-box"><code class="nb-cmd-text"></code><button class="nb-copy nb-gbtn" type="button">Copy</button></div>' +
      '<button class="nb-close-app nb-gbtn nb-danger" type="button">Close app</button></div>' }
  ];

  var WIDGETS = [
    { id: "time", name: "Time and date" },
    { id: "weather", name: "Weather" },
    { id: "discord", name: "Discord account" },
    { id: "lookup", name: "User lookup" }
  ];

  var MENU_HTML =
    '<div class="nb-win" role="dialog" aria-modal="true" aria-label="Nebula settings" tabindex="-1">' +
    '<aside class="nb-side"><div class="nb-side-title">Settings</div>' +
    '<div class="nb-tabs" role="tablist" aria-orientation="vertical" aria-label="Settings">' +
    TABS.map(function (tab) {
      return '<button class="nb-tab" type="button" role="tab" id="nb-tab-' + tab.id + '" aria-controls="nb-page-' + tab.id +
        '" data-id="' + tab.id + '" title="' + tab.name + '">' + tab.icon + "<span>" + tab.name + "</span></button>";
    }).join("") + "</div>" +
    '<div class="nb-me"><img class="nb-me-pic" alt=""><span class="nb-me-text"><span class="nb-me-name"></span><span class="nb-me-user"></span></span></div></aside>' +
    '<div class="nb-body"><header class="nb-body-head"><h2 class="nb-body-title"></h2>' +
    '<button class="nb-win-close" type="button" title="Close" aria-label="Close settings">' + ICONS.close + "</button></header>" +
    TABS.map(function (tab) {
      return '<section class="nb-page" role="tabpanel" id="nb-page-' + tab.id + '" aria-labelledby="nb-tab-' + tab.id + '" hidden>' + tab.html + "</section>";
    }).join("") + "</div></div>";

  function showTab(id) {
    TABS.forEach(function (tab) {
      var isCurrent = tab.id === id;
      var button = inMenu("#nb-tab-" + tab.id);
      button.classList.toggle("active", isCurrent);
      button.setAttribute("aria-selected", String(isCurrent));
      button.tabIndex = isCurrent ? 0 : -1;
      inMenu("#nb-page-" + tab.id).hidden = !isCurrent;
      if (isCurrent) inMenu(".nb-body-title").textContent = tab.name;
    });
  }

  function moveBetweenTabs(event) {
    var step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    var button = event.target.closest(".nb-tab");
    if (!step || !button) return;
    event.preventDefault();
    var index = TABS.findIndex(function (tab) { return tab.id === button.dataset.id; });
    var next = TABS[(index + step + TABS.length) % TABS.length];
    showTab(next.id);
    inMenu("#nb-tab-" + next.id).focus();
  }

  // The signed-in Discord user, in the corner of the settings window.
  function syncMe() {
    var profile = readProfile();
    var isSignedIn = !!profile && profile.status === "Signed in";
    var picture = inMenu(".nb-me-pic");
    inMenu(".nb-me-name").textContent = isSignedIn ? profile.name : "Not signed in";
    inMenu(".nb-me-user").textContent = isSignedIn && profile.username ? "@" + profile.username : "";
    inMenu(".nb-me").title = inMenu(".nb-me-name").textContent;
    picture.style.visibility = isSignedIn && profile.avatar ? "" : "hidden";
    if (isSignedIn && profile.avatar && picture.src !== profile.avatar) picture.src = profile.avatar;
  }

  function buildWidgetToggles() {
    WIDGETS.forEach(function (widget) {
      var row = createElement("label", "nb-m-row");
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

  // Swaps a button for its confirmation block, or back again.
  function showConfirmation(buttonSelector, confirmSelector, isConfirming) {
    inMenu(buttonSelector).hidden = isConfirming;
    inMenu(confirmSelector).hidden = !isConfirming;
  }

  function setWipeBusy(isBusy) {
    var button = inMenu(".nb-wipe-yes");
    button.disabled = isBusy;
    button.textContent = isBusy ? "Preparing…" : "Continue";
  }

  function resetConfirmations() {
    showConfirmation(".nb-restart", ".nb-restart-confirm", false);
    // Once the wipe command is on screen it stays there.
    if (inMenu(".nb-wipe-cmd").hidden) showConfirmation(".nb-wipe", ".nb-wipe-confirm", false);
    closeDataForm();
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
    var colors = settings.customColors || themeById(settings.themeId);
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
  }

  function syncToggles() {
    inMenu(".nb-glass-toggle").checked = settings.glass;
    inMenu(".nb-throttle-toggle").checked = settings.throttle;
    inMenu(".nb-dock-toggle").checked = settings.dock;
    menuPanel.querySelectorAll(".nb-widget-toggle").forEach(function (toggle) {
      toggle.checked = settings.hiddenWidgets.indexOf(toggle.dataset.id) < 0;
      toggle.disabled = !settings.dock;
    });
  }

  // Click handlers, keyed by the class of the clicked control.
  var MENU_ACTIONS = {
    "nb-tab": function (button) { showTab(button.dataset.id); },
    "nb-win-close": function () { menuPopover.close(); },
    "nb-wall-choose": function () { inMenu(".nb-wall-file").click(); },
    "nb-wall-remove": function () { send("background-clear"); },
    "nb-opt": function (button) {
      isPreviewingTheme = false;
      applyTheme(themeById(button.dataset.id), true);
    },
    "nb-save": saveCustomTheme,
    "nb-cur": function (button) {
      applyCursor(findById(CURSORS, button.dataset.id));
      send("cursor:" + settings.cursorId);
    },
    "nb-home-sw": function (button) {
      applyHomeColor(button.dataset.id);
      send("home:" + settings.homeId);
    },
    "nb-restart": function () { showConfirmation(".nb-restart", ".nb-restart-confirm", true); },
    "nb-no": function () { showConfirmation(".nb-restart", ".nb-restart-confirm", false); },
    "nb-yes": function () {
      menuPopover.close();
      send("setup:restart");
    },
    "nb-export": function () {
      showDataStatus("");
      if (hasSavedAccounts) return openDataForm("export");
      send("export:");
    },
    "nb-import": function () {
      closeDataForm();
      showDataStatus("");
      send("import");
    },
    "nb-data-cancel": closeDataForm,
    "nb-wipe": function () { showConfirmation(".nb-wipe", ".nb-wipe-confirm", true); },
    "nb-wipe-no": function () { showConfirmation(".nb-wipe", ".nb-wipe-confirm", false); },
    "nb-wipe-yes": function () {
      setWipeBusy(true);
      send("wipe:all");
    },
    "nb-copy": function (button) { copyText(inMenu(".nb-cmd-text").textContent, button, "Copy"); },
    "nb-close-app": function () { send("wipe:close"); }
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
      return new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23", timeZone: timezone });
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
      '<input type="text" maxlength="80" placeholder="Search for a city" spellcheck="false" autocomplete="off"></label>' +
      '<div class="nb-place-list" role="listbox"></div></div></div>';
    var head = row.querySelector(".nb-place-head");
    var body = row.querySelector(".nb-place-body");
    var input = row.querySelector("input");
    var list = row.querySelector(".nb-place-list");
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
      option.setAttribute("role", "option");
      option.setAttribute("aria-selected", String(isChosen(place)));
      var text = createElement("span", "nb-place-text");
      text.appendChild(createElement("span", "nb-place-name", name));
      if (detail) text.appendChild(createElement("span", "nb-place-detail", detail));
      option.appendChild(text);
      if (note) option.appendChild(createElement("span", "nb-place-note", note));
      option.appendChild(createElement("span", "nb-place-tick", "✓"));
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
      list.textContent = "";
      addOption(null, options.automatic, options.automaticDetail, "");
      if (settings[options.setting]) addPlace(settings[options.setting]);
    }

    function showMessage(text) {
      hasResults = false;
      list.textContent = "";
      list.appendChild(createElement("div", "nb-place-empty", text));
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
    input.addEventListener("keydown", function (event) {
      if (event.key === "Enter" && isListCurrent) list.querySelector(".nb-place-opt").click();
    });
    api.sync();
    return api;
  }

  window.__nebulaPlaces = function (reply) {
    // Answers to searches that have since changed are ignored.
    if (!pendingSearch || pendingSearch.id !== reply.id) return;
    var search = pendingSearch;
    pendingSearch = null;
    search.show(reply);
  };

  function buildPlaceRows() {
    placeRows = [
      createPlaceRow({
        setting: "weatherPlace", message: "weather-place", label: "Weather", icon: ICONS.pin,
        automatic: "Automatic", automaticDetail: "Near you, from your connection"
      }),
      createPlaceRow({
        setting: "clockPlace", message: "clock-place", label: "Time", icon: ICONS.clock, showsTime: true,
        automatic: "This PC", automaticDetail: "Same as the Windows clock"
      })
    ];
    placeRows.forEach(function (row) { inMenu(".nb-m-places").appendChild(row.element); });
  }

  // ---------------------------------------------------------------- export and import

  var hasSavedAccounts = false;
  var dataFormMode = "";

  function showDataStatus(text, isError) {
    var status = inMenu(".nb-backup-status");
    status.textContent = text;
    status.hidden = !text;
    status.classList.toggle("nb-error", !!isError);
  }

  function syncDataForm() {
    var hasPassword = !!inMenu(".nb-data-pass").value;
    inMenu(".nb-data-go").textContent = dataFormMode === "export"
      ? (hasPassword ? "Export" : "Without accounts")
      : (hasPassword ? "Import" : "Skip accounts");
  }

  function openDataForm(mode) {
    dataFormMode = mode;
    inMenu(".nb-data-text").textContent = mode === "export"
      ? "Choose a password to lock your saved accounts in the file. You need it to import them. Leave it empty to leave accounts out."
      : "This file has saved accounts. Enter the password it was exported with, or leave it empty to skip them.";
    inMenu(".nb-backup-btns").hidden = true;
    inMenu(".nb-data-form").hidden = false;
    inMenu(".nb-data-pass").value = "";
    syncDataForm();
    inMenu(".nb-data-pass").focus();
  }

  function closeDataForm() {
    if (dataFormMode === "import") send("import-cancel");
    dataFormMode = "";
    inMenu(".nb-data-pass").value = "";
    inMenu(".nb-data-form").hidden = true;
    inMenu(".nb-backup-btns").hidden = false;
  }

  function submitDataForm(event) {
    event.preventDefault();
    var message = dataFormMode === "export" ? "export:" : "import-unlock:";
    var password = inMenu(".nb-data-pass").value;
    var isUnlocking = dataFormMode === "import" && password;
    dataFormMode = "";
    closeDataForm();
    showDataStatus(isUnlocking ? "Unlocking accounts…" : "");
    send(message + password);
  }

  window.__nebulaData = function (status) {
    if (!menuPanel) return;
    // The file dialog may have closed the menu; bring it back for the answer.
    if (status.locked || status.error || status.done) {
      menuPopover.open();
      showTab("data");
    }
    if (status.locked) openDataForm("import");
    showDataStatus(status.error || status.done || "", !!status.error);
    if (status.done) send(JSON.stringify({ op: "list" }));
    inMenu(".nb-backup-status").scrollIntoView({ block: "nearest" });
  };

  function buildMenu(trigger) {
    menuPanel = createElement("div");
    menuPanel.id = "nb-menu";
    menuPanel.innerHTML = MENU_HTML;
    document.body.appendChild(menuPanel);

    themeList = inMenu(".nb-m-list");
    backgroundPicker = inMenu(".nb-c-bg");
    accentPicker = inMenu(".nb-c-accent");
    cursorPicker = inMenu(".nb-m-cursors");
    homePicker = inMenu(".nb-m-homes");
    renderThemeList();
    renderCursorPicker();
    renderHomePicker();
    syncColorPickers();
    buildWidgetToggles();
    syncToggles();
    applyBlur();
    showTab(TABS[0].id);
    buildPlaceRows();
    inMenu(".nb-data-form").addEventListener("submit", submitDataForm);
    inMenu(".nb-data-pass").addEventListener("input", syncDataForm);

    menuPanel.addEventListener("click", function (event) {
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
      picker.addEventListener("input", previewPickedColors);
      picker.addEventListener("change", pickerPreview.finish);
    });
    inMenu(".nb-glass-toggle").addEventListener("change", function (event) {
      setGlass(event.target.checked);
    });
    inMenu(".nb-throttle-toggle").addEventListener("change", function (event) {
      settings.throttle = event.target.checked;
      send("throttle:" + (settings.throttle ? "on" : "off"));
      updateSlowdown();
    });
    inMenu(".nb-dock-toggle").addEventListener("change", function (event) {
      settings.dock = event.target.checked;
      syncToggles();
      send("dock:" + (settings.dock ? "on" : "off"));
      lastProfileJson = "";
      syncProfileTimer();
      reportProfile();
    });

    inMenu(".nb-wall-file").addEventListener("change", function (event) {
      var file = event.target.files[0];
      // Cleared so that picking the same file again still counts as a change.
      event.target.value = "";
      if (file) useBackgroundFile(file);
    });
    inMenu(".nb-blur").addEventListener("input", function (event) {
      settings.blur = Number(event.target.value);
      applyBlur();
    });
    inMenu(".nb-blur").addEventListener("change", function () { send("background-blur:" + settings.blur); });
    inMenu(".nb-tabs").addEventListener("keydown", moveBetweenTabs);
    // The area around the window counts as outside it.
    menuPanel.addEventListener("mousedown", function (event) {
      if (event.target === menuPanel) menuPopover.close();
    });
    menuPopover = createPopover(menuPanel, trigger, {
      onOpen: function () {
        syncMe();
        // The other client may have changed the accounts, which decides what Export asks.
        send(JSON.stringify({ op: "list" }));
        setDiscordInert(true);
        inMenu(".nb-win").focus({ preventScroll: true });
      },
      onClose: function () {
        setDiscordInert(false);
        revertPreview();
        resetConfirmations();
      }
    });
  }

  // Keeps typing and the Tab key inside the settings window while it is open.
  function setDiscordInert(isInert) {
    var app = document.getElementById("app-mount");
    if (app) app.inert = isInert;
  }

  function copyText(text, button, label) {
    function showResult(didCopy) {
      button.textContent = didCopy ? "Copied" : "Copy failed";
      setTimeout(function () { button.textContent = label; }, 1500);
    }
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
      showResult(didCopy);
    }
    if (!navigator.clipboard || !navigator.clipboard.writeText) return copyWithSelection();
    navigator.clipboard.writeText(text).then(function () { showResult(true); }, copyWithSelection);
  }

  window.__nebulaWipeReady = function (command) {
    if (!menuPanel) return;
    inMenu(".nb-cmd-text").textContent = command;
    inMenu(".nb-wipe-confirm").hidden = true;
    inMenu(".nb-wipe-cmd").hidden = false;
  };

  window.__nebulaWipeFailed = function () {
    if (menuPanel) setWipeBusy(false);
  };

  // ---------------------------------------------------------------- accounts

  var ACCOUNTS_HTML =
    '<div class="nb-acc-head">Accounts</div>' +
    '<div class="nb-acc-list"></div>' +
    '<div class="nb-acc-add">' +
    '<div class="nb-acc-form"><input class="nb-in-name" type="text" maxlength="32" placeholder="Account name" spellcheck="false"></div>' +
    '<div class="nb-acc-form"><input class="nb-in-email" type="email" maxlength="254" placeholder="Email" spellcheck="false" autocomplete="off"></div>' +
    '<div class="nb-acc-form"><input class="nb-in-pass" type="password" maxlength="1024" placeholder="Password" autocomplete="off">' +
    '<button class="nb-acc-save nb-gbtn nb-primary" type="button">Save</button></div><div class="nb-acc-error"></div></div>';

  function buildAccounts(trigger) {
    var panel = createElement("div");
    panel.id = "nb-accounts";
    panel.innerHTML = ACCOUNTS_HTML;
    document.body.appendChild(panel);

    var list = panel.querySelector(".nb-acc-list");
    var nameInput = panel.querySelector(".nb-in-name");
    var emailInput = panel.querySelector(".nb-in-email");
    var passwordInput = panel.querySelector(".nb-in-pass");
    var errorBox = panel.querySelector(".nb-acc-error");

    function showError(message) {
      errorBox.textContent = message || "";
    }

    function accountRow(account) {
      var row = createElement("div", "nb-acc-row");
      var switchButton = createElement("button", "nb-acc-switch");
      switchButton.type = "button";
      switchButton.dataset.op = "switch";
      switchButton.dataset.id = account.id;
      switchButton.title = "Switch to " + account.name;
      switchButton.appendChild(createElement("span", "nb-acc-letter", (account.name.charAt(0) || "?").toUpperCase()));
      switchButton.appendChild(createElement("span", "nb-acc-name", account.name));
      var removeButton = createElement("button", "nb-acc-remove", "✕");
      removeButton.type = "button";
      removeButton.dataset.op = "remove";
      removeButton.dataset.id = account.id;
      removeButton.title = "Remove " + account.name;
      row.appendChild(switchButton);
      row.appendChild(removeButton);
      return row;
    }

    window.__nebulaSetAccounts = function (status) {
      var accounts = status.accounts || [];
      hasSavedAccounts = accounts.length > 0;
      showError(status.error);
      if (status.added) {
        nameInput.value = "";
        emailInput.value = "";
        passwordInput.value = "";
      }
      list.textContent = "";
      if (!accounts.length) list.appendChild(createElement("div", "nb-acc-empty", "No saved accounts yet."));
      accounts.forEach(function (account) { list.appendChild(accountRow(account)); });
    };

    function saveAccount() {
      var name = nameInput.value.trim();
      var email = emailInput.value.trim();
      var password = passwordInput.value;
      if (!name) return showError("Enter a name for this account.");
      if (!email) return showError("Enter the email for this account.");
      if (!password) return showError("Enter the password for this account.");
      showError("");
      send(JSON.stringify({ op: "add", name: name, email: email, password: password }));
    }

    var popover = createPopover(panel, trigger, {
      onOpen: function () {
        showError("");
        send(JSON.stringify({ op: "list" }));
      }
    });

    panel.addEventListener("click", function (event) {
      var button = event.target.closest("button");
      if (!button) return;
      if (button.classList.contains("nb-acc-save")) return saveAccount();
      if (!button.dataset.id) return;
      var request = { op: button.dataset.op, id: button.dataset.id };
      if (request.op === "switch") {
        popover.close();
        // Signing out clears Vencord's settings, so Nebula puts them back.
        request.vencord = storage && storage.getItem("VencordSettings");
      }
      send(JSON.stringify(request));
    });
    panel.addEventListener("keydown", function (event) {
      if (event.key === "Enter" && event.target.tagName === "INPUT") saveAccount();
    });
  }

  // Sets a value the way typing would, so Discord's form notices it.
  function setInputValue(input, value) {
    var setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    setter.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function fillLogin(credentials) {
    var attempts = 0;
    function findOutsideNebula(selector) {
      var matches = document.querySelectorAll(selector);
      for (var i = 0; i < matches.length; i++) {
        if (!matches[i].closest("#nb-accounts, #nb-menu")) return matches[i];
      }
      return null;
    }
    var timer = setInterval(function () {
      attempts++;
      var email = findOutsideNebula('input[name="email"]') || findOutsideNebula('input[type="email"]');
      var password = findOutsideNebula('input[name="password"]') || findOutsideNebula('input[type="password"]');
      if (!email || !password) {
        if (attempts > 40) clearInterval(timer);
        return;
      }
      clearInterval(timer);
      setInputValue(email, credentials.email);
      setInputValue(password, credentials.password);
      var form = password.form || document;
      var submit = form.querySelector('button[type="submit"]');
      if (submit) setTimeout(function () { submit.click(); }, 150);
    }, 250);
  }
  // Read-only, so no other script can take its place and receive the password.
  Object.defineProperty(window, "__nebulaFill", { value: fillLogin });

  // ---------------------------------------------------------------- update prompt

  var updatePrompt = null;

  function buildUpdatePrompt() {
    var panel = createElement("div");
    panel.id = "nb-update";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "true");
    panel.innerHTML =
      '<div class="nb-u-card"><div class="nb-u-badge">' + ICONS.download + "</div>" +
      '<div class="nb-u-title">Update available</div>' +
      '<div class="nb-u-sub"></div>' +
      '<div class="nb-u-error" hidden></div>' +
      '<div class="nb-u-bar"></div>' +
      '<div class="nb-u-row">' +
      '<button class="nb-u-later nb-gbtn" type="button">Later</button>' +
      '<button class="nb-u-now nb-gbtn nb-primary" type="button">Update now</button></div></div>';
    document.body.appendChild(panel);

    var message = panel.querySelector(".nb-u-sub");
    var errorBox = panel.querySelector(".nb-u-error");
    var updateButton = panel.querySelector(".nb-u-now");
    var laterButton = panel.querySelector(".nb-u-later");
    var isTest = false;

    function setBusy(isBusy) {
      panel.classList.toggle("busy", isBusy);
      updateButton.disabled = isBusy;
      laterButton.disabled = isBusy;
    }

    function show(text, errorText, buttonLabel) {
      setBusy(false);
      message.textContent = text;
      errorBox.textContent = errorText;
      errorBox.hidden = !errorText;
      updateButton.textContent = buttonLabel;
      panel.classList.add("open");
    }

    laterButton.addEventListener("click", function () {
      panel.classList.remove("open");
      // A test prompt has no real update behind it, so nothing is sent.
      if (!isTest) send("update:no");
    });
    updateButton.addEventListener("click", function () {
      setBusy(true);
      errorBox.hidden = true;
      if (isTest) {
        message.textContent = "Test only. Nothing was downloaded.";
        setTimeout(function () { panel.classList.remove("open"); }, 1200);
        return;
      }
      message.textContent = "Downloading the new version. Nebula restarts when it is ready.";
      send("update:yes");
    });

    return {
      offer: function (info) {
        isTest = !!info.test;
        show("Nebula " + info.version + " is ready. You have " + info.current + ". Update now, or later.", "", "Update now");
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

  window.__nebulaUpdate = function (info) { getUpdatePrompt().offer(info); };
  window.__nebulaUpdateError = function (errorText) { getUpdatePrompt().fail(errorText); };

  // ---------------------------------------------------------------- title bar

  function titlebarButton(className, action, label, icon) {
    return '<button type="button" class="' + className + '" data-act="' + action + '" title="' + label +
      '" aria-label="' + label + '">' + icon + "</button>";
  }

  function buildTitlebar() {
    var bar = createElement("div");
    bar.id = "nb-titlebar";
    bar.innerHTML =
      titlebarButton("nb-settings", "settings", "Nebula settings", ICONS.gear) +
      '<div class="nb-brand"><span class="nb-dot"></span>Nebula</div><div class="nb-spacer"></div>' +
      // Only the client that F12 opened can close itself.
      (window.__nebulaIsSplit ? titlebarButton("nb-unsplit", "unsplit", "Close split", ICONS.close) : "") +
      titlebarButton("nb-account", "accounts", "Accounts", '<span class="nb-avatar">' + ICONS.user + "</span>") +
      '<span class="nb-sep"></span>' +
      titlebarButton("nb-wc", "minimize", "Minimize", ICONS.minimize) +
      titlebarButton("nb-wc", "maximize", "Maximize", ICONS.maximize) +
      titlebarButton("nb-wc nb-close", "close", "Close", ICONS.close);
    document.body.appendChild(bar);

    var maximizeButton = bar.querySelector('[data-act="maximize"]');
    window.__nebulaMaximized = function (isMaximized) {
      maximizeButton.innerHTML = isMaximized ? ICONS.restore : ICONS.maximize;
      maximizeButton.title = isMaximized ? "Restore" : "Maximize";
      maximizeButton.setAttribute("aria-label", maximizeButton.title);
    };

    bar.addEventListener("mousedown", function (event) {
      if (event.button !== 0 || event.target.closest("button")) return;
      if (event.detail === 2) send("maximize");
      else startWindowDrag();
    });
    bar.querySelectorAll(".nb-wc, .nb-unsplit").forEach(function (button) {
      button.addEventListener("click", function () { send(button.dataset.act); });
    });
    return bar;
  }

  // ---------------------------------------------------------------- startup

  // Re-applies everything when Nebula reports settings changed elsewhere.
  window.__nebulaApply = function (prefs) {
    if (!menuPanel) return;
    settings = readSettings(prefs);
    isPreviewingTheme = false;
    rootElement.classList.toggle("nb-glass", settings.glass);
    applyCursor(findById(CURSORS, settings.cursorId));
    applyHomeColor(settings.homeId);
    applyBlur();
    retheme(true);
    applyTheme(themeById(settings.themeId), false);
    renderThemeList();
    syncColorPickers();
    syncToggles();
    placeRows.forEach(function (row) { row.sync(); });
    syncProfileTimer();
    updateSlowdown();
  };

  function addStyle(id, css) {
    var style = createElement("style");
    style.id = id;
    style.textContent = css;
    document.head.appendChild(style);
    return style;
  }

  function followPointerOnGlassButtons() {
    document.addEventListener("pointermove", function (event) {
      var button = event.target.closest && event.target.closest(".nb-gbtn");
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
      rootElement.classList.toggle("nb-glass", settings.glass);
      rootElement.classList.toggle("nb-has-wall", hasWall);
      applyHomeColor(settings.homeId);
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
    // A linked stylesheet only has its colours once it has loaded.
    document.head.addEventListener("load", function (event) {
      if (event.target.nodeName === "LINK" && event.target.sheet) queueRescan();
    }, true);
  }

  function build() {
    rootElement = document.documentElement;
    // Theme rules come last so they win over the default colours.
    addStyle("nb-chrome-css", window.__nebulaStyle + "\n" + THEMES.map(themeRule).join("\n"));
    customThemeStyle = addStyle("nb-custom-css", currentTheme.id === "custom" ? themeRule(currentTheme) : "");
    nestedThemeStyle = addStyle("nb-nested-css", "");
    rootElement.setAttribute("data-nb-theme", currentTheme.id);
    rootElement.classList.toggle("nb-glass", settings.glass);

    buildAmbientLayer();
    buildWall();
    var titlebar = buildTitlebar();
    buildMenu(titlebar.querySelector(".nb-settings"));
    buildAccounts(titlebar.querySelector(".nb-account"));
    buildCursor();
    applyCursor(findById(CURSORS, settings.cursorId));
    applyHomeColor(settings.homeId);
    wirePopoverDismissal();
    followPointerOnGlassButtons();

    retheme(true);
    watchDiscordStyles();
    send("background-get");
    send(JSON.stringify({ op: "list" }));
    syncProfileTimer();
    if (location.pathname.indexOf("/login") === 0) send(JSON.stringify({ op: "login-page" }));

    function reportReady() {
      retheme(true);
      send("app:ready");
    }
    if (document.readyState === "complete") reportReady();
    else window.addEventListener("load", reportReady, { once: true });

    document.addEventListener("visibilitychange", updateSlowdown);
    // F12 splits the window into two clients.
    document.addEventListener("keydown", function (event) {
      if (event.key !== "F12") return;
      event.preventDefault();
      if (!event.repeat) send("split");
    }, true);

    // Extension point for optional scripts, such as the dev menu.
    document.dispatchEvent(new CustomEvent("nebula:ready", {
      detail: { titlebar: titlebar, createPopover: createPopover, createColorPreview: createColorPreview, copyText: copyText }
    }));
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", build, { once: true });
  else build();
})();
