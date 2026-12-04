(function () {
  "use strict";

  var t = window.ReemuI18n.t;
  var STORAGE_HOSTS = "reemu_webos_hosts_v1";
  var STORAGE_ACTIVE = "reemu_webos_active_host_v1";

  // Teclas especiais do controle remoto LG webOS
  var KEY_BACK_WEBOS = 461;
  var KEY_RED = 403;
  var KEY_GREEN = 404;
  var KEY_YELLOW = 405;
  var KEY_BLUE = 406;

  var state = {
    view: "connect", // "connect" | "library" | "player"
    overlayOpen: false,
    exitModalOpen: false,
    hosts: loadSavedHosts(),
    activeHost: null, // { id, name, ip, port, token }
    games: [],
    selectedPlatform: "ALL",
    activeGame: null,
    mediaWs: null,
    inputWs: null,
    reconnectTimer: null,
    audioCtx: null,
    audioMuted: false,
    nextAudioTime: 0,
    lastNavTime: 0,
    lastMenuBtn: false,
    lastPadMask: -1,
    decodingFrame: false
  };

  var $ = function (id) { return document.getElementById(id); };
  var canvas = $("videoCanvas");
  var ctx2d = canvas.getContext("2d");

  function loadSavedHosts() {
    try {
      var raw = localStorage.getItem(STORAGE_HOSTS);
      var parsed = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed : [];
    } catch (_) {
      return [];
    }
  }

  function saveHosts() {
    try {
      localStorage.setItem(STORAGE_HOSTS, JSON.stringify(state.hosts));
      if (state.activeHost) {
        localStorage.setItem(STORAGE_ACTIVE, state.activeHost.id);
      }
    } catch (_) {}
  }

  function baseUrl(host) {
    return "http://" + host.ip + ":" + host.port;
  }

  function wsBaseUrl(host) {
    return "ws://" + host.ip + ":" + host.port;
  }

  function apiFetch(host, path, opts) {
    opts = opts || {};
    var headers = Object.assign({ "Content-Type": "application/json" }, opts.headers || {});
    if (host.token) {
      headers["Authorization"] = "Bearer " + host.token;
    }
    return fetch(baseUrl(host) + path, Object.assign({}, opts, { headers: headers }))
      .then(function (res) {
        if (res.status === 401) {
          throw new Error("UNAUTHORIZED");
        }
        return res.json().then(function (data) {
          if (!res.ok) {
            throw new Error((data && data.error) || ("HTTP " + res.status));
          }
          return data;
        });
      });
  }

  function setConnectStatus(msg, isError) {
    var el = $("connectStatus");
    el.textContent = msg || "";
    el.className = "status-banner" + (isError ? " error" : "");
  }

  function showToast(msg) {
    var el = $("streamStatus");
    el.textContent = msg;
    el.classList.remove("hidden");
    clearTimeout(showToast._timer);
    showToast._timer = setTimeout(function () {
      el.classList.add("hidden");
    }, 2200);
  }

  // --- Navegação espacial 5-way (setas LG + D-pad controle) ---
  function getActiveScope() {
    if (state.exitModalOpen) return $("exitModal");
    if (state.view === "player") {
      return state.overlayOpen ? $("playerOverlay") : null;
    }
    if (state.view === "library") return $("libraryView");
    return $("connectView");
  }

  function getFocusables(scope) {
    if (!scope) return [];
    var list = scope.querySelectorAll(".focusable:not([disabled])");
    var visible = [];
    for (var i = 0; i < list.length; i++) {
      var el = list[i];
      if (el.offsetParent !== null && !el.classList.contains("hidden")) {
        visible.push(el);
      }
    }
    return visible;
  }

  function focusElement(el) {
    if (!el) return;
    el.focus();
    if (typeof el.scrollIntoView === "function") {
      try {
        el.scrollIntoView({ block: "nearest", inline: "nearest" });
      } catch (_) {}
    }
  }

  function focusFirstInScope() {
    var list = getFocusables(getActiveScope());
    if (list.length > 0) focusElement(list[0]);
  }

  function moveFocus(direction) {
    var scope = getActiveScope();
    var list = getFocusables(scope);
    if (list.length === 0) return;

    var current = document.activeElement;
    if (!current || list.indexOf(current) === -1) {
      focusElement(list[0]);
      return;
    }

    var cr = current.getBoundingClientRect();
    var cx = cr.left + cr.width / 2;
    var cy = cr.top + cr.height / 2;
    var best = null;
    var bestScore = Infinity;

    for (var i = 0; i < list.length; i++) {
      var cand = list[i];
      if (cand === current) continue;
      var r = cand.getBoundingClientRect();
      var x = r.left + r.width / 2;
      var y = r.top + r.height / 2;
      var dx = x - cx;
      var dy = y - cy;

      var valid = false;
      var primary = 0;
      var secondary = 0;
      if (direction === "left" && dx < -8) {
        valid = true; primary = -dx; secondary = Math.abs(dy);
      } else if (direction === "right" && dx > 8) {
        valid = true; primary = dx; secondary = Math.abs(dy);
      } else if (direction === "up" && dy < -8) {
        valid = true; primary = -dy; secondary = Math.abs(dx);
      } else if (direction === "down" && dy > 8) {
        valid = true; primary = dy; secondary = Math.abs(dx);
      }
      if (!valid) continue;

      var score = primary + secondary * 2.4;
      if (score < bestScore) {
        bestScore = score;
        best = cand;
      }
    }

    if (best) focusElement(best);
  }

  // --- Transições de tela ---
  function showConnectView() {
    closeStreams();
    state.view = "connect";
    state.overlayOpen = false;
    $("connectView").classList.remove("hidden");
    $("libraryView").classList.add("hidden");
    $("playerView").classList.add("hidden");
    $("playerOverlay").classList.add("hidden");
    renderSavedHosts();
    focusFirstInScope();
  }

  function showLibraryView() {
    closeMediaStream();
    state.view = "library";
    state.overlayOpen = false;
    $("connectView").classList.add("hidden");
    $("libraryView").classList.remove("hidden");
    $("playerView").classList.add("hidden");
    $("playerOverlay").classList.add("hidden");
    renderPlatforms();
    renderGamesGrid();
    focusFirstInScope();
  }

  function openPlayerView(game) {
    state.view = "player";
    state.overlayOpen = false;
    if (game) state.activeGame = game;
    $("connectView").classList.add("hidden");
    $("libraryView").classList.add("hidden");
    $("playerView").classList.remove("hidden");
    $("playerOverlay").classList.add("hidden");
    $("playingTitle").textContent = (state.activeGame && state.activeGame.title) || "ReEmu";
    $("playingSub").textContent = (state.activeGame && state.activeGame.platformName) || "";
    $("resumeGameBtn").classList.remove("hidden");
    ensureAudio();
    connectMediaStream();
    connectInputStream();
  }

  function setOverlayOpen(open) {
    state.overlayOpen = open;
    if (open) {
      $("playerOverlay").classList.remove("hidden");
      focusFirstInScope();
    } else {
      $("playerOverlay").classList.add("hidden");
    }
  }

  function setExitModalOpen(open) {
    state.exitModalOpen = open;
    if (open) {
      $("exitModal").classList.remove("hidden");
      focusFirstInScope();
    } else {
      $("exitModal").classList.add("hidden");
      focusFirstInScope();
    }
  }

  function exitApp() {
    closeStreams();
    if (window.webOS && typeof window.webOS.platformBack === "function") {
      window.webOS.platformBack();
      return;
    }
    window.close();
  }

  // --- Fluxo de conexão e pareamento ---
  function renderSavedHosts() {
    var listEl = $("savedHostsList");
    var emptyEl = $("noSavedHosts");
    listEl.innerHTML = "";
    if (state.hosts.length === 0) {
      emptyEl.classList.remove("hidden");
      return;
    }
    emptyEl.classList.add("hidden");

    state.hosts.forEach(function (h) {
      var wrap = document.createElement("div");
      wrap.style.display = "flex";
      wrap.style.gap = "10px";

      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "host-card focusable";
      btn.innerHTML = '<div><div class="host-name"></div><div class="host-addr"></div></div>';
      btn.querySelector(".host-name").textContent = h.name || "ReEmu PC";
      btn.querySelector(".host-addr").textContent = h.ip + ":" + h.port;
      btn.onclick = function () { connectToHost(h); };

      var del = document.createElement("button");
      del.type = "button";
      del.className = "tv-btn focusable";
      del.textContent = t("connect.removeHost");
      del.onclick = function () {
        state.hosts = state.hosts.filter(function (x) { return x.id !== h.id; });
        saveHosts();
        renderSavedHosts();
        focusFirstInScope();
      };

      wrap.appendChild(btn);
      wrap.appendChild(del);
      listEl.appendChild(wrap);
    });
  }

  function readHostForm() {
    var ip = ($("hostIpInput").value || "").trim();
    var port = parseInt($("hostPortInput").value, 10) || 47990;
    var pin = ($("pinInput").value || "").trim();
    return { ip: ip, port: port, pin: pin };
  }

  function testHost() {
    var f = readHostForm();
    if (!f.ip) {
      setConnectStatus(t("connect.unreachable"), true);
      return;
    }
    setConnectStatus(t("connect.testing"), false);
    fetch("http://" + f.ip + ":" + f.port + "/api/v1/ping")
      .then(function (r) {
        if (!r.ok) throw new Error("status " + r.status);
        return r.json();
      })
      .then(function (info) {
        setConnectStatus(t("connect.foundHost", { name: info.hostName || f.ip }), false);
        focusElement($("pinInput"));
      })
      .catch(function () {
        setConnectStatus(t("connect.unreachable"), true);
      });
  }

  function pairHost() {
    var f = readHostForm();
    if (!f.ip) {
      setConnectStatus(t("connect.unreachable"), true);
      return;
    }
    if (f.pin.length !== 4) {
      setConnectStatus(t("connect.pinInvalid"), true);
      return;
    }
    setConnectStatus(t("connect.pairing"), false);
    fetch("http://" + f.ip + ":" + f.port + "/api/v1/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        pin: f.pin,
        name: "LG webOS TV",
        kind: "webos_tv"
      })
    })
      .then(function (r) {
        return r.json().then(function (d) { return { ok: r.ok, data: d }; });
      })
      .then(function (res) {
        if (!res.ok || !res.data || !res.data.token) {
          setConnectStatus(t("connect.pinInvalid"), true);
          return;
        }
        var hostObj = {
          id: f.ip + ":" + f.port,
          name: "ReEmu (" + f.ip + ")",
          ip: f.ip,
          port: f.port,
          token: res.data.token
        };
        state.hosts = state.hosts.filter(function (x) { return x.id !== hostObj.id; });
        state.hosts.unshift(hostObj);
        saveHosts();
        $("pinInput").value = "";
        connectToHost(hostObj);
      })
      .catch(function () {
        setConnectStatus(t("connect.unreachable"), true);
      });
  }

  function connectToHost(host) {
    state.activeHost = host;
    saveHosts();
    Promise.all([
      apiFetch(host, "/api/v1/info"),
      apiFetch(host, "/api/v1/library")
    ])
      .then(function (results) {
        var info = results[0];
        var lib = results[1];
        if (info && info.hostName) {
          host.name = info.hostName;
          saveHosts();
        }
        state.games = (lib && lib.games) || [];
        $("hostBadge").textContent = host.name || host.ip;
        $("gamesCountBadge").textContent = t("library.gamesCount", { count: state.games.length });
        if (info && info.activeRomId) {
          $("resumeGameBtn").classList.remove("hidden");
        } else {
          $("resumeGameBtn").classList.add("hidden");
        }
        connectInputStream();
        showLibraryView();
      })
      .catch(function (err) {
        if (err && err.message === "UNAUTHORIZED") {
          setConnectStatus(t("connect.pinInvalid"), true);
          $("hostIpInput").value = host.ip;
          $("hostPortInput").value = String(host.port);
        } else {
          setConnectStatus(t("connect.unreachable"), true);
        }
        showConnectView();
      });
  }

  // --- Biblioteca 10-foot ---
  function renderPlatforms() {
    var bar = $("platformBar");
    bar.innerHTML = "";
    var platforms = [{ id: "ALL", label: t("library.all", { count: state.games.length }) }];
    var hasFav = state.games.some(function (g) { return g.favorite; });
    if (hasFav) {
      platforms.push({ id: "FAV", label: t("library.favorites") });
    }
    var seen = {};
    state.games.forEach(function (g) {
      if (!seen[g.platformId]) {
        seen[g.platformId] = true;
        platforms.push({ id: g.platformId, label: g.platformName });
      }
    });

    platforms.forEach(function (p) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "tv-chip focusable" + (state.selectedPlatform === p.id ? " active" : "");
      b.textContent = p.label;
      b.onclick = function () {
        state.selectedPlatform = p.id;
        renderPlatforms();
        renderGamesGrid();
      };
      bar.appendChild(b);
    });
  }

  function renderGamesGrid() {
    var grid = $("gamesGrid");
    var empty = $("emptyLibrary");
    grid.innerHTML = "";
    var list = state.games.filter(function (g) {
      if (state.selectedPlatform === "ALL") return true;
      if (state.selectedPlatform === "FAV") return !!g.favorite;
      return g.platformId === state.selectedPlatform;
    });

    if (list.length === 0) {
      empty.classList.remove("hidden");
      return;
    }
    empty.classList.add("hidden");

    var host = state.activeHost;
    list.forEach(function (g) {
      var card = document.createElement("button");
      card.type = "button";
      card.className = "game-card focusable";
      var coverSrc = baseUrl(host) + "/api/v1/covers/" + encodeURIComponent(g.romId) +
        "?token=" + encodeURIComponent(host.token);
      card.innerHTML =
        '<div class="game-cover-wrap"><img class="game-cover" alt="" /></div>' +
        '<div class="game-meta"><div class="game-title"></div><div class="game-platform"></div></div>';
      var img = card.querySelector(".game-cover");
      img.src = coverSrc;
      img.onerror = function () { img.style.display = "none"; };
      card.querySelector(".game-title").textContent = g.title;
      card.querySelector(".game-platform").textContent = g.platformName;
      card.onclick = function () { launchGame(g); };
      grid.appendChild(card);
    });
  }

  function launchGame(game) {
    if (!state.activeHost) return;
    openPlayerView(game);
    showToast(t("player.launching"));
    apiFetch(state.activeHost, "/api/v1/session/launch", {
      method: "POST",
      body: JSON.stringify({ romId: game.romId })
    }).catch(function () {
      showToast(t("connect.unreachable"));
    });
  }

  // --- Áudio WebAudio & Stream de Vídeo ---
  function ensureAudio() {
    if (!state.audioCtx) {
      var AC = window.AudioContext || window.webkitAudioContext;
      if (AC) {
        state.audioCtx = new AC();
        state.nextAudioTime = 0;
      }
    }
    if (state.audioCtx && state.audioCtx.state === "suspended") {
      state.audioCtx.resume();
    }
  }

  function playPcmPacket(arrayBuf) {
    if (state.audioMuted || !state.audioCtx || state.audioCtx.state !== "running") return;
    var dv = new DataView(arrayBuf);
    var sr = dv.getUint32(4, true);
    var samples = new Int16Array(arrayBuf, 8);
    var frames = samples.length >> 1;
    if (frames <= 0) return;

    var buf = state.audioCtx.createBuffer(2, frames, sr);
    var left = buf.getChannelData(0);
    var right = buf.getChannelData(1);
    for (var i = 0; i < frames; i++) {
      left[i] = samples[i * 2] / 32768;
      right[i] = samples[i * 2 + 1] / 32768;
    }
    var src = state.audioCtx.createBufferSource();
    src.buffer = buf;
    src.connect(state.audioCtx.destination);
    var now = state.audioCtx.currentTime;
    if (state.nextAudioTime < now || state.nextAudioTime > now + 0.18) {
      state.nextAudioTime = now + 0.025;
    }
    src.start(state.nextAudioTime);
    state.nextAudioTime += buf.duration;
  }

  function drawJpegFrame(arrayBuf) {
    if (state.decodingFrame) return;
    state.decodingFrame = true;
    var blob = new Blob([arrayBuf], { type: "image/jpeg" });

    if (typeof window.createImageBitmap === "function") {
      window.createImageBitmap(blob).then(function (bmp) {
        paintCentered(bmp, bmp.width, bmp.height);
        if (typeof bmp.close === "function") bmp.close();
        state.decodingFrame = false;
      }).catch(function () {
        state.decodingFrame = false;
      });
      return;
    }

    // Fallback para TVs webOS mais antigas sem createImageBitmap
    var url = URL.createObjectURL(blob);
    var img = new Image();
    img.onload = function () {
      paintCentered(img, img.naturalWidth, img.naturalHeight);
      URL.revokeObjectURL(url);
      state.decodingFrame = false;
    };
    img.onerror = function () {
      URL.revokeObjectURL(url);
      state.decodingFrame = false;
    };
    img.src = url;
  }

  function paintCentered(source, sw, sh) {
    if (!sw || !sh) return;
    var cw = canvas.width;
    var ch = canvas.height;
    var scale = Math.min(cw / sw, ch / sh);
    var dw = Math.round(sw * scale);
    var dh = Math.round(sh * scale);
    var dx = Math.round((cw - dw) / 2);
    var dy = Math.round((ch - dh) / 2);
    ctx2d.fillStyle = "#000000";
    ctx2d.fillRect(0, 0, cw, ch);
    ctx2d.drawImage(source, dx, dy, dw, dh);
  }

  function connectMediaStream() {
    closeMediaStream();
    if (!state.activeHost) return;
    var url = wsBaseUrl(state.activeHost) + "/ws/media?kind=webos_tv&token=" +
      encodeURIComponent(state.activeHost.token);
    var ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    state.mediaWs = ws;

    ws.onmessage = function (ev) {
      if (!(ev.data instanceof ArrayBuffer)) return;
      var bytes = new Uint8Array(ev.data);
      if (bytes.length > 8 && bytes[0] === 0x52 && bytes[1] === 0x41 &&
          bytes[2] === 0x55 && bytes[3] === 0x44) {
        playPcmPacket(ev.data);
      } else {
        drawJpegFrame(ev.data);
      }
    };

    ws.onclose = function () {
      if (state.view === "player" && state.mediaWs === ws) {
        showToast(t("player.reconnecting"));
        state.reconnectTimer = setTimeout(connectMediaStream, 1500);
      }
    };
  }

  function closeMediaStream() {
    clearTimeout(state.reconnectTimer);
    if (state.mediaWs) {
      try { state.mediaWs.close(); } catch (_) {}
      state.mediaWs = null;
    }
  }

  function connectInputStream() {
    if (!state.activeHost) return;
    if (state.inputWs && state.inputWs.readyState <= 1) return;
    var url = wsBaseUrl(state.activeHost) + "/ws/input?name=LG-webOS-TV&token=" +
      encodeURIComponent(state.activeHost.token);
    var ws = new WebSocket(url);
    state.inputWs = ws;
    ws.onclose = function () {
      if (state.activeHost && state.inputWs === ws) {
        setTimeout(connectInputStream, 2000);
      }
    };
  }

  function closeStreams() {
    closeMediaStream();
    if (state.inputWs) {
      try { state.inputWs.close(); } catch (_) {}
      state.inputWs = null;
    }
  }

  // --- Loop de Gamepad Bluetooth / USB (W3C Gamepad API) ---
  function pollGamepads() {
    var pads = navigator.getGamepads ? navigator.getGamepads() : [];
    var connected = 0;
    var now = Date.now();

    for (var p = 0; p < Math.min(pads.length, 4); p++) {
      var gp = pads[p];
      if (!gp) continue;
      connected++;

      var pressed = function (idx) { return !!(gp.buttons[idx] && gp.buttons[idx].pressed); };
      var ax0 = gp.axes[0] || 0;
      var ax1 = gp.axes[1] || 0;
      var ax2 = gp.axes[2] || 0;
      var ax3 = gp.axes[3] || 0;

      // Navegação pelos menus da TV com o controle 1
      if (p === 0 && (state.view !== "player" || state.overlayOpen || state.exitModalOpen)) {
        if (now - state.lastNavTime > 180) {
          if (pressed(12) || ax1 < -0.6) { moveFocus("up"); state.lastNavTime = now; }
          else if (pressed(13) || ax1 > 0.6) { moveFocus("down"); state.lastNavTime = now; }
          else if (pressed(14) || ax0 < -0.6) { moveFocus("left"); state.lastNavTime = now; }
          else if (pressed(15) || ax0 > 0.6) { moveFocus("right"); state.lastNavTime = now; }
          else if (pressed(0)) {
            if (document.activeElement) document.activeElement.click();
            state.lastNavTime = now + 80;
          } else if (pressed(1)) {
            handleBackKey();
            state.lastNavTime = now + 100;
          }
        }
      }

      var menuNow = pressed(16) || (pressed(8) && pressed(9));
      if (p === 0 && menuNow && !state.lastMenuBtn && state.view === "player") {
        setOverlayOpen(!state.overlayOpen);
      }
      if (p === 0) state.lastMenuBtn = menuNow;

      // Envio de entrada em tempo real durante o jogo
      if (state.view === "player" && !state.overlayOpen &&
          state.inputWs && state.inputWs.readyState === 1) {
        var mask = 0;
        if (pressed(0)) mask |= (1 << 0);
        if (pressed(2)) mask |= (1 << 1);
        if (pressed(8)) mask |= (1 << 2);
        if (pressed(9)) mask |= (1 << 3);
        if (pressed(12) || ax1 < -0.5) mask |= (1 << 4);
        if (pressed(13) || ax1 > 0.5) mask |= (1 << 5);
        if (pressed(14) || ax0 < -0.5) mask |= (1 << 6);
        if (pressed(15) || ax0 > 0.5) mask |= (1 << 7);
        if (pressed(1)) mask |= (1 << 8);
        if (pressed(3)) mask |= (1 << 9);
        if (pressed(4)) mask |= (1 << 10);
        if (pressed(5)) mask |= (1 << 11);
        if (pressed(6)) mask |= (1 << 12);
        if (pressed(7)) mask |= (1 << 13);
        if (pressed(10)) mask |= (1 << 14);
        if (pressed(11)) mask |= (1 << 15);

        var pkt = new ArrayBuffer(18);
        var dv = new DataView(pkt);
        dv.setUint8(0, 1);
        dv.setUint8(1, p);
        dv.setUint16(2, mask, true);
        dv.setInt16(4, Math.round(ax0 * 32767), true);
        dv.setInt16(6, Math.round(ax1 * 32767), true);
        dv.setInt16(8, Math.round(ax2 * 32767), true);
        dv.setInt16(10, Math.round(ax3 * 32767), true);
        dv.setUint16(12, Math.round(((gp.buttons[6] && gp.buttons[6].value) || 0) * 32767), true);
        dv.setUint16(14, Math.round(((gp.buttons[7] && gp.buttons[7].value) || 0) * 32767), true);
        dv.setUint16(16, 0, true);
        state.inputWs.send(pkt);
        state.lastPadMask = mask;
      }
    }

    var badgeText = connected > 0
      ? t("gamepad.active", { count: connected })
      : t("gamepad.none");
    var badgeClass = "pill" + (connected > 0 ? " pill-accent" : "");
    $("connectPadBadge").textContent = badgeText;
    $("connectPadBadge").className = badgeClass;
    $("libPadBadge").textContent = badgeText;
    $("libPadBadge").className = badgeClass;

    requestAnimationFrame(pollGamepads);
  }

  // --- Controle remoto LG webOS (teclas direcionais, Back 461, cores) ---
  function handleBackKey() {
    if (state.exitModalOpen) {
      setExitModalOpen(false);
      return;
    }
    if (state.view === "player") {
      setOverlayOpen(!state.overlayOpen);
      return;
    }
    if (state.view === "library") {
      setExitModalOpen(true);
      return;
    }
    setExitModalOpen(true);
  }

  document.addEventListener("keydown", function (e) {
    var code = e.keyCode || e.which;
    var activeTag = document.activeElement && document.activeElement.tagName;

    if (code === KEY_BACK_WEBOS || e.key === "GoBack" || e.key === "Escape") {
      e.preventDefault();
      handleBackKey();
      return;
    }

    if (state.view === "player" && !state.overlayOpen) {
      if (code === KEY_RED) {
        e.preventDefault();
        quickSave();
        return;
      }
      if (code === KEY_GREEN) {
        e.preventDefault();
        quickLoad();
        return;
      }
      if (code === KEY_YELLOW) {
        e.preventDefault();
        toggleAudio();
        return;
      }
      if (code === KEY_BLUE || code === 13) {
        e.preventDefault();
        setOverlayOpen(true);
        return;
      }
    }

    // Não interceptar setas esquerda/direita dentro de <input> de texto
    if (activeTag === "INPUT" && (code === 37 || code === 39)) {
      return;
    }

    if (code === 37) { e.preventDefault(); moveFocus("left"); }
    else if (code === 38) { e.preventDefault(); moveFocus("up"); }
    else if (code === 39) { e.preventDefault(); moveFocus("right"); }
    else if (code === 40) { e.preventDefault(); moveFocus("down"); }
  });

  // --- Ações de sessão ---
  function toggleAudio() {
    ensureAudio();
    state.audioMuted = !state.audioMuted;
    showToast(state.audioMuted ? t("player.audioOff") : t("player.audioOn"));
  }

  function quickSave() {
    if (!state.activeHost) return;
    apiFetch(state.activeHost, "/api/v1/session/savestate", { method: "POST" })
      .then(function () { showToast(t("player.saved")); });
  }

  function quickLoad() {
    if (!state.activeHost) return;
    apiFetch(state.activeHost, "/api/v1/session/loadstate", { method: "POST" })
      .then(function () { showToast(t("player.loaded")); });
  }

  function pauseCore() {
    if (!state.activeHost) return;
    apiFetch(state.activeHost, "/api/v1/session/pause", { method: "POST" });
  }

  function stopAndReturnToLibrary() {
    if (state.activeHost) {
      apiFetch(state.activeHost, "/api/v1/session/stop", { method: "POST" }).catch(function () {});
    }
    $("resumeGameBtn").classList.add("hidden");
    showLibraryView();
  }

  // Eventos de ciclo de vida do webOS
  document.addEventListener("visibilitychange", function () {
    if (document.hidden && state.view === "player") {
      closeMediaStream();
    } else if (!document.hidden && state.view === "player") {
      connectMediaStream();
    }
  });

  document.addEventListener("webOSRelaunch", function () {
    if (state.view === "player" && !state.mediaWs) {
      connectMediaStream();
    }
  });

  // --- Bindings de botões ---
  $("testHostBtn").onclick = testHost;
  $("pairBtn").onclick = pairHost;
  $("langToggleBtn").onclick = function () {
    window.ReemuI18n.cycle();
    renderSavedHosts();
    if (state.view === "library") {
      renderPlatforms();
    }
  };
  $("resumeGameBtn").onclick = function () { openPlayerView(state.activeGame); };
  $("refreshLibBtn").onclick = function () { if (state.activeHost) connectToHost(state.activeHost); };
  $("switchPcBtn").onclick = showConnectView;

  $("ovResumeBtn").onclick = function () { setOverlayOpen(false); ensureAudio(); };
  $("ovAudioBtn").onclick = toggleAudio;
  $("ovPauseBtn").onclick = pauseCore;
  $("ovSaveBtn").onclick = quickSave;
  $("ovLoadBtn").onclick = quickLoad;
  $("ovExitBtn").onclick = stopAndReturnToLibrary;

  $("exitCancelBtn").onclick = function () { setExitModalOpen(false); };
  $("exitConfirmBtn").onclick = exitApp;

  // --- Inicialização ---
  window.ReemuI18n.apply();
  requestAnimationFrame(pollGamepads);

  var lastId = localStorage.getItem(STORAGE_ACTIVE);
  var autoHost = state.hosts.find(function (h) { return h.id === lastId; }) || state.hosts[0];
  if (autoHost) {
    connectToHost(autoHost);
  } else {
    showConnectView();
  }
})();
