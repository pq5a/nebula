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

  // Discord removes `localStorage` from the page later on.
  var storage = null;
  try { storage = window.localStorage; } catch (error) { storage = null; }
  var uploadKbps = Number(storage && storage.getItem(UPLOAD_KEY)) || 0;

  var connections = new Set();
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

  // The newest estimate counts, so a connection that got worse is noticed too.
  function measureUpload(connection) {
    connection.getStats().then(function (stats) {
      stats.forEach(function (stat) {
        if (stat.type !== "candidate-pair" || !stat.nominated || !stat.availableOutgoingBitrate) return;
        uploadKbps = Math.round(stat.availableOutgoingBitrate / 1000);
        saveUpload();
      });
    }).catch(function () { /* it closed meanwhile, or storage is full */ });
  }

  function check() {
    connections.forEach(function (connection) {
      if (connection.signalingState === "closed") connections.delete(connection);
    });
    var sending = Array.from(connections).filter(sendsVideo);
    sending.forEach(measureUpload);
    var isLive = sending.length > 0 || Array.from(connections).some(receivesVideo);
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
      connections.add(this);
      reportCall();
      if (!checkTimer) checkTimer = setInterval(check, CHECK_MS);
    } catch (error) {
      args[0] = description;
    }
    return nativeSetRemote.apply(this, args);
  };
})();
