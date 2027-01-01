// Keeps a copy of what Vencord saved (settings, QuickCSS, themes and plugin data) with Nebula,
// and puts it back if the browser lost it. Runs before Vencord reads any of it.
// Nebula defines `window.__nebulaVencordSaved` (the copy as text, or null) before this runs.
(function () {
  "use strict";

  var saved = window.__nebulaVencordSaved;
  delete window.__nebulaVencordSaved;
  if (window.top !== window || location.origin !== "https://discord.com") return;

  var SETTINGS_KEY = "VencordSettings";
  // Says which copy the browser's settings belong to, so the newer one of the two is used.
  var STAMP_KEY = "NebulaVencordStamp";
  // Kept with the plugin data. Says which copy that data was last saved to.
  var MARK_KEY = "NebulaStoresStamp";
  // Settings the browser had no room for, while this view is open.
  var HELD_KEY = "NebulaVencordHeld";
  var SETTINGS_INTERVAL = 1000;
  var STORES_INTERVAL = 30000;
  // Settings are saved at once, but not more often than this.
  var SETTINGS_REST = 100;
  // Reading whole stores takes longer, so those wait for more changes and get a longer rest.
  var STORES_DELAY = 500;
  var STORES_REST = 3000;
  var FLUSH_LIMIT = 2000;
  var MAX_LENGTH = 8 * 1024 * 1024;
  var TAG = "$nebula";

  // Discord removes both of these from the page later on.
  var storage = null;
  var session = null;
  try {
    storage = window.localStorage;
    session = window.sessionStorage;
  } catch (error) { storage = null; }
  if (!storage || !session || !window.ipc) return;

  try { saved = JSON.parse(saved); } catch (error) { saved = null; }

  var isStopped = false;
  var stamp = Math.max(Number(storage.getItem(STAMP_KEY)) || 0, (saved && saved.stamp) || 0);

  // Plugins may store values JSON has no word for. Anything else throws, and is left out.
  function encode(value) {
    if (value === null || typeof value === "string" || typeof value === "boolean") return value;
    if (typeof value === "number" && isFinite(value)) return value;
    if (Array.isArray(value)) return value.map(encode);
    var kind = Object.prototype.toString.call(value);
    if (kind === "[object Map]") return tagged("map", Array.from(value).map(encode));
    if (kind === "[object Set]") return tagged("set", Array.from(value).map(encode));
    if (kind === "[object Date]") return tagged("date", value.getTime());
    if (kind !== "[object Object]" || TAG in value) throw new TypeError("cannot be saved");
    var result = {};
    Object.keys(value).forEach(function (key) {
      if (value[key] !== undefined) result[key] = encode(value[key]);
    });
    return result;
  }

  function tagged(kind, value) {
    var result = { value: value };
    result[TAG] = kind;
    return result;
  }

  function decode(value) {
    if (value === null || typeof value !== "object") return value;
    if (Array.isArray(value)) return value.map(decode);
    if (value[TAG] === "map") return new Map(value.value.map(decode));
    if (value[TAG] === "set") return new Set(value.value.map(decode));
    if (value[TAG] === "date") return new Date(value.value);
    var result = {};
    Object.keys(value).forEach(function (key) { result[key] = decode(value[key]); });
    return result;
  }

  // Opens a database the way Vencord does. Vencord opens it after this, so what is put back
  // here is always there before Vencord reads it.
  function openStore(database, name) {
    var store = { database: database, name: name, db: null, isOpening: false, waiting: [] };
    connect(store);
    return store;
  }

  function connect(store) {
    store.isOpening = true;
    function finish(db) {
      store.db = db;
      store.isOpening = false;
      store.waiting.splice(0).forEach(function (use) { use(); });
    }
    try {
      var request = indexedDB.open(store.database);
      request.onupgradeneeded = function () { request.result.createObjectStore(store.name); };
      request.onsuccess = function () {
        var db = request.result;
        // Without this, clearing the browser data would wait for this page.
        db.onversionchange = function () { db.close(); store.db = null; };
        // The browser can close it by itself. It is opened again when it is next needed.
        db.onclose = function () { store.db = null; };
        finish(db);
      };
      request.onerror = function () { finish(null); };
    } catch (error) {
      setTimeout(finish, 0, null);
    }
  }

  // Runs `use` once the store is open, or could not be opened. `use` fails in that case.
  function whenOpen(store, use) {
    if (store.db) return use();
    store.waiting.push(use);
    if (!store.isOpening) connect(store);
  }

  function objectStore(store, mode) {
    return store.db.transaction(store.name, mode).objectStore(store.name);
  }

  var isOwnWrite = false;

  // Writes without setting off another save.
  function writeOwn(write) {
    isOwnWrite = true;
    try { write(); } finally { isOwnWrite = false; }
  }

  function putAll(target, entries) {
    writeOwn(function () {
      Object.keys(entries || {}).forEach(function (key) { target.put(decode(entries[key]), key); });
    });
  }

  // Calls back with every entry that can be saved, or null if the store cannot be read.
  // `inside` gets the entries first, while the transaction they were read in is still open.
  function readStore(store, mode, inside, done) {
    var isDone = false;
    function finish(entries) {
      if (isDone) return;
      isDone = true;
      done(entries);
    }
    whenOpen(store, function () {
      try {
        var source = objectStore(store, mode);
        var entries = {};
        var keys = source.getAllKeys();
        var values = source.getAll();
        values.onsuccess = function () {
          keys.result.forEach(function (key, index) {
            if (typeof key !== "string" || key === MARK_KEY) return;
            try { entries[key] = encode(values.result[index]); } catch (error) { /* left out */ }
          });
          if (inside) inside(entries, source);
        };
        source.transaction.onabort = function () { finish(null); };
        source.transaction.oncomplete = function () { finish(entries); };
      } catch (error) {
        store.db = null;
        finish(null);
      }
    });
  }

  var themes = openStore("VencordThemes", "VencordThemeData");
  var data = openStore("VencordData", "VencordStore");
  var lastStores = "";

  function fail(error) {
    console.error("Nebula could not put back Vencord's data:", error);
  }

  // Puts the copy's themes and plugin data back if the browser lost them. The mark says which copy
  // the browser's data was last saved to. It is written together with reading that data, so data
  // with the copy's mark or a newer one is never older than the copy.
  function restoreStores() {
    if (!saved || (!saved.themes && !saved.data)) return;
    var savedMark = Number(saved.storesStamp) || 0;
    whenOpen(data, function () {
      try {
        var target = objectStore(data, "readwrite");
        var mark = target.get(MARK_KEY);
        var count = target.count();
        count.onsuccess = function () {
          var isKept = mark.result === undefined
            // Copies made before there were marks only fill what is empty.
            ? !savedMark && count.result > 0
            : mark.result >= savedMark;
          if (!isKept) {
            putAll(target, saved.data);
            if (savedMark) writeOwn(function () { target.put(savedMark, MARK_KEY); });
          }
          if (!isKept || !savedMark) restoreThemes(!isKept && savedMark > 0);
        };
      } catch (error) {
        fail(error);
      }
    });
  }

  function restoreThemes(replacesAll) {
    if (!saved.themes) return;
    whenOpen(themes, function () {
      try {
        var target = objectStore(themes, "readwrite");
        var count = target.count();
        count.onsuccess = function () {
          if (count.result && !replacesAll) return;
          writeOwn(function () { target.clear(); });
          putAll(target, saved.themes);
        };
      } catch (error) {
        fail(error);
      }
    });
  }

  // ---------------------------------------------------------------- settings

  var setItem = Storage.prototype.setItem;
  var getItem = Storage.prototype.getItem;
  // Settings the browser refused to store, such as when Discord filled its storage.
  var held = null;
  // What Vencord has in memory, as it last read or wrote it.
  var known = null;
  var lastSent = saved && typeof saved.settings === "string" ? saved.settings : null;

  function readSettings() {
    return held !== null ? held : getItem.call(storage, SETTINGS_KEY);
  }

  function writeSettings(settings) {
    try {
      setItem.call(storage, SETTINGS_KEY, settings);
      if (held !== null) session.removeItem(HELD_KEY);
      held = null;
    } catch (error) {
      held = settings;
      // Has room of its own, and lasts until the view is closed.
      try { setItem.call(session, HELD_KEY, settings); } catch (full) { /* in memory */ }
      console.error("The browser could not store Vencord's settings, so Nebula keeps them:", error);
    }
  }

  function storedStamp() {
    return Number(getItem.call(storage, STAMP_KEY)) || 0;
  }

  // The stamp says the browser has these settings, so it must not be there when it does not.
  function writeStamp() {
    if (held !== null) return;
    try { setItem.call(storage, STAMP_KEY, String(stamp)); } catch (error) { /* the copy counts */ }
  }

  // Vencord starts over from its defaults when it cannot read its settings.
  function isReadable(settings) {
    try {
      var plugins = JSON.parse(settings).plugins;
      return !!plugins && typeof plugins === "object";
    } catch (error) {
      return false;
    }
  }

  function restoreSettings() {
    // This page was reloaded after the browser refused to store them. Nothing newer exists.
    held = getItem.call(session, HELD_KEY);
    if (held !== null) return writeSettings(held);
    if (!saved || typeof saved.settings !== "string") return;
    var isCurrent = storedStamp() >= saved.stamp &&
      (isReadable(readSettings()) || !isReadable(saved.settings));
    if (isCurrent) return;
    writeSettings(saved.settings);
    writeStamp();
  }

  function isObject(value) {
    return value !== null && typeof value === "object" && !Array.isArray(value);
  }

  function has(object, key) {
    return Object.prototype.hasOwnProperty.call(object, key);
  }

  // Makes the changes that lead from `before` to `after` in `target`, and leaves the rest alone.
  function applyChanges(before, after, target) {
    Object.keys(before).forEach(function (key) {
      if (!has(after, key)) delete target[key];
    });
    Object.keys(after).forEach(function (key) {
      var old = has(before, key) ? before[key] : undefined;
      var value = after[key];
      if (JSON.stringify(old) === JSON.stringify(value)) return;
      if (isObject(value) && has(target, key) && isObject(target[key])) {
        applyChanges(isObject(old) ? old : {}, value, target[key]);
      } else {
        target[key] = value;
      }
    });
  }

  // Every window has its own Vencord, which writes all settings from its own memory. Only what
  // this one changed may be written, or it would undo what was changed in another window.
  function mergeSettings(settings) {
    var stored = readSettings();
    if (stored === null || known === null || stored === known) return settings;
    try {
      var merged = JSON.parse(stored);
      applyChanges(JSON.parse(known), JSON.parse(settings), merged);
      return JSON.stringify(merged);
    } catch (error) {
      return settings;
    }
  }

  // Tells this window's Vencord what was changed in another one.
  function adoptSettings() {
    var stored = readSettings();
    if (stored === null || stored === known) return;
    try {
      var live = window.Vencord && window.Vencord.PlainSettings;
      if (!live || known === null) return;
      applyChanges(JSON.parse(known), JSON.parse(stored), live);
      known = stored;
    } catch (error) { /* merged when this window saves */ }
  }

  function onVencordSaves(settings) {
    var merged = mergeSettings(settings);
    known = settings;
    writeSettings(merged);
    if (merged !== settings) adoptSettings();
    sendSettingsSoon();
  }

  // Signing out of Discord clears its storage, and Vencord's settings with it.
  function putBackSettings() {
    if (isStopped || lastSent === null || readSettings() !== null) return;
    writeSettings(lastSent);
    writeStamp();
  }

  // ---------------------------------------------------------------- handing it to Nebula

  function send(copy) {
    stamp = Math.max(Date.now(), stamp + 1, storedStamp() + 1);
    copy.stamp = stamp;
    copy.settings = lastSent = readSettings();
    writeStamp();
    window.ipc.postMessage("vencord-data:" + JSON.stringify(copy));
  }

  var settingsTimer = 0;
  var settingsSentAt = 0;

  function checkSettings() {
    clearTimeout(settingsTimer);
    settingsTimer = 0;
    if (isStopped) return;
    putBackSettings();
    var settings = readSettings();
    if (settings === null || settings === lastSent) return;
    settingsSentAt = Date.now();
    send({});
  }

  // The first change is sent at once. More of them in a row, like from a slider, share a message.
  function sendSettingsSoon() {
    if (settingsTimer) return;
    var rest = settingsSentAt + SETTINGS_REST - Date.now();
    if (rest <= 0 || rest > SETTINGS_REST) checkSettings();
    else settingsTimer = setTimeout(checkSettings, rest);
  }

  // Leaves out the largest entries if all of them together are too much.
  function fitting(entries, budget) {
    var sizes = {};
    var result = {};
    Object.keys(entries).forEach(function (key) {
      sizes[key] = key.length + JSON.stringify(entries[key]).length;
    });
    Object.keys(entries)
      .sort(function (a, b) { return sizes[a] - sizes[b]; })
      .forEach(function (key) {
        budget -= sizes[key];
        if (budget >= 0) result[key] = entries[key];
      });
    return result;
  }

  var storesTimer = 0;
  var storesCheckedAt = 0;

  function checkStores(done) {
    clearTimeout(storesTimer);
    storesTimer = 0;
    storesCheckedAt = Date.now();
    readStore(themes, "readonly", null, function (themeEntries) {
      var text = null;
      var mark = 0;
      readStore(data, "readwrite", function (dataEntries, target) {
        text = JSON.stringify([themeEntries, dataEntries]);
        if (isStopped || !themeEntries || text === lastStores || readSettings() === null) return;
        mark = Math.max(Date.now(), stamp + 1, storedStamp() + 1);
        writeOwn(function () { target.put(mark, MARK_KEY); });
      }, function (dataEntries) {
        if (mark && dataEntries && !isStopped) {
          lastStores = text;
          send({
            storesStamp: mark,
            themes: fitting(themeEntries, MAX_LENGTH / 2),
            data: fitting(dataEntries, MAX_LENGTH / 2)
          });
        }
        if (done) done();
      });
    });
  }

  // Runs `after` each time the page calls one of these methods.
  function follow(prototype, names, after) {
    names.forEach(function (name) {
      var original = prototype[name];
      prototype[name] = function () {
        var result = original.apply(this, arguments);
        try { after(this, arguments[0]); } catch (error) { /* the page's own call went through */ }
        return result;
      };
    });
  }

  // Waiting for the next look would miss what changed just before Nebula closes or updates.
  function followChanges() {
    Storage.prototype.setItem = function (key, value) {
      if (this !== storage || key !== SETTINGS_KEY || isStopped) return setItem.apply(this, arguments);
      onVencordSaves(String(value));
    };
    Storage.prototype.getItem = function (key) {
      if (this === storage && key === SETTINGS_KEY && held !== null) return held;
      return getItem.apply(this, arguments);
    };
    follow(Storage.prototype, ["removeItem", "clear"], putBackSettings);
    // Another window, or a frame Discord made to reach its storage, changed it.
    window.addEventListener("storage", function (event) {
      if (isStopped || (event.key !== null && event.key !== SETTINGS_KEY)) return;
      putBackSettings();
      adoptSettings();
    });
    follow(IDBObjectStore.prototype, ["put", "add", "delete", "clear"], function (target) {
      if (isOwnWrite || storesTimer) return;
      if (target.name !== themes.name && target.name !== data.name) return;
      var rest = storesCheckedAt + STORES_REST - Date.now();
      storesTimer = setTimeout(checkStores, Math.max(STORES_DELAY, rest));
    });
  }

  restoreSettings();
  restoreStores();
  known = readSettings();
  followChanges();
  checkSettings();
  checkStores();
  setInterval(checkSettings, SETTINGS_INTERVAL);
  setInterval(checkStores, STORES_INTERVAL);
  window.addEventListener("pagehide", checkSettings);

  // Hands over everything there is, and calls back when that is done.
  window.__nebulaVencordFlush = function (done) {
    var timer = setTimeout(finish, FLUSH_LIMIT);
    function finish() {
      clearTimeout(timer);
      if (done) done();
      done = null;
    }
    checkSettings();
    checkStores(finish);
  };

  // Called before Nebula clears the browser data, so an emptied store is never saved.
  window.__nebulaVencordStop = function () { isStopped = true; };
})();
