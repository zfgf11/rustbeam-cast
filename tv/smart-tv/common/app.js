(function () {
  'use strict';

  var STORAGE_KEY_HOST = 'rustbeam.smarttv.lastHost';
  var HUD_AUTO_HIDE_MS = 4500;
  var AUDIO_SAMPLE_RATE = 48000;

  var connectScreen = document.getElementById('connectScreen');
  var playerScreen = document.getElementById('playerScreen');
  var hostInput = document.getElementById('hostInput');
  var pinInput = document.getElementById('pinInput');
  var connectBtn = document.getElementById('connectBtn');
  var clearHostBtn = document.getElementById('clearHostBtn');
  var statusBar = document.getElementById('statusBar');

  var canvas = document.getElementById('videoCanvas');
  var ctx = canvas.getContext('2d');
  var mseVideo = document.getElementById('mseVideo');
  var playerHud = document.getElementById('playerHud');
  var streamStatus = document.getElementById('streamStatus');
  var muteBtn = document.getElementById('muteBtn');
  var disconnectBtn = document.getElementById('disconnectBtn');
  var playerError = document.getElementById('playerError');

  var connectItems = [hostInput, pinInput, connectBtn, clearHostBtn];
  var playerItems = [muteBtn, disconnectBtn];

  var ws = null;
  var decoder = null;
  var mse = null;
  var sourceBuffer = null;
  var mseObjectUrl = null;
  var mseQueue = [];
  var mseInited = false;
  var mseSeq = 1;
  var mseDts = 0;

  var audioCtx = null;
  var nextAudioTime = 0;
  var muted = false;

  var isPlayerActive = false;
  var isConnecting = false;
  var manualDisconnect = false;
  var seenKey = false;
  var frameCount = 0;
  var lastFpsTick = 0;
  var hudTimer = null;
  var decoderRetryTimer = null;
  var focusIndex = 0;

  function loadSavedHost() {
    try {
      var saved = window.localStorage.getItem(STORAGE_KEY_HOST);
      if (saved) {
        hostInput.value = saved;
      }
    } catch (e) {
      // Ignore storage errors on restricted TV environments
    }
  }

  function saveHost(value) {
    try {
      window.localStorage.setItem(STORAGE_KEY_HOST, value);
    } catch (e) {
      // Ignore storage errors
    }
  }

  function clearSavedHost() {
    try {
      window.localStorage.removeItem(STORAGE_KEY_HOST);
    } catch (e) {
      // Ignore storage errors
    }
    hostInput.value = '';
    setStatus('Saved host cleared.', 'normal');
    setFocus(0);
  }

  function setStatus(message, kind) {
    statusBar.textContent = message;
    statusBar.className = 'status-bar';
    if (kind === 'error') {
      statusBar.className += ' is-error';
    } else if (kind === 'success') {
      statusBar.className += ' is-success';
    }
  }

  function setPlayerError(message) {
    if (!message) {
      playerError.textContent = '';
      playerError.className = 'player-error';
      return;
    }
    playerError.textContent = message;
    playerError.className = 'player-error is-visible';
  }

  function showHudTemporarily() {
    playerHud.className = 'player-hud';
    if (hudTimer) {
      clearTimeout(hudTimer);
    }
    hudTimer = setTimeout(function () {
      if (isPlayerActive) {
        playerHud.className = 'player-hud is-hidden';
      }
    }, HUD_AUTO_HIDE_MS);
  }

  function currentFocusList() {
    return isPlayerActive ? playerItems : connectItems;
  }

  function clearVisualFocus() {
    var all = connectItems.concat(playerItems);
    for (var i = 0; i < all.length; i++) {
      all[i].classList.remove('tv-focused');
    }
  }

  function setFocus(index) {
    var list = currentFocusList();
    if (!list.length) return;
    if (index < 0) index = 0;
    if (index >= list.length) index = list.length - 1;
    focusIndex = index;
    clearVisualFocus();
    var target = list[focusIndex];
    target.classList.add('tv-focused');
    try {
      target.focus();
    } catch (e) {
      // Some TV browsers restrict programmatic focus
    }
  }

  function showConnectScreen(message, kind) {
    isPlayerActive = false;
    isConnecting = false;
    connectScreen.className = 'screen active';
    playerScreen.className = 'screen';
    setPlayerError('');
    if (hudTimer) {
      clearTimeout(hudTimer);
      hudTimer = null;
    }
    if (message) {
      setStatus(message, kind || 'normal');
    }
    setFocus(hostInput.value.trim() ? 1 : 0);
  }

  function showPlayerScreen() {
    isPlayerActive = true;
    connectScreen.className = 'screen';
    playerScreen.className = 'screen active';
    setPlayerError('');
    showHudTemporarily();
    setFocus(1);
  }

  /**
   * Normalizes user-entered host input into a WebSocket URL for the
   * RustBeam WebShareServer endpoint: ws(s)://<host>[:port]/ws?pin=<pin>
   */
  function buildWebSocketUrl(rawHost, pin) {
    var trimmed = (rawHost || '').trim();
    if (!trimmed) {
      return { error: 'Enter the sender host URL (for example http://192.168.1.10:8080).' };
    }
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(trimmed)) {
      trimmed = 'http://' + trimmed;
    }
    var parsed;
    try {
      parsed = new URL(trimmed);
    } catch (e) {
      return { error: 'Invalid host URL. Use http://<ip>:8080 or https://<host>.' };
    }
    var wsProto = (parsed.protocol === 'https:' || parsed.protocol === 'wss:') ? 'wss:' : 'ws:';
    var portPart = parsed.port ? (':' + parsed.port) : (wsProto === 'ws:' && trimmed.indexOf(':80') === -1 ? ':8080' : '');
    var url = wsProto + '//' + parsed.hostname + portPart + '/ws?pin=' + encodeURIComponent(pin);
    return {
      url: url,
      displayHost: (parsed.protocol === 'https:' || parsed.protocol === 'wss:' ? 'https://' : 'http://') +
        parsed.hostname + portPart
    };
  }

  function parseAnnexB(data) {
    var nals = [];
    var i = 0;
    var len = data.length;
    while (i < len) {
      var start = -1;
      while (i + 2 < len) {
        if (data[i] === 0 && data[i + 1] === 0) {
          if (data[i + 2] === 1) {
            start = i + 3;
            i += 3;
            break;
          }
          if (i + 3 < len && data[i + 2] === 0 && data[i + 3] === 1) {
            start = i + 4;
            i += 4;
            break;
          }
        }
        i++;
      }
      if (start < 0) break;
      var end = len;
      for (var j = start; j + 2 < len; j++) {
        if (
          data[j] === 0 &&
          data[j + 1] === 0 &&
          (data[j + 2] === 1 || (j + 3 < len && data[j + 2] === 0 && data[j + 3] === 1))
        ) {
          end = j;
          break;
        }
      }
      if (end > start) {
        nals.push(data.subarray(start, end));
      }
      i = end;
    }
    return nals;
  }

  function u32(v) {
    return [(v >>> 24) & 255, (v >>> 16) & 255, (v >>> 8) & 255, v & 255];
  }

  function u16(v) {
    return [(v >>> 8) & 255, v & 255];
  }

  function concatArrays(parts) {
    var total = 0;
    var i;
    for (i = 0; i < parts.length; i++) total += parts[i].length;
    var out = new Uint8Array(total);
    var off = 0;
    for (i = 0; i < parts.length; i++) {
      out.set(parts[i], off);
      off += parts[i].length;
    }
    return out;
  }

  function box(type, parts) {
    var payload = concatArrays(parts || []);
    var size = 8 + payload.length;
    var out = new Uint8Array(size);
    out.set(u32(size), 0);
    for (var i = 0; i < 4; i++) {
      out[4 + i] = type.charCodeAt(i);
    }
    out.set(payload, 8);
    return out;
  }

  function fullBox(type, ver, flags, parts) {
    var header = new Uint8Array([ver, (flags >>> 16) & 255, (flags >>> 8) & 255, flags & 255]);
    return box(type, [header].concat(parts || []));
  }

  function buildInitSegment(sps, pps) {
    var ftyp = box('ftyp', [new Uint8Array([105, 115, 111, 53, 0, 0, 0, 1, 105, 115, 111, 53, 97, 118, 99, 49])]);
    var mvhd = fullBox('mvhd', 0, 0, [new Uint8Array([
      0, 0, 0, 0, 0, 0, 0, 0,
      0x00, 0x01, 0x5f, 0x90, 0, 0, 0, 0,
      0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      64, 0, 0, 0,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 0, 0, 2
    ])]);
    var tkhd = fullBox('tkhd', 0, 7, [new Uint8Array([
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      64, 0, 0, 0,
      0x07, 0x80, 0, 0,
      0x04, 0x38, 0, 0
    ])]);
    var mdhd = fullBox('mdhd', 0, 0, [new Uint8Array([
      0, 0, 0, 0, 0, 0, 0, 0,
      0x00, 0x01, 0x5f, 0x90, 0, 0, 0, 0,
      0x55, 0xc4, 0, 0
    ])]);
    var hdlr = fullBox('hdlr', 0, 0, [new Uint8Array([
      0, 0, 0, 0, 118, 105, 100, 101,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      86, 105, 100, 101, 111, 0
    ])]);
    var vmhd = fullBox('vmhd', 0, 1, [new Uint8Array(8)]);
    var dref = fullBox('dref', 0, 0, [new Uint8Array(u32(1)), fullBox('url ', 0, 1, [])]);
    var dinf = box('dinf', [dref]);

    var avcCHeader = new Uint8Array([1, sps[1] || 100, sps[2] || 0, sps[3] || 51, 0xff, 0xe1]);
    var avcC = box('avcC', [
      avcCHeader,
      new Uint8Array(u16(sps.length)),
      sps,
      new Uint8Array([1]),
      new Uint8Array(u16(pps.length)),
      pps
    ]);
    var avc1Body = new Uint8Array([
      0, 0, 0, 0, 0, 0, 0, 1,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0x07, 0x80, 0x04, 0x38,
      0, 72, 0, 0, 0, 72, 0, 0,
      0, 0, 0, 0, 0, 1,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
      0, 24, 0xff, 0xff
    ]);
    var avc1 = box('avc1', [avc1Body, avcC]);
    var stsd = fullBox('stsd', 0, 0, [new Uint8Array(u32(1)), avc1]);
    var stts = fullBox('stts', 0, 0, [new Uint8Array(4)]);
    var stsc = fullBox('stsc', 0, 0, [new Uint8Array(4)]);
    var stsz = fullBox('stsz', 0, 0, [new Uint8Array(8)]);
    var stco = fullBox('stco', 0, 0, [new Uint8Array(4)]);
    var stbl = box('stbl', [stsd, stts, stsc, stsz, stco]);
    var minf = box('minf', [vmhd, dinf, stbl]);
    var mdia = box('mdia', [mdhd, hdlr, minf]);
    var trak = box('trak', [tkhd, mdia]);
    var trex = fullBox('trex', 0, 0, [new Uint8Array([
      0, 0, 0, 1, 0, 0, 0, 1, 0x00, 0x00, 0x05, 0xdc, 0, 0, 0, 0, 0, 0, 0, 0
    ])]);
    var mvex = box('mvex', [trex]);
    var moov = box('moov', [mvhd, trak, mvex]);
    return concatArrays([ftyp, moov]);
  }

  function buildMediaSegment(seq, dts, avcc, isKey) {
    var mfhd = fullBox('mfhd', 0, 0, [new Uint8Array(u32(seq))]);
    var tfhd = fullBox('tfhd', 0, 0x020000, [new Uint8Array(u32(1))]);
    var high = Math.floor(dts / 4294967296);
    var low = dts >>> 0;
    var tfdt = fullBox('tfdt', 1, 0, [new Uint8Array(u32(high).concat(u32(low)))]);
    var sampleFlags = isKey ? 0x02000000 : 0x01010000;
    var trunBody = new Uint8Array(
      u32(1)
        .concat(u32(0))
        .concat(u32(1500))
        .concat(u32(avcc.length))
        .concat(u32(sampleFlags))
    );
    var trun = fullBox('trun', 0, 0x000701, [trunBody]);
    var traf = box('traf', [tfhd, tfdt, trun]);
    var moof = box('moof', [mfhd, traf]);
    var dataOffset = moof.length + 8;
    var view = new DataView(moof.buffer);
    view.setInt32(moof.length - 16, dataOffset, false);
    var mdat = box('mdat', [avcc]);
    return concatArrays([moof, mdat]);
  }

  function readUint64BE(buf, offset) {
    var view = new DataView(buf.buffer, buf.byteOffset + offset, 8);
    var hi = view.getUint32(0, false);
    var lo = view.getUint32(4, false);
    return hi * 4294967296 + lo;
  }

  function ensureAudioContext() {
    var AudioCtx = window.AudioContext || window.webkitAudioContext;
    if (!AudioCtx) return;
    if (!audioCtx) {
      try {
        audioCtx = new AudioCtx({ sampleRate: AUDIO_SAMPLE_RATE });
        nextAudioTime = audioCtx.currentTime;
      } catch (e) {
        try {
          audioCtx = new AudioCtx();
          nextAudioTime = audioCtx.currentTime;
        } catch (e2) {
          audioCtx = null;
        }
      }
    }
    if (audioCtx && audioCtx.state === 'suspended') {
      audioCtx.resume().catch(function () {});
    }
  }

  function playAudioPacket(buf) {
    if (muted || !audioCtx) return;
    var pcmBytes = buf.length - 9;
    var sampleCount = Math.floor(pcmBytes / 8);
    if (sampleCount <= 0) return;
    var audioBuf = audioCtx.createBuffer(2, sampleCount, AUDIO_SAMPLE_RATE);
    var left = audioBuf.getChannelData(0);
    var right = audioBuf.getChannelData(1);
    var view = new DataView(buf.buffer, buf.byteOffset + 9, sampleCount * 8);
    for (var i = 0; i < sampleCount; i++) {
      left[i] = view.getFloat32(i * 8, true);
      right[i] = view.getFloat32(i * 8 + 4, true);
    }
    var now = audioCtx.currentTime;
    if (nextAudioTime < now || nextAudioTime > now + 0.25) {
      nextAudioTime = now + 0.02;
    }
    var src = audioCtx.createBufferSource();
    src.buffer = audioBuf;
    src.connect(audioCtx.destination);
    src.start(nextAudioTime);
    nextAudioTime += audioBuf.duration;
  }

  function updateFps(modeLabel) {
    frameCount++;
    var now = (window.performance && performance.now) ? performance.now() : Date.now();
    if (now - lastFpsTick >= 1000) {
      var fps = Math.round((frameCount * 1000) / (now - lastFpsTick));
      streamStatus.textContent = fps + ' FPS · ' + modeLabel;
      frameCount = 0;
      lastFpsTick = now;
    }
  }

  function flushMSE() {
    if (!sourceBuffer || sourceBuffer.updating || mseQueue.length === 0) return;
    try {
      sourceBuffer.appendBuffer(mseQueue.shift());
      if (mseVideo.buffered.length > 0) {
        var end = mseVideo.buffered.end(mseVideo.buffered.length - 1);
        if (end - mseVideo.currentTime > 0.35) {
          mseVideo.currentTime = end - 0.05;
        }
        if (mseVideo.paused) {
          mseVideo.play().catch(function () {});
        }
      }
    } catch (e) {
      setPlayerError('MSE append error: ' + (e && e.message ? e.message : String(e)));
    }
  }

  function teardownMedia() {
    if (decoderRetryTimer) {
      clearTimeout(decoderRetryTimer);
      decoderRetryTimer = null;
    }
    if (decoder) {
      try {
        decoder.close();
      } catch (e) {}
      decoder = null;
    }
    if (sourceBuffer) {
      try {
        sourceBuffer.removeEventListener('updateend', flushMSE);
      } catch (e) {}
      sourceBuffer = null;
    }
    mse = null;
    mseQueue = [];
    mseInited = false;
    mseSeq = 1;
    mseDts = 0;
    if (mseObjectUrl) {
      try {
        URL.revokeObjectURL(mseObjectUrl);
      } catch (e) {}
      mseObjectUrl = null;
    }
    try {
      mseVideo.removeAttribute('src');
      mseVideo.load();
    } catch (e) {}
    seenKey = false;
  }

  function disconnect(returnMessage, kind) {
    manualDisconnect = true;
    isConnecting = false;
    if (ws) {
      try {
        ws.onopen = null;
        ws.onmessage = null;
        ws.onerror = null;
        ws.onclose = null;
        ws.close();
      } catch (e) {}
      ws = null;
    }
    teardownMedia();
    showConnectScreen(returnMessage || 'Disconnected.', kind || 'normal');
  }

  function configureWebCodecs() {
    if (decoder) {
      try {
        decoder.close();
      } catch (e) {}
      decoder = null;
    }
    seenKey = false;
    decoder = new window.VideoDecoder({
      output: function (frame) {
        if (canvas.width !== frame.displayWidth || canvas.height !== frame.displayHeight) {
          canvas.width = frame.displayWidth;
          canvas.height = frame.displayHeight;
        }
        ctx.drawImage(frame, 0, 0);
        frame.close();
        setPlayerError('');
        updateFps('WebCodecs');
      },
      error: function (e) {
        setPlayerError('Video decoder reset: ' + (e && e.message ? e.message : String(e)));
        streamStatus.textContent = 'Recovering video…';
        decoderRetryTimer = setTimeout(function () {
          if (ws && ws.readyState === WebSocket.OPEN) {
            configureWebCodecs();
          }
        }, 120);
      }
    });
    decoder.configure({ codec: 'avc1.640033', optimizeForLatency: true });
  }

  function startStream() {
    if (isConnecting) return;

    var pin = pinInput.value.replace(/\D/g, '');
    pinInput.value = pin;
    if (pin.length !== 6) {
      setStatus('Enter a valid 6-digit PIN.', 'error');
      setFocus(1);
      return;
    }

    var target = buildWebSocketUrl(hostInput.value, pin);
    if (target.error) {
      setStatus(target.error, 'error');
      setFocus(0);
      return;
    }

    var hasWebCodecs = typeof window.VideoDecoder === 'function';
    var hasMSE = typeof window.MediaSource === 'function';
    if (!hasWebCodecs && !hasMSE) {
      setStatus('This TV browser lacks both VideoDecoder (WebCodecs) and MediaSource (MSE).', 'error');
      return;
    }

    saveHost(target.displayHost);
    hostInput.value = target.displayHost;
    ensureAudioContext();

    manualDisconnect = false;
    isConnecting = true;
    frameCount = 0;
    lastFpsTick = (window.performance && performance.now) ? performance.now() : Date.now();
    setStatus('Connecting to ' + target.displayHost + '…', 'normal');

    if (hasWebCodecs) {
      canvas.style.display = 'block';
      mseVideo.style.display = 'none';
      configureWebCodecs();
    } else {
      canvas.style.display = 'none';
      mseVideo.style.display = 'block';
      mse = new window.MediaSource();
      mseObjectUrl = URL.createObjectURL(mse);
      mseVideo.src = mseObjectUrl;
      mse.addEventListener('sourceopen', function () {
        var candidates = [
          'video/mp4; codecs="avc1.640033"',
          'video/mp4; codecs="avc1.640028"',
          'video/mp4; codecs="avc1.42E01E"'
        ];
        var mime = null;
        for (var i = 0; i < candidates.length; i++) {
          if (window.MediaSource.isTypeSupported(candidates[i])) {
            mime = candidates[i];
            break;
          }
        }
        if (!mime) {
          setPlayerError('No supported H.264 MSE codec on this TV.');
          return;
        }
        sourceBuffer = mse.addSourceBuffer(mime);
        sourceBuffer.mode = 'segments';
        sourceBuffer.addEventListener('updateend', flushMSE);
      });
    }

    var opened = false;
    try {
      ws = new WebSocket(target.url);
      ws.binaryType = 'arraybuffer';
    } catch (e) {
      teardownMedia();
      isConnecting = false;
      setStatus('Could not open WebSocket: ' + (e && e.message ? e.message : String(e)), 'error');
      return;
    }

    ws.onopen = function () {
      opened = true;
      isConnecting = false;
      streamStatus.textContent = 'Waiting for video…';
      showPlayerScreen();
    };

    ws.onerror = function () {
      if (!opened) {
        setStatus('Connection failed. Check host URL, LAN reachability, and PIN (max 5 failed attempts / 30s).', 'error');
      } else {
        setPlayerError('Stream connection error.');
      }
    };

    ws.onclose = function () {
      var wasManual = manualDisconnect;
      ws = null;
      teardownMedia();
      isConnecting = false;
      if (wasManual) return;
      if (!opened) {
        showConnectScreen(
          'Unable to connect. Verify host URL, port 8080, and 6-digit PIN.',
          'error'
        );
      } else {
        showConnectScreen('Disconnected from sender.', 'normal');
      }
    };

    ws.onmessage = function (ev) {
      var buf = new Uint8Array(ev.data);
      if (buf.length <= 9) return;
      var kind = buf[0];
      if (kind === 2) {
        playAudioPacket(buf);
        return;
      }
      var isKey = kind === 1;
      if (!hasWebCodecs) {
        if (!sourceBuffer) return;
        var nals = parseAnnexB(buf.subarray(9));
        var sps = null;
        var pps = null;
        var slices = [];
        for (var i = 0; i < nals.length; i++) {
          var nalType = nals[i][0] & 0x1f;
          if (nalType === 7) sps = nals[i];
          else if (nalType === 8) pps = nals[i];
          else if (nalType >= 1 && nalType <= 5) slices.push(nals[i]);
        }
        if (!mseInited) {
          if (!sps || !pps) return;
          mseInited = true;
          mseQueue.push(buildInitSegment(sps, pps));
          mseVideo.play().catch(function () {});
        }
        if (slices.length === 0) return;
        var avccLen = 0;
        for (var j = 0; j < slices.length; j++) {
          avccLen += 4 + slices[j].length;
        }
        var avcc = new Uint8Array(avccLen);
        var off = 0;
        for (var k = 0; k < slices.length; k++) {
          avcc.set(u32(slices[k].length), off);
          avcc.set(slices[k], off + 4);
          off += 4 + slices[k].length;
        }
        mseQueue.push(buildMediaSegment(mseSeq++, mseDts, avcc, isKey));
        mseDts += 1500;
        flushMSE();
        updateFps('MSE');
        return;
      }

      if (!seenKey && !isKey) return;
      if (!decoder || decoder.state !== 'configured') return;
      seenKey = true;
      var timestampUs = readUint64BE(buf, 1);
      try {
        decoder.decode(new window.EncodedVideoChunk({
          type: isKey ? 'key' : 'delta',
          timestamp: timestampUs,
          data: buf.subarray(9)
        }));
      } catch (e) {
        setPlayerError('Decode error: ' + (e && e.message ? e.message : String(e)));
      }
    };
  }

  function toggleMute() {
    muted = !muted;
    muteBtn.textContent = muted ? 'Unmute' : 'Mute';
    if (!muted && audioCtx && audioCtx.state === 'suspended') {
      audioCtx.resume().catch(function () {});
    }
    showHudTemporarily();
  }

  function handleBackKey() {
    var modal = document.getElementById('licensesModal');
    if (modal && !modal.hidden) {
      modal.hidden = true;
      return true;
    }
    if (isPlayerActive || isConnecting || ws) {
      disconnect('Returned to connect screen.', 'normal');
      return true;
    }
    return false;
  }

  function toggleLicensesModal() {
    var modal = document.getElementById('licensesModal');
    if (modal) {
      modal.hidden = !modal.hidden;
    }
  }

  function registerTizenKeys() {
    try {
      if (window.tizen && window.tizen.tvinputdevice && window.tizen.tvinputdevice.registerKey) {
        window.tizen.tvinputdevice.registerKey('Return');
        window.tizen.tvinputdevice.registerKey('MediaPlayPause');
      }
    } catch (e) {
      // Ignore outside Samsung Tizen runtime
    }
  }

  document.addEventListener('keydown', function (ev) {
    var code = ev.keyCode || ev.which;
    var key = ev.key || '';

    // Menu / Info remote keys (82 Android/web, 457 LG webOS Info, 10182 Tizen Menu)
    if (key === 'ContextMenu' || key === 'Info' || code === 82 || code === 457 || code === 10182) {
      toggleLicensesModal();
      ev.preventDefault();
      return;
    }

    // Back / Escape: Escape (27), LG webOS Back (461), Samsung Tizen Return (10009)
    if (key === 'Escape' || key === 'GoBack' || key === 'Back' || code === 27 || code === 461 || code === 10009) {
      if (handleBackKey()) {
        ev.preventDefault();
        return;
      }
      return;
    }

    var activeTag = document.activeElement ? document.activeElement.tagName : '';
    var list = currentFocusList();

    if (isPlayerActive) {
      showHudTemporarily();
      if (key === 'ArrowLeft' || code === 37) {
        ev.preventDefault();
        setFocus(focusIndex - 1);
      } else if (key === 'ArrowRight' || code === 39) {
        ev.preventDefault();
        setFocus(focusIndex + 1);
      } else if (key === 'ArrowUp' || code === 38 || key === 'ArrowDown' || code === 40) {
        ev.preventDefault();
        setFocus(focusIndex);
      } else if (key === 'Enter' || code === 13) {
        ev.preventDefault();
        list[focusIndex].click();
      }
      return;
    }

    // Connect screen D-pad navigation
    if (key === 'ArrowDown' || code === 40) {
      ev.preventDefault();
      if (focusIndex === 0) setFocus(1);
      else if (focusIndex === 1) setFocus(2);
    } else if (key === 'ArrowUp' || code === 38) {
      ev.preventDefault();
      if (focusIndex >= 2) setFocus(1);
      else if (focusIndex === 1) setFocus(0);
    } else if (key === 'ArrowRight' || code === 39) {
      if (focusIndex === 2) {
        ev.preventDefault();
        setFocus(3);
      }
    } else if (key === 'ArrowLeft' || code === 37) {
      if (focusIndex === 3) {
        ev.preventDefault();
        setFocus(2);
      }
    } else if (key === 'Enter' || code === 13) {
      ev.preventDefault();
      if (focusIndex === 0) {
        setFocus(1);
      } else if (focusIndex === 1) {
        startStream();
      } else if (activeTag !== 'BUTTON') {
        list[focusIndex].click();
      } else {
        list[focusIndex].click();
      }
    }
  });

  connectBtn.addEventListener('click', startStream);
  clearHostBtn.addEventListener('click', clearSavedHost);
  muteBtn.addEventListener('click', toggleMute);
  disconnectBtn.addEventListener('click', function () {
    disconnect('Returned to connect screen.', 'normal');
  });

  for (var i = 0; i < connectItems.length; i++) {
    (function (idx) {
      connectItems[idx].addEventListener('focus', function () {
        if (!isPlayerActive) {
          focusIndex = idx;
          clearVisualFocus();
          connectItems[idx].classList.add('tv-focused');
        }
      });
    })(i);
  }

  for (var j = 0; j < playerItems.length; j++) {
    (function (idx) {
      playerItems[idx].addEventListener('focus', function () {
        if (isPlayerActive) {
          focusIndex = idx;
          clearVisualFocus();
          playerItems[idx].classList.add('tv-focused');
        }
      });
    })(j);
  }

  registerTizenKeys();
  loadSavedHost();
  setFocus(hostInput.value.trim() ? 1 : 0);
})();
