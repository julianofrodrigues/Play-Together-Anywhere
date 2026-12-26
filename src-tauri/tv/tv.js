/*
 * (v0.6.0) Página da TV: http://<ip-do-PC>:47800/tv
 *
 * ES5 de propósito (sem let/const, arrow functions, classes ou template strings): navegadores
 * de TV antigos (webOS 3, Tizen 2.x) precisam abrir esta página também.
 *
 * Rotas:
 *  - "webrtc": H.264 + Opus pelo WebRTC, como o app dos amigos. O menor atraso.
 *  - "mse": fMP4 (H.264 + AAC) pelo WebSocket, em Media Source Extensions. Para navegadores sem
 *    WebRTC, ou quando o WebRTC conecta mas não mostra imagem (troca sozinha).
 * Forçar uma rota: /tv?modo=webrtc  ou  /tv?modo=mse
 *
 * As funções sem efeito colateral ficam em `PtaTv` (testadas em tests/tv-page.test.mjs).
 */
(function (root) {
  "use strict";

  /** Sem imagem por este tempo no WebRTC: troca para MSE. */
  var WEBRTC_FALLBACK_MS = 8000;
  /** Atraso (s) acima do qual a TV pula para o fim do buffer, e acima do qual acelera. */
  var MAX_LAG = 1.0;
  var SOFT_LAG = 0.3;
  var RESUME_KEY = "ptaTvResume";

  // ------------------------------------------------------------------ funções puras

  /** "webrtc", "mse" ou null (nenhuma das duas funciona). `query` é location.search. */
  function chooseRoute(caps, query) {
    var m = /[?&]modo=([a-z0-9]+)/i.exec(query || "");
    var forced = m ? m[1].toLowerCase() : "";
    if (forced === "webrtc" || forced === "1") return caps.webrtc ? "webrtc" : caps.mse ? "mse" : null;
    if (forced === "mse" || forced === "2") return caps.mse ? "mse" : caps.webrtc ? "webrtc" : null;
    if (caps.webrtc) return "webrtc";
    if (caps.mse) return "mse";
    return null;
  }

  /** Nome mostrado no PC, pelo navegador da TV. */
  function detectName(ua) {
    ua = ua || "";
    if (/web0s|webos|netcast/i.test(ua)) return "TV LG";
    if (/tizen|smart-tv.*samsung|samsungbrowser/i.test(ua)) return "TV Samsung";
    if (/bravia|sony/i.test(ua)) return "TV Sony";
    if (/roku/i.test(ua)) return "TV Roku";
    if (/aft[a-z]|fire tv/i.test(ua)) return "Fire TV";
    if (/android/i.test(ua) && /tv|aftb|mibox|shield/i.test(ua)) return "TV Android";
    if (/android/i.test(ua)) return "Android";
    if (/windows/i.test(ua)) return "Navegador (Windows)";
    return "TV";
  }

  /** Pede som estéreo na resposta (o Opus do PC é estéreo; sem isto o navegador toca mono). */
  function stereoAnswer(sdp) {
    var m = /a=rtpmap:(\d+) opus\/48000[^\r\n]*/i.exec(sdp);
    if (!m) return sdp;
    var pt = m[1];
    var re = new RegExp("a=fmtp:" + pt + " ([^\\r\\n]*)");
    if (re.test(sdp)) {
      return sdp.replace(re, function (line, params) {
        if (/stereo=1/.test(params)) return line;
        return "a=fmtp:" + pt + " " + params + ";stereo=1;sprop-stereo=1";
      });
    }
    return sdp.replace(m[0], m[0] + "\r\na=fmtp:" + pt + " stereo=1;sprop-stereo=1");
  }

  /** O que fazer para ficar perto do "ao vivo": pular (seek) ou ajustar a velocidade. */
  function liveEdge(bufferedEnd, currentTime) {
    var lag = bufferedEnd - currentTime;
    if (lag > MAX_LAG) return { seek: bufferedEnd - 0.1, rate: 1 };
    if (lag > SOFT_LAG) return { seek: null, rate: 1.1 };
    return { seek: null, rate: 1 };
  }

  function mseMime(codec, audio) {
    return 'video/mp4; codecs="' + codec + (audio ? ",mp4a.40.2" : "") + '"';
  }

  var PtaTv = { chooseRoute: chooseRoute, detectName: detectName, stereoAnswer: stereoAnswer, liveEdge: liveEdge, mseMime: mseMime };
  root.PtaTv = PtaTv;
  if (typeof document === "undefined") return;

  // ------------------------------------------------------------------ página

  var $ = function (id) {
    return document.getElementById(id);
  };
  var video = $("video");
  var overlay = $("overlay");
  var ws = null;
  var pc = null;
  var currentSid = 0;
  var route = null;
  var finished = false; // recusada ou desconectada pelo PC: não reconecta sozinha
  var fallbackTimer = null;
  var rtcRetries = 0;
  var hideTimer = null;
  var mse = null; // { source, buffer, queue, url }
  var playing = false;

  function storage() {
    try {
      return window.sessionStorage;
    } catch (e) {
      return null;
    }
  }

  function caps() {
    var webrtc = typeof window.RTCPeerConnection === "function";
    if (webrtc && window.RTCRtpReceiver && RTCRtpReceiver.getCapabilities) {
      try {
        var c = RTCRtpReceiver.getCapabilities("video");
        webrtc = !c || !c.codecs || c.codecs.some(function (x) {
          return /h264/i.test(x.mimeType);
        });
      } catch (e) {
        /* mantém o palpite */
      }
    }
    var MS = window.MediaSource || window.WebKitMediaSource;
    var msOk = !!(MS && MS.isTypeSupported && MS.isTypeSupported(mseMime("avc1.42E01F", false)));
    return { webrtc: webrtc, mse: msOk };
  }

  function show(title, message, code) {
    $("title").textContent = title;
    $("message").textContent = message || "";
    var c = $("code");
    if (code) {
      c.textContent = code;
      c.hidden = false;
    } else {
      c.hidden = true;
    }
    overlay.className = "overlay";
    clearTimeout(hideTimer);
  }

  /** Com a imagem passando, o painel some sozinho e volta ao apertar uma tecla do controle. */
  function peek() {
    overlay.className = "overlay";
    clearTimeout(hideTimer);
    if (playing) {
      hideTimer = setTimeout(function () {
        overlay.className = "overlay overlay--hidden";
      }, 4000);
    }
  }

  function diag(text) {
    $("diag").textContent = text;
  }

  function send(obj) {
    if (ws && ws.readyState === 1) ws.send(JSON.stringify(obj));
  }

  function onPlaying() {
    if (playing) return;
    playing = true;
    clearTimeout(fallbackTimer);
    rtcRetries = 0;
    show("Ao vivo", video.muted ? "Aperte OK em \"Ativar som\" para ouvir." : "");
    $("sound").hidden = !video.muted;
    peek();
  }

  function stopMedia() {
    playing = false;
    clearTimeout(fallbackTimer);
    if (pc) {
      try {
        pc.close();
      } catch (e) {}
      pc = null;
    }
    if (mse) {
      try {
        if (mse.source.readyState === "open") mse.source.endOfStream();
      } catch (e) {}
      try {
        URL.revokeObjectURL(mse.url);
      } catch (e) {}
      mse = null;
    }
    video.removeAttribute("src");
    try {
      video.srcObject = null;
    } catch (e) {}
  }

  // ---------------------------------------------------------------- WebRTC

  function onOffer(sid, sdp) {
    stopMedia();
    currentSid = sid;
    show("Conectando à transmissão…", "Rota: WebRTC (menor atraso).");
    var conn = new RTCPeerConnection({ iceServers: [] });
    pc = conn;
    conn.ontrack = function (e) {
      try {
        // Atraso mínimo: sem buffer extra no receptor (quando o navegador permite).
        if ("playoutDelayHint" in e.receiver) e.receiver.playoutDelayHint = 0;
        if ("jitterBufferTarget" in e.receiver) e.receiver.jitterBufferTarget = 0;
      } catch (x) {}
      // Vídeo e som chegam em grupos separados (sem lip sync, menos atraso): os dois vão para
      // o mesmo <video>.
      if (!video.srcObject) video.srcObject = new MediaStream();
      if (e.track) video.srcObject.addTrack(e.track);
      var p = video.play();
      if (p && p.catch) p.catch(function () {});
    };
    conn.onconnectionstatechange = function () {
      if (conn !== pc) return;
      if (conn.connectionState === "failed") {
        rtcRetries += 1;
        if (rtcRetries > 3) return switchRoute("mse", "O WebRTC caiu várias vezes.");
        show("A conexão caiu", "Reconectando…");
        setTimeout(function () {
          send({ type: "streamJoin", sid: currentSid });
        }, 1500);
      }
    };
    conn
      .setRemoteDescription({ type: "offer", sdp: sdp })
      .then(function () {
        return conn.createAnswer();
      })
      .then(function (answer) {
        return conn.setLocalDescription({ type: "answer", sdp: stereoAnswer(answer.sdp) });
      })
      .then(function () {
        return new Promise(function (resolve) {
          if (conn.iceGatheringState === "complete") return resolve();
          var t = setTimeout(resolve, 3000);
          conn.onicegatheringstatechange = function () {
            if (conn.iceGatheringState === "complete") {
              clearTimeout(t);
              resolve();
            }
          };
        });
      })
      .then(function () {
        send({ type: "streamAnswer", sid: sid, sdp: conn.localDescription.sdp });
        clearTimeout(fallbackTimer);
        fallbackTimer = setTimeout(function () {
          if (!playing && route === "webrtc") switchRoute("mse", "O WebRTC conectou, mas a imagem não apareceu.");
        }, WEBRTC_FALLBACK_MS);
      })
      .catch(function (e) {
        switchRoute("mse", "Este navegador não aceitou o WebRTC (" + (e && e.message ? e.message : e) + ").");
      });
  }

  function switchRoute(next, why) {
    if (route === next) return;
    if (next === "mse" && !caps().mse) {
      show("Esta TV não consegue mostrar a transmissão", why + " E o navegador também não tem Media Source.");
      return;
    }
    route = next;
    stopMedia();
    show("Trocando de rota…", why + " Tentando a rota compatível (MSE).");
    send({ type: "route", route: next });
  }

  // ---------------------------------------------------------------- MSE

  function onMseInit(info) {
    stopMedia();
    var MS = window.MediaSource || window.WebKitMediaSource;
    var source = new MS();
    var url = URL.createObjectURL(source);
    mse = { source: source, buffer: null, queue: [], url: url, mime: mseMime(info.codec, info.audio) };
    show("Conectando à transmissão…", "Rota: compatível (MSE), " + info.width + "×" + info.height + ".");
    var self = mse;
    var opened = function () {
      if (mse !== self || self.buffer) return;
      try {
        self.buffer = source.addSourceBuffer(self.mime);
      } catch (e) {
        return show("Esta TV não aceitou o vídeo", self.mime + ": " + e.message);
      }
      self.buffer.addEventListener("updateend", pump);
      pump();
    };
    source.addEventListener("sourceopen", opened);
    source.addEventListener("webkitsourceopen", opened);
    video.src = url;
    var p = video.play();
    if (p && p.catch) p.catch(function () {});
  }

  function onMseData(data) {
    if (!mse) return;
    // Fila grande demais: a TV não dá conta; joga fora e espera o próximo segmento inicial.
    if (mse.queue.length > 300) mse.queue = [];
    mse.queue.push(data);
    pump();
  }

  function pump() {
    if (!mse || !mse.buffer || mse.buffer.updating || !mse.queue.length) return;
    try {
      mse.buffer.appendBuffer(mse.queue.shift());
    } catch (e) {
      if (e.name === "QuotaExceededError") trim(true);
    }
  }

  /** Tira do buffer o que já passou (as TVs têm pouca memória para vídeo). */
  function trim(force) {
    if (!mse || !mse.buffer || mse.buffer.updating) return;
    var b = mse.buffer.buffered;
    if (!b.length) return;
    var keep = force ? 2 : 10;
    var end = video.currentTime - keep;
    if (end > b.start(0) + 1) {
      try {
        mse.buffer.remove(b.start(0), end);
      } catch (e) {}
    }
  }

  setInterval(function () {
    if (!mse || !mse.buffer) return;
    var b = mse.buffer.buffered;
    if (!b.length) return;
    var a = liveEdge(b.end(b.length - 1), video.currentTime);
    if (a.seek !== null) video.currentTime = a.seek;
    if (video.playbackRate !== a.rate) video.playbackRate = a.rate;
    if (video.paused) {
      var p = video.play();
      if (p && p.catch) p.catch(function () {});
    }
  }, 250);
  setInterval(function () {
    trim(false);
    if (video.videoWidth) {
      var lag = "";
      if (mse && mse.buffer && mse.buffer.buffered.length) {
        lag = " · buffer " + Math.round((mse.buffer.buffered.end(mse.buffer.buffered.length - 1) - video.currentTime) * 1000) + " ms";
      }
      diag("Rota: " + (route === "mse" ? "compatível (MSE)" : "WebRTC") + " · " + video.videoWidth + "×" + video.videoHeight + lag);
    }
  }, 2000);

  // ---------------------------------------------------------------- sessão

  function connect() {
    var s = storage();
    var token = s ? s.getItem(RESUME_KEY) : null;
    ws = new WebSocket("ws://" + location.host + "/tv/ws");
    ws.binaryType = "arraybuffer";
    ws.onopen = function () {
      send({ type: "hello", name: detectName(navigator.userAgent), route: route, resume: token || undefined });
    };
    ws.onmessage = function (ev) {
      if (typeof ev.data !== "string") return onMseData(ev.data);
      var m;
      try {
        m = JSON.parse(ev.data);
      } catch (e) {
        return;
      }
      switch (m.type) {
        case "code":
          show("Confirme no PC", "No Play Together Anywhere do PC, painel 📺 TV, clique em Aceitar se o código for este:", m.code);
          break;
        case "approved":
          if (s) s.setItem(RESUME_KEY, m.resume);
          if (!playing) show("TV aprovada", "No PC, clique em 📺 Transmitir e marque esta TV (" + m.name + "). Se o PC já estiver transmitindo, a imagem aparece sozinha.");
          break;
        case "rejected":
          finished = true;
          if (s) s.removeItem(RESUME_KEY);
          show("Não autorizada", m.reason || "O PC recusou.");
          $("retry").hidden = false;
          $("retry").focus();
          break;
        case "kicked":
          finished = true;
          if (s) s.removeItem(RESUME_KEY);
          stopMedia();
          show("Desconectada", "O PC desconectou esta TV.");
          $("retry").hidden = false;
          break;
        case "streamOffer":
          onOffer(m.sid, m.sdp);
          break;
        case "mseInit":
          onMseInit(m);
          break;
        case "streamStop":
          stopMedia();
          show("Transmissão encerrada", "Esperando o PC transmitir de novo.");
          break;
      }
    };
    ws.onclose = function () {
      stopMedia();
      if (finished) return;
      show("Sem conexão com o PC", "Tentando de novo…");
      setTimeout(connect, 3000);
    };
  }

  $("sound").onclick = function () {
    video.muted = false;
    var p = video.play();
    if (p && p.catch) p.catch(function () {});
    $("sound").hidden = true;
    peek();
  };
  $("full").onclick = function () {
    var el = document.documentElement;
    var f = el.requestFullscreen || el.webkitRequestFullscreen || el.mozRequestFullScreen;
    if (f) f.call(el);
  };
  $("retry").onclick = function () {
    location.reload();
  };
  video.addEventListener("playing", onPlaying);
  video.addEventListener("loadeddata", onPlaying);
  document.addEventListener("keydown", peek);
  document.addEventListener("mousemove", peek);

  var c = caps();
  route = chooseRoute(c, location.search);
  if (!route) {
    show("Este navegador não consegue mostrar a transmissão", "Ele não tem WebRTC nem Media Source. Tente outro navegador da TV, ou um aparelho ligado à TV (Chromecast, Fire TV, console).");
  } else {
    diag("WebRTC: " + (c.webrtc ? "sim" : "não") + " · MSE: " + (c.mse ? "sim" : "não") + " · rota escolhida: " + route);
    connect();
  }
  $("full").focus();
})(typeof window !== "undefined" ? window : this);
