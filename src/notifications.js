// While Nebula is locked, a notification only says that there is one. Discord's page keeps running
// behind the lock screen, so it still shows them.
(function () {
  "use strict";
  var Original = window.Notification;
  if (!Original) return;
  var isLocked = false;

  window.__nebulaLocked = function (isNowLocked) { isLocked = isNowLocked; };

  window.Notification = new Proxy(Original, {
    construct: function (target, values, newTarget) {
      if (!isLocked) return Reflect.construct(target, values, newTarget);
      var options = values[1] || {};
      return Reflect.construct(target, ["Nebula is locked", {
        body: "You have a new notification.",
        tag: options.tag,
        silent: options.silent
      }], newTarget);
    }
  });
})();
