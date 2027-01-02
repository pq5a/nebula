// Makes streams sharp sooner and tells Nebula while one is running.
// Runs before Discord, so every connection Discord opens goes through it.
(function () {
  "use strict";

  var host = location.hostname;
  if (host !== "discord.com" && !host.endsWith(".discord.com")) return;
  if (window.top !== window || window.__nebulaStreams || !window.RTCPeerConnection) return;
  window.__nebulaStreams = true;

  // Discord only gives the browser a highest bitrate. The browser then starts very low and drops
  // the picture to a fraction of its size, which takes many seconds to recover from.
  // Starting higher skips that, but floods a slow upload and makes the stream stutter. So it is
  // only done once an earlier stream has shown that the upload is fast enough.
  var START_KBPS = 1000;
  var FAST_UPLOAD_KBPS = 1800;
  var UPLOAD_KEY = "nebulaUploadKbps";
  var CHECK_MS = 2000;
  // A stream's first figures are low on any upload, as the browser only works its way up.
  var WARM_UP_MS = 10000;
  // How much of the estimate a stream has to use before that estimate can be too high.
  var FULL_USE = 0.8;
  // A connection that failed may still be repaired. One that Discord has dropped never is.
  var FAILED_MS = 30000;

  // Discord removes `localStorage` from the page later on.
  var storage = null;
  try { storage = window.localStorage; } catch (error) { storage = null; }
  var uploadKbps = Number(storage && storage.getItem(UPLOAD_KEY)) || 0;

  // Each connection with when it began to send video and when it failed, or 0.
  var connections = new Map();
  var checkTimer = 0;
  var wasLive = false;
  var wasInCall = false;

  function reportCall() {
    var isInCall = connections.size > 0;
    if (isInCall === wasInCall) return;
    wasInCall = isInCall;
    if (window.ipc) window.ipc.postMessage("call:" + (isInCall ? "on" : "off"));
  }

  // Discord's limit is never raised, so this only changes how a stream begins.
  function withStartBitrate(sdp) {
    if (uploadKbps < FAST_UPLOAD_KBPS) return sdp;
    return sdp.replace(/^a=fmtp:.*x-google-max-bitrate=(\d+).*$/gm, function (line, max) {
      if (line.indexOf("x-google-start-bitrate") >= 0) return line;
      return line.replace(/x-google-max-bitrate=\d+/, "$&;x-google-start-bitrate=" + Math.min(START_KBPS, Number(max)));
    });
  }

  function isLiveVideo(track) {
    return !!track && track.kind === "video" && track.readyState === "live";
  }

  function sendsVideo(connection) {
    return connection.getTransceivers().some(function (transceiver) {
      return /send/.test(transceiver.currentDirection) && isLiveVideo(transceiver.sender.track);
    });
  }

  // A track is muted until its first picture arrives.
  function receivesVideo(connection) {
    return connection.getTransceivers().some(function (transceiver) {
      var track = transceiver.receiver.track;
      return /recv/.test(transceiver.currentDirection) && isLiveVideo(track) && !track.muted;
    });
  }

  // Only which side of the limit it is on matters later, so a new number alone is not written.
  function saveUpload() {
    if (!storage) return;
    var saved = Number(storage.getItem(UPLOAD_KEY)) || 0;
    if ((saved >= FAST_UPLOAD_KBPS) !== (uploadKbps >= FAST_UPLOAD_KBPS)) storage.setItem(UPLOAD_KEY, String(uploadKbps));
  }

  // Whether the connection itself holds the stream back. A camera that sends little also gets a low
  // estimate, which says nothing about the upload.
  function isHeldBack(stats, estimate) {
    var isLimited = false;
    var wanted = 0;
    stats.forEach(function (stat) {
      if (stat.type !== "outbound-rtp" || stat.kind !== "video") return;
      isLimited = isLimited || stat.qualityLimitationReason === "bandwidth";
      wanted += stat.targetBitrate || 0;
    });
    return isLimited && wanted >= estimate * FULL_USE;
  }

  // A higher estimate always counts. A lower one only when the stream was held back by it, so a
  // connection that got worse is noticed too.
  function measureUpload(connection) {
    connection.getStats().then(function (stats) {
      stats.forEach(function (stat) {
        if (stat.type !== "candidate-pair" || !stat.nominated || !stat.availableOutgoingBitrate) return;
        var kbps = Math.round(stat.availableOutgoingBitrate / 1000);
        if (kbps < uploadKbps && !isHeldBack(stats, stat.availableOutgoingBitrate)) return;
        uploadKbps = kbps;
        saveUpload();
      });
    }).catch(function () { /* it closed meanwhile, or storage is full */ });
  }

  function check() {
    var now = performance.now();
    connections.forEach(function (times, connection) {
      times.failedAt = connection.connectionState === "failed" ? times.failedAt || now : 0;
      if (connection.signalingState === "closed" || (times.failedAt && now - times.failedAt >= FAILED_MS)) connections.delete(connection);
    });
    var open = Array.from(connections.keys());
    var sending = open.filter(sendsVideo);
    connections.forEach(function (times, connection) {
      times.sendingSince = sending.indexOf(connection) >= 0 ? times.sendingSince || now : 0;
      if (times.sendingSince && now - times.sendingSince >= WARM_UP_MS) measureUpload(connection);
    });
    var isLive = sending.length > 0 || open.some(receivesVideo);
    if (isLive !== wasLive) {
      wasLive = isLive;
      if (window.ipc) window.ipc.postMessage("streaming:" + (isLive ? "on" : "off"));
    }
    reportCall();
    if (!connections.size) {
      clearInterval(checkTimer);
      checkTimer = 0;
    }
  }

  var prototype = window.RTCPeerConnection.prototype;
  var nativeSetRemote = prototype.setRemoteDescription;

  prototype.setRemoteDescription = function (description) {
    var args = Array.from(arguments);
    try {
      if (description && description.sdp) {
        args[0] = { type: description.type, sdp: withStartBitrate(description.sdp) };
      }
      if (!connections.has(this)) connections.set(this, { sendingSince: 0, failedAt: 0 });
      reportCall();
      if (!checkTimer) checkTimer = setInterval(check, CHECK_MS);
    } catch (error) {
      args[0] = description;
    }
    return nativeSetRemote.apply(this, args);
  };
})();
