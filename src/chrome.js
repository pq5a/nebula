// Nebula's in-page UI: title bar, settings and account menus, theming, cursor,
// update prompt and the profile feed for the right dock.
// Nebula defines `window.__nebulaPrefs` and `window.__nebulaStyle` before this runs.
(function () {
  "use strict";

  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.top !== window || window.__nebulaChrome) return;
  window.__nebulaChrome = true;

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
    download: '<svg viewBox="0 0 16 16"><path d="M8 2.5v7.6M4.9 7.1 8 10.2l3.1-3.1M3 13.5h10"/></svg>'
  };

  // Discord variables that turn slightly see-through under liquid glass.
  var GLASS_SURFACE = /^--(background|bg)-(primary|secondary|tertiary|base-)/;
  var THROTTLED_FRAME_MS = 100;
  var PROFILE_POLL_MS = 3000;
  var DISCORD_EPOCH_MS = 1420070400000n;

  // ---------------------------------------------------------------- state

  function readSettings(prefs) {
    return {
      themeId: prefs.theme || "nebula",
      customColors: prefs.custom || null,
      throttle: prefs.throttle !== false,
      cursorId: prefs.cursor || "system",
      glass: prefs.glass === true,
      homeId: prefs.home || "default",
      dock: prefs.dock === true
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

  // ---------------------------------------------------------------- background frame throttle

  var nativeRequestFrame = window.requestAnimationFrame.bind(window);
  var nativeCancelFrame = window.cancelAnimationFrame.bind(window);
  var throttledFrames = {};
  var throttledSequence = 0;

  function isTabbedOut() {
    return document.hidden || !document.hasFocus();
  }

  window.requestAnimationFrame = function (callback) {
    if (!settings.throttle || !isTabbedOut()) return nativeRequestFrame(callback);
    // Negative ids keep throttled frames apart from the browser's own.
    var id = --throttledSequence;
    throttledFrames[id] = setTimeout(function () {
      delete throttledFrames[id];
      callback(performance.now());
    }, THROTTLED_FRAME_MS);
    return id;
  };

  window.cancelAnimationFrame = function (id) {
    if (id >= 0) return nativeCancelFrame(id);
    clearTimeout(throttledFrames[id]);
    delete throttledFrames[id];
  };

  // ---------------------------------------------------------------- idle state

  var ambientLayer = null;
  var isIdle = false;

  // Pauses decorative animations here and in the dock while Nebula is in the background.
  function updateIdleState() {
    var idle = settings.throttle && isTabbedOut();
    if (idle === isIdle) return;
    isIdle = idle;
    if (ambientLayer) ambientLayer.classList.toggle("nb-idle", idle);
    send("idle:" + (idle ? "on" : "off"));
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
  var UNPARSED_SENTINEL = "#010203";

  // Any CSS colour to [red, green, blue, alpha], or null if it is not a colour.
  function parseColor(value) {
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

  function themeRule(theme) {
    return '[data-nb-theme="' + theme.id + '"] { --nb-bg:' + theme.bg + "; --nb-panel:" + theme.panel +
      "; --nb-accent:" + theme.accent + "; --nb-text:" + theme.text + "; --nb-muted:" + theme.muted +
      "; --nb-glow:" + theme.accent + "59; }";
  }

  // Discord's own colour variables, as parsed before Nebula overrode them.
  var originalColors = {};
  var appliedColors = {};
  var customThemeStyle = null;
  var styleObserver = null;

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

  function recolor(theme) {
    var surfaceLuminance = relativeLuminance(theme.hue, theme.tint, 18);
    var next = {};
    Object.keys(originalColors).forEach(function (name) {
      var color = originalColors[name];
      var hsl = rgbToHsl(color[0], color[1], color[2]);
      var hue = hsl[0];
      var saturation = hsl[1];
      var lightness = hsl[2];
      // Blue, violet and pink accents follow the theme. Status colours keep their meaning.
      if (saturation > 30 && hue >= 170 && hue <= 300) {
        hue = theme.accentHue;
        saturation = Math.max(saturation, 62);
      } else if (saturation <= 30) {
        hue = theme.hue;
        saturation = theme.tint;
      } else {
        return;
      }
      if (lightness > 50) {
        while (lightness < 100 && contrastRatio(relativeLuminance(hue, saturation, lightness), surfaceLuminance) < 4.5) {
          lightness += 0.5;
        }
      }
      var alpha = settings.glass && color[3] >= 0.99 && GLASS_SURFACE.test(name) ? 0.72 : color[3];
      var wanted = "hsl(" + hue + " " + saturation + "% " + lightness + "% / " + alpha + ")";
      var previous = appliedColors[name];
      var isIntact = previous &&
        rootElement.style.getPropertyValue(name) === previous.shown &&
        rootElement.style.getPropertyPriority(name) === "important";
      if (!isIntact || previous.wanted !== wanted) rootElement.style.setProperty(name, wanted, "important");
      next[name] = { wanted: wanted, shown: rootElement.style.getPropertyValue(name) };
    });
    Object.keys(appliedColors).forEach(function (name) {
      if (!(name in next)) rootElement.style.removeProperty(name);
    });
    appliedColors = next;
  }

  // `rescan` re-reads Discord's palette, for when its stylesheets changed.
  function retheme(rescan) {
    if (rescan) readOriginalColors();
    recolor(currentTheme);
    if (styleObserver) styleObserver.takeRecords();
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

  function sendPalette() {
    send("palette:" + JSON.stringify({ accent: currentTheme.accent, bg: currentTheme.bg, glass: settings.glass }));
  }

  function applyTheme(theme, shouldSave) {
    currentTheme = theme;
    if (theme.id === "custom") customThemeStyle.textContent = themeRule(theme);
    rootElement.setAttribute("data-nb-theme", theme.id);
    if (shouldSave) {
      settings.themeId = theme.id;
      send("theme:" + theme.id);
    }
    retheme(false);
    markSelected(themeList, ".nb-opt", currentTheme.id);
    sendPalette();
  }

  // ---------------------------------------------------------------- cursor

  var cursorElement = null;
  var cursorPicker = null;
  var isCustomCursor = false;

  function hideCursor() {
    cursorElement.classList.remove("nb-show");
  }

  function applyCursor(cursor) {
    settings.cursorId = cursor.id;
    isCustomCursor = cursor.id !== "system";
    document.body.classList.toggle("nb-cursor-on", isCustomCursor);
    if (isCustomCursor) cursorElement.innerHTML = '<svg viewBox="0 0 32 32">' + cursor.shape + "</svg>";
    else hideCursor();
    markSelected(cursorPicker, ".nb-cur", cursor.id);
  }

  function buildCursor() {
    cursorElement = createElement("div");
    cursorElement.id = "nb-cursor";
    cursorElement.setAttribute("aria-hidden", "true");
    document.body.appendChild(cursorElement);
    document.addEventListener("mousemove", function (event) {
      if (!isCustomCursor) return;
      cursorElement.style.transform = "translate(" + event.clientX + "px," + event.clientY + "px)";
      cursorElement.classList.add("nb-show");
    }, { passive: true });
    document.documentElement.addEventListener("mouseleave", hideCursor);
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
      button.setAttribute("role", "menuitemradio");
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
      button.setAttribute("role", "menuitemradio");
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
    sendPalette();
  }

  function buildAmbientLayer() {
    ambientLayer = createElement("div");
    ambientLayer.id = "nb-ambient";
    ambientLayer.setAttribute("aria-hidden", "true");
    ambientLayer.innerHTML = "<i></i><i></i><i></i>";
    document.body.appendChild(ambientLayer);
  }

  // ---------------------------------------------------------------- profile for the dock

  var webpackRequire = null;
  var userStore = null;
  var lastProfileJson = "";
  var profileTimer = 0;

  function findUserStore() {
    if (userStore) return userStore;
    try {
      if (!webpackRequire) {
        var chunks = window.webpackChunkdiscord_app;
        if (!chunks) return null;
        chunks.push([[Symbol("nebula")], {}, function (require) { webpackRequire = require; }]);
      }
      var modules = webpackRequire.c;
      for (var key in modules) {
        try {
          var exported = modules[key] && modules[key].exports;
          if (!exported) continue;
          var candidates = [exported.default, exported];
          for (var i = 0; i < candidates.length; i++) {
            var candidate = candidates[i];
            if (candidate && typeof candidate.getCurrentUser === "function" && typeof candidate.getUser === "function") {
              userStore = candidate;
              return userStore;
            }
          }
        } catch (error) { /* some exports throw when read */ }
      }
    } catch (error) { /* Discord's loader is not ready yet */ }
    return null;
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
      status: "Signed in",
      accent: currentTheme.accent,
      bg: currentTheme.bg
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
    if (!profile.name) return null;
    if (profile.id) profile.joined = accountCreatedAt(profile.id);
    return profile;
  }

  function reportProfile() {
    if (!settings.dock) return;
    var profile = readProfile();
    if (!profile) return;
    var json = JSON.stringify(profile);
    if (json === lastProfileJson) return;
    lastProfileJson = json;
    send("profile:" + json);
  }

  function syncProfileTimer() {
    if (settings.dock && !profileTimer) {
      profileTimer = setInterval(reportProfile, PROFILE_POLL_MS);
    } else if (!settings.dock && profileTimer) {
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
    document.addEventListener("keydown", function (event) {
      if (event.key !== "Escape") return;
      popovers.forEach(function (popover) { popover.close(); });
    });
  }

  // ---------------------------------------------------------------- settings menu

  var menuPanel = null;
  var menuPopover = null;
  var themeList = null;
  var backgroundPicker = null;
  var accentPicker = null;

  var MENU_HTML =
    '<div class="nb-m-head">Theme</div><div class="nb-m-list"></div>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Make your own</div>' +
    '<div class="nb-m-custom">' +
    '<label class="nb-pick"><input class="nb-color nb-c-bg" type="color" title="Background">Background</label>' +
    '<label class="nb-pick"><input class="nb-color nb-c-accent" type="color" title="Accent">Accent</label>' +
    '<button class="nb-save nb-gbtn nb-primary" type="button">Save theme</button></div>' +
    '<p class="nb-m-hint">Pick two colours to preview them. Save keeps them.</p>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Look</div>' +
    '<label class="nb-m-row"><span>Liquid glass</span><input class="nb-toggle nb-glass-toggle" type="checkbox" role="switch"></label>' +
    '<p class="nb-m-hint">Frosted, see-through panels in your theme colours.</p>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Cursor</div><div class="nb-m-cursors"></div>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Discord home button</div><div class="nb-m-homes"></div>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Power</div>' +
    '<label class="nb-m-row"><span>Slow to 10 FPS when tabbed out</span><input class="nb-toggle nb-throttle-toggle" type="checkbox" role="switch"></label>' +
    '<p class="nb-m-hint">Saves CPU and GPU while Nebula is in the background.</p>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Right dock</div>' +
    '<label class="nb-m-row"><span>Show clock, weather and profile</span><input class="nb-toggle nb-dock-toggle" type="checkbox" role="switch"></label>' +
    '<p class="nb-m-hint">A panel on the right side of the window.</p>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Setup</div>' +
    '<button class="nb-restart nb-gbtn" type="button">Restart set up</button>' +
    '<div class="nb-confirm nb-restart-confirm" hidden><span>Are you sure? Setup opens again. Your saved accounts are kept.</span>' +
    '<div class="nb-confirm-btns"><button class="nb-yes nb-gbtn nb-primary" type="button">Yes</button><button class="nb-no nb-gbtn" type="button">No</button></div></div>' +
    '<div class="nb-m-sep"></div><div class="nb-m-head">Data</div>' +
    '<button class="nb-wipe nb-gbtn nb-danger" type="button">Wipe all data</button>' +
    '<div class="nb-confirm nb-wipe-confirm" hidden><span>This deletes everything Nebula saved: accounts, Discord logins and settings. It also removes Nebula, its shortcuts and every copy of Nebula.exe. Nothing can be undone.</span>' +
    '<div class="nb-confirm-btns"><button class="nb-wipe-yes nb-gbtn nb-danger" type="button">Continue</button><button class="nb-wipe-no nb-gbtn" type="button">Cancel</button></div></div>' +
    '<div class="nb-wipe-cmd" hidden><span>Open powershell as administrator and run this</span>' +
    '<div class="nb-cmd-box"><code class="nb-cmd-text"></code><button class="nb-copy nb-gbtn" type="button">Copy</button></div>' +
    '<button class="nb-close-app nb-gbtn nb-danger" type="button">Close app</button></div>';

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
  }

  function renderThemeList() {
    var themes = THEMES.slice();
    if (settings.customColors) themes.push(themeById("custom"));
    themeList.textContent = "";
    themes.forEach(function (theme) {
      var option = createElement("button", "nb-opt");
      option.type = "button";
      option.setAttribute("role", "menuitemradio");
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

  function previewPickedColors() {
    isPreviewingTheme = true;
    applyTheme(makeCustomTheme(backgroundPicker.value, accentPicker.value), false);
  }

  function revertPreview() {
    if (!isPreviewingTheme) return;
    isPreviewingTheme = false;
    applyTheme(themeById(settings.themeId), false);
    syncColorPickers();
  }

  function saveCustomTheme() {
    var theme = makeCustomTheme(backgroundPicker.value, accentPicker.value);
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
  }

  // Click handlers, keyed by the class of the clicked control.
  var MENU_ACTIONS = {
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
    "nb-wipe": function () { showConfirmation(".nb-wipe", ".nb-wipe-confirm", true); },
    "nb-wipe-no": function () { showConfirmation(".nb-wipe", ".nb-wipe-confirm", false); },
    "nb-wipe-yes": function () {
      setWipeBusy(true);
      send("wipe:all");
    },
    "nb-copy": function (button) { copyText(inMenu(".nb-cmd-text").textContent, button); },
    "nb-close-app": function () { send("wipe:close"); }
  };

  function buildMenu(trigger) {
    menuPanel = createElement("div");
    menuPanel.id = "nb-menu";
    menuPanel.setAttribute("role", "menu");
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
    syncToggles();

    menuPanel.addEventListener("click", function (event) {
      var button = event.target.closest("button");
      if (!button) return;
      for (var i = 0; i < button.classList.length; i++) {
        var action = MENU_ACTIONS[button.classList[i]];
        if (action) return action(button);
      }
    });
    backgroundPicker.addEventListener("input", previewPickedColors);
    accentPicker.addEventListener("input", previewPickedColors);
    inMenu(".nb-glass-toggle").addEventListener("change", function (event) {
      setGlass(event.target.checked);
    });
    inMenu(".nb-throttle-toggle").addEventListener("change", function (event) {
      settings.throttle = event.target.checked;
      send("throttle:" + (settings.throttle ? "on" : "off"));
      updateIdleState();
    });
    inMenu(".nb-dock-toggle").addEventListener("change", function (event) {
      settings.dock = event.target.checked;
      send("dock:" + (settings.dock ? "on" : "off"));
      lastProfileJson = "";
      syncProfileTimer();
      reportProfile();
    });

    menuPopover = createPopover(menuPanel, trigger, {
      onClose: function () {
        revertPreview();
        resetConfirmations();
      }
    });
  }

  function copyText(text, button) {
    function showResult(didCopy) {
      button.textContent = didCopy ? "Copied" : "Copy failed";
      setTimeout(function () { button.textContent = "Copy"; }, 1500);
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
      if (button.dataset.op === "switch") popover.close();
      send(JSON.stringify({ op: button.dataset.op, id: button.dataset.id }));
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

  window.__nebulaFill = function (credentials) {
    var attempts = 0;
    function findOutsideNebula(selector) {
      var matches = document.querySelectorAll(selector);
      for (var i = 0; i < matches.length; i++) {
        if (!matches[i].closest("#nb-accounts")) return matches[i];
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
  };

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
      send(event.detail === 2 ? "maximize" : "drag");
    });
    bar.querySelectorAll(".nb-wc").forEach(function (button) {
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
    retheme(true);
    applyTheme(themeById(settings.themeId), false);
    renderThemeList();
    syncColorPickers();
    syncToggles();
    syncProfileTimer();
    updateIdleState();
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
  }

  function build() {
    rootElement = document.documentElement;
    // Theme rules come last so they win over the default colours.
    addStyle("nb-chrome-css", window.__nebulaStyle + "\n" + THEMES.map(themeRule).join("\n"));
    customThemeStyle = addStyle("nb-custom-css", currentTheme.id === "custom" ? themeRule(currentTheme) : "");
    rootElement.setAttribute("data-nb-theme", currentTheme.id);
    rootElement.classList.toggle("nb-glass", settings.glass);

    buildAmbientLayer();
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
    sendPalette();
    send(JSON.stringify({ op: "list" }));
    syncProfileTimer();
    if (location.pathname.indexOf("/login") === 0) send(JSON.stringify({ op: "login-page" }));

    function reportReady() {
      retheme(true);
      send("app:ready");
    }
    if (document.readyState === "complete") reportReady();
    else window.addEventListener("load", reportReady, { once: true });

    window.addEventListener("focus", updateIdleState);
    window.addEventListener("blur", updateIdleState);
    document.addEventListener("visibilitychange", updateIdleState);
    // F12 splits the window into two clients.
    document.addEventListener("keydown", function (event) {
      if (event.key !== "F12") return;
      event.preventDefault();
      if (!event.repeat) send("split");
    }, true);

    // Extension point for optional scripts, such as the dev menu.
    document.dispatchEvent(new CustomEvent("nebula:ready", {
      detail: { titlebar: titlebar, createPopover: createPopover, showUpdate: window.__nebulaUpdate }
    }));
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", build, { once: true });
  else build();
})();
