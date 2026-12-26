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
  var SETTINGS_INTERVAL = 1000;
  var STORES_INTERVAL = 30000;
  var MAX_LENGTH = 8 * 1024 * 1024;
  var TAG = "$nebula";

  // Discord removes `localStorage` from the page later on.
  var storage = null;
  try { storage = window.localStorage; } catch (error) { storage = null; }
  if (!storage || !window.ipc) return;

  try { saved = JSON.parse(saved); } catch (error) { saved = null; }

  var isStopped = false;
  var lastSettings = null;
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
    var store = { db: null, name: name, waiting: [] };
    var request = indexedDB.open(database);
    request.onupgradeneeded = function () { request.result.createObjectStore(name); };
    request.onsuccess = function () {
      store.db = request.result;
      // Without this, clearing the browser data would wait for this page.
      store.db.onversionchange = function () { store.db.close(); };
      store.waiting.forEach(function (use) { use(); });
    };
    request.onerror = function () { store.waiting.forEach(function (use) { use(); }); };
    return store;
  }

  function whenOpen(store, use) {
    if (store.db) use();
    else store.waiting.push(use);
  }

  function fillStore(store, entries, clearsFirst) {
    whenOpen(store, function () {
      try {
        var target = store.db.transaction(store.name, "readwrite").objectStore(store.name);
        if (clearsFirst) target.clear();
        Object.keys(entries).forEach(function (key) { target.put(decode(entries[key]), key); });
      } catch (error) {
        console.error("Nebula could not put back Vencord's data:", error);
      }
    });
  }

  // Calls back with every entry that can be saved, or null if the store cannot be read.
  function readStore(store, done) {
    whenOpen(store, function () {
      try {
        var transaction = store.db.transaction(store.name, "readonly");
        var source = transaction.objectStore(store.name);
        var keys = source.getAllKeys();
        var values = source.getAll();
        transaction.onabort = function () { done(null); };
        transaction.oncomplete = function () {
          var entries = {};
          keys.result.forEach(function (key, index) {
            if (typeof key !== "string") return;
            try { entries[key] = encode(values.result[index]); } catch (error) { /* left out */ }
          });
          done(entries);
        };
      } catch (error) {
        done(null);
      }
    });
  }

  var themes = openStore("VencordThemes", "VencordThemeData");
  var data = openStore("VencordData", "VencordStore");
  var stores = { themes: saved && saved.themes, data: saved && saved.data };
  var lastStores = "";

  function restore() {
    if (!saved || typeof saved.settings !== "string") return;
    var isCurrent = storage.getItem(SETTINGS_KEY) !== null &&
      (Number(storage.getItem(STAMP_KEY)) || 0) >= saved.stamp;
    if (isCurrent) return;
    try {
      storage.setItem(SETTINGS_KEY, saved.settings);
      storage.setItem(STAMP_KEY, String(saved.stamp));
    } catch (error) {
      console.error("Nebula could not put back Vencord's settings:", error);
    }
    if (saved.themes) fillStore(themes, saved.themes, true);
    // Not emptied first, as the copy leaves out what it could not hold.
    if (saved.data) fillStore(data, saved.data, false);
  }

  function save(settings) {
    var next = Math.max(Date.now(), stamp + 1);
    var copy = { stamp: next, settings: settings };
    if (stores.themes) copy.themes = stores.themes;
    if (stores.data) copy.data = stores.data;
    var text = JSON.stringify(copy);
    if (text.length > MAX_LENGTH) {
      delete copy.data;
      text = JSON.stringify(copy);
    }
    stamp = next;
    lastSettings = settings;
    try { storage.setItem(STAMP_KEY, String(next)); } catch (error) { /* the copy still counts */ }
    window.ipc.postMessage("vencord-data:" + text);
  }

  // Signing out of Discord clears its storage, and Vencord's settings with it.
  function putBackSettings() {
    if (isStopped || lastSettings === null || storage.getItem(SETTINGS_KEY) !== null) return;
    storage.setItem(SETTINGS_KEY, lastSettings);
    storage.setItem(STAMP_KEY, String(stamp));
  }

  function checkSettings() {
    if (isStopped) return;
    putBackSettings();
    var settings = storage.getItem(SETTINGS_KEY);
    if (settings !== null && settings !== lastSettings) save(settings);
  }

  function checkStores(done) {
    readStore(themes, function (themeEntries) {
      readStore(data, function (dataEntries) {
        if (isStopped) return;
        if (themeEntries) stores.themes = themeEntries;
        if (dataEntries) stores.data = dataEntries;
        var text = JSON.stringify(stores);
        var settings = storage.getItem(SETTINGS_KEY);
        if (text !== lastStores && settings !== null) {
          lastStores = text;
          save(settings);
        }
        if (done) done();
      });
    });
  }

  restore();
  // Nothing is saved before the stores were read once, so a copy never misses them.
  checkStores(function () {
    checkSettings();
    setInterval(checkSettings, SETTINGS_INTERVAL);
    setInterval(checkStores, STORES_INTERVAL);
    window.addEventListener("pagehide", checkSettings);
  });

  // Called before Nebula clears the browser data, so an emptied store is never saved.
  window.__nebulaVencordStop = function () { isStopped = true; };
})();
