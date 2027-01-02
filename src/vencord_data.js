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
  // A change is saved at once, but not more often than this, as each save writes the whole copy.
  var SETTINGS_REST = 1000;
  // How long another window gets to save what it changed, before this one does it.
  var OTHERS_REST = 2 * SETTINGS_REST;
  // Reading whole stores takes longer, so those wait for more changes and get a longer rest.
  var STORES_DELAY = 500;
  var STORES_REST = 3000;
  var FLUSH_LIMIT = 2000;
  // How long Nebula gets to say whether it has a newer copy than the one given to this page.
  var ANSWER_LIMIT = 2000;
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
  // Nothing is saved until the copy is back, or what is missing would replace it.
  var isReady = false;
  // Set if the themes or plugin data could not be put back. The copy is then the only good one.
  var isCopyKept = false;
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

  // Calls back with every entry that can be saved and the names of the others, or null if the
  // store cannot be read.
  // `inside` gets the entries first, while the transaction they were read in is still open.
  function readStore(store, mode, inside, done) {
    var isDone = false;
    function finish(result) {
      if (isDone) return;
      isDone = true;
      done(result);
    }
    whenOpen(store, function () {
      try {
        var source = objectStore(store, mode);
        var result = { entries: {}, leftOut: [] };
        var keys = source.getAllKeys();
        var values = source.getAll();
        values.onsuccess = function () {
          keys.result.forEach(function (key, index) {
            if (typeof key !== "string" || key === MARK_KEY) return;
            try {
              result.entries[key] = encode(values.result[index]);
            } catch (error) {
              result.leftOut.push(key);
            }
          });
          if (inside) inside(result, source);
        };
        source.transaction.onabort = function () { finish(null); };
        source.transaction.oncomplete = function () { finish(result); };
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

  // What the copy does not have because it could not be saved, or null if the copy does not say.
  // The stamp tells whether it belongs to these entries, as older versions do not update it.
  function leftOutOf(copy) {
    var leftOut = copy.leftOut;
    if (!leftOut || leftOut.stamp !== copy.storesStamp) return null;
    return Array.isArray(leftOut.themes) && Array.isArray(leftOut.data) ? leftOut : null;
  }

  // Puts `entries` in place of what the store has. Entries the copy does not know stay.
  function replaceAll(target, entries, leftOut) {
    var keys = target.getAllKeys();
    keys.onsuccess = function () {
      writeOwn(function () {
        keys.result.forEach(function (key) {
          if (typeof key !== "string" || key === MARK_KEY || has(entries, key)) return;
          if (leftOut && leftOut.indexOf(key) < 0) target.delete(key);
        });
      });
      putAll(target, entries);
    };
  }

  // Runs `use` with the store, and `done` once all of that is written or failed.
  function change(store, use, done) {
    var isDone = false;
    function finish(error) {
      if (isDone) return;
      isDone = true;
      if (error) fail(error);
      done(!error);
    }
    whenOpen(store, function () {
      try {
        var target = objectStore(store, "readwrite");
        target.transaction.oncomplete = function () { finish(null); };
        target.transaction.onabort = function () {
          finish(target.transaction.error || new Error("the change was undone"));
        };
        use(target);
      } catch (error) {
        finish(error);
      }
    });
  }

  // Puts the copy's themes and plugin data back if the browser lost them. The mark says which copy
  // the browser's data was last saved to. It is written together with reading that data, so data
  // with the copy's mark or a newer one is never older than the copy.
  // Calls back with whether anything was put back, and whether all of it worked.
  function restoreStores(copy, done) {
    if (!copy || (!copy.themes && !copy.data)) return done(false, true);
    var savedMark = Number(copy.storesStamp) || 0;
    var leftOut = leftOutOf(copy);
    var plan = null;
    var waiting = 2;
    var isFine = true;
    function finish(worked) {
      isFine = isFine && worked;
      if (!--waiting) done(!!plan && plan !== "keep", isFine);
    }
    change(data, function (target) {
      var mark = target.get(MARK_KEY);
      var count = target.count();
      count.onsuccess = function () {
        // Copies made before there were marks only fill what is empty.
        if (mark.result !== undefined) plan = mark.result < savedMark ? "replace" : "keep";
        else if (savedMark) plan = "replace";
        else plan = count.result > 0 ? "keep" : "fill";
        if (!savedMark && plan === "keep") plan = "fill themes";
        if (plan === "replace" || plan === "fill") {
          replaceAll(target, copy.data || {}, leftOut && leftOut.data);
        }
      };
    }, function (worked) {
      plan = plan || "keep";
      finish(worked);
    });
    change(themes, function (target) {
      // Keeps the store to itself until the plan is known. Vencord would read it too early.
      (function wait() {
        var count = target.count();
        count.onsuccess = function () {
          if (!plan) return wait();
          if (!copy.themes || plan === "keep" || (plan !== "replace" && count.result)) return;
          replaceAll(target, copy.themes, leftOut && leftOut.themes);
        };
      })();
    }, finish);
  }

  // Says that the browser has everything the copy has. Both stores must be written by then.
  function markStores(copy, done) {
    var savedMark = Number(copy.storesStamp) || 0;
    if (!savedMark) return done(true);
    change(data, function (target) {
      var mark = target.get(MARK_KEY);
      mark.onsuccess = function () {
        if (mark.result >= savedMark) return;
        writeOwn(function () { target.put(savedMark, MARK_KEY); });
      };
    }, done);
  }

  // ---------------------------------------------------------------- settings

  var setItem = Storage.prototype.setItem;
  var getItem = Storage.prototype.getItem;
  // Settings the browser refused to store, such as when Discord filled its storage.
  var held = null;
  // What Vencord has in memory, as it last read or wrote it.
  var known = null;
  // What the copy has by now, whichever window sent it.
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
    if (held !== null || !isReady) return;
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

  // Returns whether the copy's settings were put back.
  function restoreSettings(copy) {
    if (held === null) held = getItem.call(session, HELD_KEY);
    // This page was reloaded after the browser refused to store them. Nothing newer exists.
    if (held !== null) {
      writeSettings(held);
      return false;
    }
    if (!copy || typeof copy.settings !== "string") return false;
    var isCurrent = storedStamp() >= copy.stamp &&
      (isReadable(readSettings()) || !isReadable(copy.settings));
    if (isCurrent) return false;
    writeSettings(copy.settings);
    return true;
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
    othersChangedAt = 0;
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
  var othersChangedAt = 0;

  function checkSettings() {
    clearTimeout(settingsTimer);
    settingsTimer = 0;
    if (isStopped) return;
    putBackSettings();
    if (!isReady) return;
    var settings = readSettings();
    if (settings === null || settings === lastSent) return;
    // The window that made the change saves it.
    if (Math.abs(Date.now() - othersChangedAt) < OTHERS_REST) return;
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
  function fitting(store) {
    var sizes = {};
    var budget = MAX_LENGTH / 2;
    var fits = {};
    Object.keys(store.entries).forEach(function (key) {
      sizes[key] = key.length + JSON.stringify(store.entries[key]).length;
    });
    Object.keys(sizes)
      .sort(function (a, b) { return sizes[a] - sizes[b]; })
      .forEach(function (key) {
        budget -= sizes[key];
        fits[key] = budget >= 0;
      });
    var result = { entries: {}, leftOut: store.leftOut.slice() };
    Object.keys(fits).forEach(function (key) {
      if (fits[key]) result.entries[key] = store.entries[key];
      else result.leftOut.push(key);
    });
    return result;
  }

  function sorted(key, part) {
    if (!isObject(part)) return part;
    var result = {};
    Object.keys(part).sort().forEach(function (name) { result[name] = part[name]; });
    return result;
  }

  // With `sorted`, the text is the same whatever order the entries are in.
  function storesText(copy, order) {
    var leftOut = copy.leftOut;
    return JSON.stringify([copy.themes || {}, copy.data || {}, leftOut.themes, leftOut.data], order);
  }

  // Calls back with what the copy should have, or null if that cannot be read.
  function readStores(mode, inside, done) {
    readStore(themes, "readonly", null, function (themeStore) {
      var copy = null;
      readStore(data, mode, function (dataStore, target) {
        if (!themeStore) return;
        var fittingThemes = fitting(themeStore);
        var fittingData = fitting(dataStore);
        copy = {
          themes: fittingThemes.entries,
          data: fittingData.entries,
          leftOut: { themes: fittingThemes.leftOut, data: fittingData.leftOut }
        };
        if (inside) inside(copy, target);
      }, function (dataStore) { done(dataStore && copy); });
    });
  }

  var lastLeftOut = "";

  function reportLeftOut(leftOut) {
    var names = leftOut.themes.concat(leftOut.data).join(", ");
    if (names && names !== lastLeftOut) {
      console.warn("Nebula's copy of Vencord's data leaves these out, as they are too large or of a kind it cannot save:", names);
    }
    lastLeftOut = names;
  }

  var storesTimer = 0;
  var storesCheckedAt = 0;
  // What the copy held when the page opened, until the stores are first looked at.
  var startingStores = null;

  function checkStores(done) {
    clearTimeout(storesTimer);
    storesTimer = 0;
    storesCheckedAt = Date.now();
    function finish() {
      if (done) done();
    }
    function isNew(copy) {
      if (isStopped || !isReady || isCopyKept || !copy || readSettings() === null) return false;
      var text = storesText(copy);
      if (startingStores !== null && storesText(copy, sorted) === startingStores) lastStores = text;
      startingStores = null;
      return text !== lastStores;
    }
    readStores("readonly", null, function (found) {
      if (!isNew(found)) return finish();
      // Read again together with writing the mark, so nothing can change in between.
      readStores("readwrite", function (copy, target) {
        if (!isNew(copy)) return;
        copy.storesStamp = Math.max(Date.now(), stamp + 1, storedStamp() + 1);
        writeOwn(function () { target.put(copy.storesStamp, MARK_KEY); });
      }, function (copy) {
        if (copy && copy.storesStamp && !isStopped) {
          lastStores = storesText(copy);
          reportLeftOut(copy.leftOut);
          copy.leftOut.stamp = copy.storesStamp;
          send(copy);
        }
        finish();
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
      if (isStopped) return;
      if (event.key === STAMP_KEY && event.newValue !== null && isReady) {
        // That window just saved them.
        if (readSettings() !== null) lastSent = readSettings();
        othersChangedAt = 0;
      }
      if (event.key !== null && event.key !== SETTINGS_KEY) return;
      othersChangedAt = Date.now();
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

  // ---------------------------------------------------------------- starting

  // The page gets its copy when its view is made, and the same one again when it is reloaded. So
  // if something had to be put back, Nebula is asked for the newest copy before anything is saved.
  function askForNewest(done) {
    var timer = setTimeout(finish, ANSWER_LIMIT, null);
    function finish(text) {
      clearTimeout(timer);
      delete window.__nebulaVencordCopy;
      var copy = null;
      try { copy = JSON.parse(text); } catch (error) { /* goes on with what there is */ }
      done(copy);
    }
    window.__nebulaVencordCopy = finish;
    window.ipc.postMessage("vencord-copy");
  }

  function isNewer(copy) {
    if (!copy || typeof copy.settings !== "string") return false;
    return copy.stamp > ((saved && saved.stamp) || 0) ||
      copy.storesStamp > ((saved && saved.storesStamp) || 0);
  }

  // Says that the browser has all of `copy`, and starts saving changes.
  function start(copy, hasRestored, isFine, done) {
    function finish(worked) {
      isCopyKept = !worked;
      isReady = true;
      if (hasRestored) writeStamp();
      // What the copy already has is not sent again.
      if (worked && copy && leftOutOf(copy)) startingStores = storesText(copy, sorted);
      saved = null;
      checkSettings();
      checkStores();
      whenReady.splice(0).forEach(function (use) { use(); });
      if (done) done();
    }
    if (hasRestored && isFine) markStores(copy, finish);
    else finish(isFine);
  }

  // Puts back a newer copy than the page was given. Vencord has read the older one by now, so the
  // page is loaded again, which then finds everything in place.
  function restoreNewest(copy) {
    stamp = Math.max(stamp, copy.stamp);
    restoreSettings(copy);
    lastSent = copy.settings;
    adoptSettings();
    restoreStores(copy, function (hasRestored, isFine) {
      start(copy, true, isFine, function () {
        if (!isCopyKept && storedStamp() >= copy.stamp) location.reload();
      });
    });
  }

  var whenReady = [];
  var hasRestoredSettings = restoreSettings(saved);
  known = readSettings();
  followChanges();
  restoreStores(saved, function (hasRestoredStores, isFine) {
    var hasRestored = hasRestoredSettings || hasRestoredStores;
    if (!hasRestored) return start(saved, false, isFine);
    askForNewest(function (newest) {
      if (isNewer(newest) && !isStopped) restoreNewest(newest);
      else start(saved, true, isFine);
    });
  });
  setInterval(checkSettings, SETTINGS_INTERVAL);
  setInterval(checkStores, STORES_INTERVAL);

  function saveSettingsNow() {
    othersChangedAt = 0;
    checkSettings();
  }

  window.addEventListener("pagehide", saveSettingsNow);

  // Hands over everything there is, and calls back when that is done.
  // Both are read-only, so no other script can take their place.
  Object.defineProperty(window, "__nebulaVencordFlush", { value: function (done) {
    var timer = setTimeout(finish, FLUSH_LIMIT);
    function finish() {
      clearTimeout(timer);
      if (done) done();
      done = null;
    }
    function flush() {
      saveSettingsNow();
      checkStores(finish);
    }
    if (isReady) flush();
    else whenReady.push(flush);
  } });

  // Called before Nebula clears the browser data, so an emptied store is never saved.
  Object.defineProperty(window, "__nebulaVencordStop", { value: function () { isStopped = true; } });
})();
