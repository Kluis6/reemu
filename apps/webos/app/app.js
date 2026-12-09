(function () {
  "use strict";

  var t = window.ReemuI18n.t;
  var STORAGE_HOSTS = "reemu_webos_hosts_v1";
  var STORAGE_ACTIVE = "reemu_webos_active_host_v1";

  var KEY_BACK_WEBOS = 461;
  var KEY_RED = 403;
  var KEY_GREEN = 404;
  var KEY_YELLOW = 405;
  var KEY_BLUE = 406;
  var ACK_PKT = new Uint8Array([0x06]);

  var state = {
    tab: "connect", // "connect" | "home" | "library" | "favorites"
    detailGame: null,
    playing: false,
    overlayOpen: false,
    exitModalOpen: false,
    hosts: loadSavedHosts(),
    activeHost: null,
    games: [],
    heroGame: null,
    selectedPlatform: "ALL",
    sortMode: "recent", // "recent" | "alpha" | "played"
    activeGame: null,
    mediaWs: null,
    inputWs: null,
    reconnectTimer: null,
    audioCtx: null,
    audioMuted: false,
    nextAudioTime: 0,
    lastNavTime: 0,
    lastMenuBtn: false,
    lastPadState: ["", "", "", ""],
    lastPadSendAt: [0, 0, 0, 0],
    decodingFrame: false,
    pendingFrame: null,
    fpsCount: 0,
    fpsTimer: 0,
    streamMode: "jpeg", // "webrtc" | "h264" | "jpeg"
    rtcPc: null,
    rtcWatchdogTimer: null,
    mse: null,
    sourceBuffer: null,
    mseQueue: [],
    mseReady: false,
    mseChaseTimer: null,
    mseWatchdogTimer: null,
    mseBlobUrl: null,
    mseInitSegment: null,
    mseInitSent: false,
    lastVideoFrames: 0,
    wakeLock: null,
    screenSaverBridge: null,
    lastGamepadActivity: Date.now(),
    discoveredHosts: [],
    discovering: false,
    discoveryDoneOnce: false
  };

  var $ = function (id) { return document.getElementById(id); };
  var videoEl = $("videoPlayer");
  var canvas = $("videoCanvas");
  var ctx2d = canvas.getContext("2d", { alpha: false });
  var coverObserver = null;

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
      if (state.activeHost) localStorage.setItem(STORAGE_ACTIVE, state.activeHost.id);
    } catch (_) {}
  }

  function baseUrl(host) { return "http://" + host.ip + ":" + host.port; }
  function wsBaseUrl(host) { return "ws://" + host.ip + ":" + host.port; }

  function coverUrl(romId, width) {
    var h = state.activeHost;
    var wq = width ? "&w=" + width : "";
    return baseUrl(h) + "/api/v1/covers/" + encodeURIComponent(romId) +
      "?token=" + encodeURIComponent(h.token) + wq;
  }

  function mediaUrl(gameUuid, kind) {
    var h = state.activeHost;
    return baseUrl(h) + "/api/v1/media/" + encodeURIComponent(gameUuid) + "/" + kind +
      "?token=" + encodeURIComponent(h.token);
  }

  function apiFetch(host, path, opts) {
    opts = opts || {};
    var headers = Object.assign({ "Content-Type": "application/json" }, opts.headers || {});
    if (host.token) headers["Authorization"] = "Bearer " + host.token;
    return fetch(baseUrl(host) + path, Object.assign({}, opts, { headers: headers }))
      .then(function (res) {
        if (res.status === 401) throw new Error("UNAUTHORIZED");
        return res.json().then(function (data) {
          if (!res.ok) throw new Error((data && data.error) || ("HTTP " + res.status));
          return data;
        });
      });
  }

  function formatPlayTime(secs) {
    if (!secs || secs < 60) return t("home.neverPlayed");
    var mins = Math.floor(secs / 60);
    if (mins < 60) return t("home.playedTime", { time: mins + " min" });
    var hrs = Math.floor(mins / 60);
    var rem = mins % 60;
    return t("home.playedTime", { time: rem > 0 ? hrs + "h " + rem + "m" : hrs + "h" });
  }

  function initialsOf(title) {
    var words = (title || "R").trim().split(/\s+/);
    if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
    return (title || "RE").slice(0, 2).toUpperCase();
  }

  function updateBackdrop(game) {
    var el = $("backdropImg");
    if (!game || !state.activeHost) {
      el.classList.remove("visible");
      return;
    }
    var url = (game.hasHero && game.gameUuid)
      ? mediaUrl(game.gameUuid, "hero")
      : coverUrl(game.romId, 340);
    if (el.dataset.url === url) return;
    el.dataset.url = url;
    el.style.backgroundImage = 'url("' + url + '")';
    el.classList.add("visible");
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
    showToast._timer = setTimeout(function () { el.classList.add("hidden"); }, 2200);
  }

  function updateClock() {
    var d = new Date();
    var hh = String(d.getHours()).padStart(2, "0");
    var mm = String(d.getMinutes()).padStart(2, "0");
    var el = $("clockText");
    if (el) el.textContent = hh + ":" + mm;
  }

  // --- Lazy-load de capas com IntersectionObserver (carregamento instantâneo) ---
  function initCoverObserver() {
    if (coverObserver) coverObserver.disconnect();
    if (typeof window.IntersectionObserver !== "function") {
      coverObserver = null;
      return;
    }
    coverObserver = new IntersectionObserver(function (entries) {
      for (var i = 0; i < entries.length; i++) {
        if (!entries[i].isIntersecting) continue;
        var img = entries[i].target;
        var src = img.dataset.src;
        if (src && !img.src) {
          img.src = src;
        }
        coverObserver.unobserve(img);
      }
    }, { rootMargin: "320px 180px" });
  }

  function attachCover(img, src, eager) {
    img.onload = function () { img.classList.add("loaded"); };
    img.onerror = function () { img.style.display = "none"; };
    if (eager || !coverObserver) {
      img.src = src;
    } else {
      img.dataset.src = src;
      coverObserver.observe(img);
    }
  }

  // --- Navegação espacial 5-way ---
  function getActiveScope() {
    if (state.exitModalOpen) return $("exitModal");
    if (state.playing) return state.overlayOpen ? $("playerOverlay") : null;
    if (state.detailGame) return $("detailModal");
    return $("appShell");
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
      try { el.scrollIntoView({ block: "nearest", inline: "nearest" }); } catch (_) {}
    }
  }

  function focusFirstIn(container) {
    var list = getFocusables(container || getActiveScope());
    if (list.length > 0) focusElement(list[0]);
  }

  function moveFocus(direction) {
    var list = getFocusables(getActiveScope());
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
      var dx = (r.left + r.width / 2) - cx;
      var dy = (r.top + r.height / 2) - cy;
      var valid = false, primary = 0, secondary = 0;
      if (direction === "left" && dx < -10) { valid = true; primary = -dx; secondary = Math.abs(dy); }
      else if (direction === "right" && dx > 10) { valid = true; primary = dx; secondary = Math.abs(dy); }
      else if (direction === "up" && dy < -10) { valid = true; primary = -dy; secondary = Math.abs(dx); }
      else if (direction === "down" && dy > 10) { valid = true; primary = dy; secondary = Math.abs(dx); }
      if (!valid) continue;
      var score = primary + secondary * 2.6;
      if (score < bestScore) { bestScore = score; best = cand; }
    }
    if (best) focusElement(best);
  }

  // --- Construção de card estilo Xbox ---
  function createGameCard(g, eager) {
    var card = document.createElement("button");
    card.type = "button";
    card.className = "game-card focusable";
    var timeLabel = g.playTimeSecs >= 60 ? Math.floor(g.playTimeSecs / 60) + "m" : "";
    card.innerHTML =
      '<div class="game-cover-wrap">' +
        '<span class="game-initials"></span>' +
        '<img class="game-cover" alt="" />' +
        (g.favorite ? '<span class="card-fav">★</span>' : '') +
      '</div>' +
      '<div class="game-meta">' +
        '<div class="game-title"></div>' +
        '<div class="game-sub"><span class="g-plat"></span><span class="g-time"></span></div>' +
      '</div>';
    card.querySelector(".game-initials").textContent = initialsOf(g.title);
    card.querySelector(".game-title").textContent = g.title;
    card.querySelector(".g-plat").textContent = g.platformName;
    card.querySelector(".g-time").textContent = timeLabel;
    attachCover(card.querySelector(".game-cover"), coverUrl(g.romId, 340), eager);

    card.onfocus = function () { updateBackdrop(g); };
    card.onmouseenter = function () { updateBackdrop(g); };
    card.onclick = function () { openDetail(g); };
    return card;
  }

  // --- Troca de abas ---
  function setTab(tab) {
    state.tab = tab;
    var connected = !!state.activeHost && tab !== "connect";
    $("navRail").classList.toggle("hidden", !state.activeHost);
    $("topBar").classList.toggle("hidden", !connected);
    $("hintBar").classList.toggle("hidden", !connected);

    $("connectView").classList.toggle("hidden", tab !== "connect");
    $("homeView").classList.toggle("hidden", tab !== "home");
    $("libraryView").classList.toggle("hidden", tab !== "library" && tab !== "favorites");

    var railBtns = document.querySelectorAll(".rail-btn");
    for (var i = 0; i < railBtns.length; i++) {
      railBtns[i].classList.toggle("active", railBtns[i].dataset.tab === tab);
    }

    if (tab === "home") {
      $("pageTitle").textContent = t("nav.home");
      renderHome();
      focusFirstIn($("homeView"));
    } else if (tab === "library" || tab === "favorites") {
      $("pageTitle").textContent = tab === "favorites" ? t("nav.favorites") : t("nav.library");
      renderLibrary();
      focusFirstIn($("libraryView"));
    } else {
      renderSavedHosts();
      renderDiscoveredHosts();
      focusFirstIn($("connectView"));
      if (state.hosts.length === 0 && !state.discoveryDoneOnce && !state.discovering) {
        discoverLanHosts();
      }
    }
  }

  // --- Tela Início (Home estilo Xbox) ---
  function renderHome() {
    initCoverObserver();
    var games = state.games;
    var played = games
      .filter(function (g) { return g.lastPlayedAt && g.lastPlayedAt > 0; })
      .sort(function (a, b) { return (b.lastPlayedAt || 0) - (a.lastPlayedAt || 0); });
    var favs = games.filter(function (g) { return g.favorite; });
    var recent = games.slice().sort(function (a, b) { return (b.addedAt || 0) - (a.addedAt || 0); });

    var hero = played[0] || favs[0] || recent[0] || null;
    state.heroGame = hero;
    if (hero) {
      $("homeHero").classList.remove("hidden");
      $("homeHeroPlatform").textContent = hero.platformName;
      $("homeHeroTitle").textContent = hero.title;
      $("homeHeroMeta").textContent = formatPlayTime(hero.playTimeSecs);
      var heroBgUrl = (hero.hasHero && hero.gameUuid)
        ? mediaUrl(hero.gameUuid, "hero")
        : coverUrl(hero.romId, 640);
      $("homeHeroBg").style.backgroundImage = 'url("' + heroBgUrl + '")';
      var logoEl = $("homeHeroLogo");
      if (hero.hasLogo && hero.gameUuid) {
        logoEl.src = mediaUrl(hero.gameUuid, "logo");
        logoEl.classList.remove("hidden");
        $("homeHeroTitle").classList.add("hidden");
      } else {
        logoEl.classList.add("hidden");
        $("homeHeroTitle").classList.remove("hidden");
      }
      updateBackdrop(hero);
    } else {
      $("homeHero").classList.add("hidden");
    }

    renderShelf($("shelfContinueWrap"), $("shelfContinue"), played.slice(0, 12), true);
    renderShelf($("shelfFavWrap"), $("shelfFav"), favs.slice(0, 12), false);
    renderShelf($("shelfRecentWrap"), $("shelfRecent"), recent.slice(0, 12), false);

    // Cards de plataformas
    var platMap = {};
    games.forEach(function (g) {
      if (!platMap[g.platformId]) {
        platMap[g.platformId] = { id: g.platformId, name: g.platformName, count: 0 };
      }
      platMap[g.platformId].count++;
    });
    var plats = Object.keys(platMap).map(function (k) { return platMap[k]; })
      .sort(function (a, b) { return b.count - a.count; });
    var pWrap = $("shelfPlatformsWrap");
    var pRow = $("shelfPlatforms");
    pRow.innerHTML = "";
    if (plats.length > 0) {
      pWrap.classList.remove("hidden");
      plats.forEach(function (p) {
        var tile = document.createElement("button");
        tile.type = "button";
        tile.className = "platform-tile focusable";
        tile.innerHTML = '<div class="platform-tile-name"></div><div class="platform-tile-count"></div>';
        tile.querySelector(".platform-tile-name").textContent = p.name;
        tile.querySelector(".platform-tile-count").textContent = t("library.gamesCount", { count: p.count });
        tile.onclick = function () {
          state.selectedPlatform = p.id;
          setTab("library");
        };
        pRow.appendChild(tile);
      });
    } else {
      pWrap.classList.add("hidden");
    }
  }

  function renderShelf(wrap, row, list, eager) {
    row.innerHTML = "";
    if (!list || list.length === 0) {
      wrap.classList.add("hidden");
      return;
    }
    wrap.classList.remove("hidden");
    list.forEach(function (g, idx) {
      row.appendChild(createGameCard(g, eager && idx < 6));
    });
  }

  // --- Tela Biblioteca / Favoritos ---
  function renderLibrary() {
    initCoverObserver();
    var isFavTab = state.tab === "favorites";
    var baseList = isFavTab
      ? state.games.filter(function (g) { return g.favorite; })
      : state.games;

    // Chips de plataforma
    var bar = $("platformBar");
    bar.innerHTML = "";
    var chips = [{ id: "ALL", label: t("library.all", { count: baseList.length }) }];
    var seen = {};
    baseList.forEach(function (g) {
      if (!seen[g.platformId]) {
        seen[g.platformId] = true;
        chips.push({ id: g.platformId, label: g.platformName });
      }
    });
    if (state.selectedPlatform !== "ALL" && !seen[state.selectedPlatform]) {
      state.selectedPlatform = "ALL";
    }
    chips.forEach(function (c) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "chip focusable" + (state.selectedPlatform === c.id ? " active" : "");
      b.textContent = c.label;
      b.onclick = function () { state.selectedPlatform = c.id; renderLibrary(); };
      bar.appendChild(b);
    });

    // Ordenação
    var sortKey = state.sortMode === "alpha"
      ? "library.sortAlpha"
      : (state.sortMode === "played" ? "library.sortPlayed" : "library.sortRecent");
    $("sortBtn").textContent = t(sortKey);

    var filtered = baseList.filter(function (g) {
      return state.selectedPlatform === "ALL" || g.platformId === state.selectedPlatform;
    });
    filtered.sort(function (a, b) {
      if (state.sortMode === "alpha") return a.title.localeCompare(b.title);
      if (state.sortMode === "played") return (b.playTimeSecs || 0) - (a.playTimeSecs || 0);
      return (b.lastPlayedAt || b.addedAt || 0) - (a.lastPlayedAt || a.addedAt || 0);
    });

    $("gamesCountBadge").textContent = t("library.gamesCount", { count: filtered.length });
    var grid = $("gamesGrid");
    var empty = $("emptyLibrary");
    grid.innerHTML = "";
    if (filtered.length === 0) {
      empty.classList.remove("hidden");
      return;
    }
    empty.classList.add("hidden");
    filtered.forEach(function (g, idx) {
      grid.appendChild(createGameCard(g, idx < 12));
    });
  }

  // --- Tela de Detalhe do Jogo ---
  function openDetail(game) {
    state.detailGame = game;
    $("detailModal").classList.remove("hidden");
    $("detailPlatform").textContent = game.platformName;
    $("detailTitle").textContent = game.title;
    $("detailCoverImg").src = coverUrl(game.romId, 520);
    var heroBg = (game.hasHero && game.gameUuid)
      ? mediaUrl(game.gameUuid, "hero")
      : coverUrl(game.romId, 640);
    $("detailHeroBg").style.backgroundImage = 'url("' + heroBg + '")';

    var logo = $("detailLogoImg");
    if (game.hasLogo && game.gameUuid) {
      logo.src = mediaUrl(game.gameUuid, "logo");
      logo.classList.remove("hidden");
      $("detailTitle").classList.add("hidden");
    } else {
      logo.classList.add("hidden");
      $("detailTitle").classList.remove("hidden");
    }

    var stats = $("detailStats");
    stats.innerHTML = "";
    var p1 = document.createElement("span");
    p1.className = "pill";
    p1.textContent = formatPlayTime(game.playTimeSecs);
    stats.appendChild(p1);
    if (game.favorite) {
      var p2 = document.createElement("span");
      p2.className = "pill pill-host";
      p2.textContent = "★ " + t("nav.favorites");
      stats.appendChild(p2);
    }

    focusElement($("detailPlayBtn"));
  }

  function closeDetail() {
    state.detailGame = null;
    $("detailModal").classList.add("hidden");
    focusFirstIn(state.tab === "home" ? $("homeView") : $("libraryView"));
  }

  // --- Player + Guide Lateral + Baixa Latência ---
  function launchGame(game) {
    if (!state.activeHost || !game) return;
    state.detailGame = null;
    $("detailModal").classList.add("hidden");
    openPlayerView(game);
    showToast(t("player.launching"));
    apiFetch(state.activeHost, "/api/v1/session/launch", {
      method: "POST",
      body: JSON.stringify({ romId: game.romId })
    }).catch(function (err) {
      var msg = (err && err.message) ? err.message : t("connect.unreachable");
      showToast(msg);
      setTimeout(function () {
        if (state.playing) {
          $("resumeGameBtn").classList.add("hidden");
          closePlayerView();
        }
      }, 2800);
    });
  }

  function openPlayerView(game) {
    state.playing = true;
    state.overlayOpen = false;
    if (game) state.activeGame = game;
    $("playerView").classList.remove("hidden");
    $("playerOverlay").classList.add("hidden");
    $("playingTitle").textContent = (state.activeGame && state.activeGame.title) || "ReEmu";
    $("playingSub").textContent = (state.activeGame && state.activeGame.platformName) || "";
    if (state.activeGame) {
      $("guideCover").src = coverUrl(state.activeGame.romId, 240);
    }
    $("resumeGameBtn").classList.remove("hidden");
    ensureAudio();
    connectMediaStream();
    connectInputStream();
  }

  function closePlayerView() {
    closeMediaStream();
    state.playing = false;
    state.overlayOpen = false;
    $("playerView").classList.add("hidden");
    $("playerOverlay").classList.add("hidden");
    focusFirstIn(state.tab === "home" ? $("homeView") : $("libraryView"));
  }

  function setOverlayOpen(open) {
    state.overlayOpen = open;
    $("playerOverlay").classList.toggle("hidden", !open);
    if (open) focusFirstIn($("playerOverlay"));
  }

  function setExitModalOpen(open) {
    state.exitModalOpen = open;
    $("exitModal").classList.toggle("hidden", !open);
    focusFirstIn(open ? $("exitModal") : $("appShell"));
  }

  function exitApp() {
    closeStreams();
    if (window.webOS && typeof window.webOS.platformBack === "function") {
      window.webOS.platformBack();
      return;
    }
    window.close();
  }

  function ensureAudio() {
    if (!state.audioCtx) {
      var AC = window.AudioContext || window.webkitAudioContext;
      if (AC) { state.audioCtx = new AC(); state.nextAudioTime = 0; }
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
    var l = buf.getChannelData(0), r = buf.getChannelData(1);
    for (var i = 0; i < frames; i++) {
      l[i] = samples[i * 2] / 32768;
      r[i] = samples[i * 2 + 1] / 32768;
    }
    var src = state.audioCtx.createBufferSource();
    src.buffer = buf;
    src.connect(state.audioCtx.destination);
    var now = state.audioCtx.currentTime;
    if (state.nextAudioTime < now || state.nextAudioTime > now + 0.22) {
      state.nextAudioTime = now + 0.032;
    }
    src.start(state.nextAudioTime);
    state.nextAudioTime += buf.duration;
  }

  function sendFrameAck() {
    if (state.mediaWs && state.mediaWs.readyState === 1) {
      state.mediaWs.send(ACK_PKT);
    }
  }

  function drawJpegFrame(arrayBuf) {
    if (state.decodingFrame) {
      state.pendingFrame = arrayBuf;
      return;
    }
    state.decodingFrame = true;
    var blob = new Blob([arrayBuf], { type: "image/jpeg" });

    var finish = function () {
      state.decodingFrame = false;
      state.fpsCount++;
      sendFrameAck();
      if (state.pendingFrame) {
        var next = state.pendingFrame;
        state.pendingFrame = null;
        drawJpegFrame(next);
      }
    };

    if (typeof window.createImageBitmap === "function") {
      window.createImageBitmap(blob).then(function (bmp) {
        paintCentered(bmp, bmp.width, bmp.height);
        if (typeof bmp.close === "function") bmp.close();
        finish();
      }).catch(finish);
      return;
    }

    var url = URL.createObjectURL(blob);
    var img = new Image();
    img.onload = function () {
      paintCentered(img, img.naturalWidth, img.naturalHeight);
      URL.revokeObjectURL(url);
      finish();
    };
    img.onerror = function () { URL.revokeObjectURL(url); finish(); };
    img.src = url;
  }

  function paintCentered(source, sw, sh) {
    if (!sw || !sh) return;
    var cw = canvas.width, ch = canvas.height;
    var scale = Math.min(cw / sw, ch / sh);
    var dw = Math.round(sw * scale);
    var dh = Math.round(sh * scale);
    var dx = Math.round((cw - dw) / 2);
    var dy = Math.round((ch - dh) / 2);
    if (dx > 0 || dy > 0) {
      ctx2d.fillStyle = "#000000";
      ctx2d.fillRect(0, 0, cw, ch);
    }
    ctx2d.imageSmoothingEnabled = sw >= 640;
    ctx2d.drawImage(source, dx, dy, dw, dh);
  }

  function supportsWebRtc() {
    return typeof window.RTCPeerConnection === "function";
  }

  function supportsH264Mse() {
    return typeof window.MediaSource === "function" &&
      (MediaSource.isTypeSupported('video/mp4; codecs="avc1.42402a"') ||
       MediaSource.isTypeSupported('video/mp4; codecs="avc1.42E01F"'));
  }

  function requestWakeLock() {
    if (navigator.wakeLock && typeof navigator.wakeLock.request === "function") {
      navigator.wakeLock.request("screen").then(function (lock) {
        state.wakeLock = lock;
      }).catch(function () {});
    }
  }

  function releaseWakeLock() {
    if (state.wakeLock) {
      try { state.wakeLock.release(); } catch (_) {}
      state.wakeLock = null;
    }
  }

  function initWebOSScreenSaverBlocker() {
    if (state.screenSaverBridge || typeof window.PalmServiceBridge !== "function") return;
    try {
      var clientName = "com.reemu.tv";
      var bridge = new window.PalmServiceBridge();
      bridge.onservicecallback = function (raw) {
        try {
          var res = JSON.parse(raw);
          // webOS pergunta ao app se pode ativar o descanso de tela;
          // respondemos ack: false enquanto o usuário está jogando ou usando o controle BT.
          if (res && (res.inquire || typeof res.timestamp !== "undefined")) {
            var recentPad = (Date.now() - state.lastGamepadActivity) < 180000;
            var block = !!(state.playing || recentPad);
            var reply = new window.PalmServiceBridge();
            reply.call(
              "luna://com.webos.service.tvpower/power/responseScreenSaverRequest",
              JSON.stringify({ clientName: clientName, ack: !block })
            );
          }
        } catch (_) {}
      };
      bridge.call(
        "luna://com.webos.service.tvpower/power/registerScreenSaverRequest",
        JSON.stringify({ subscribe: true, clientName: clientName })
      );
      state.screenSaverBridge = bridge;
    } catch (_) {}
  }

  function recreateVideoElement() {
    var parent = $("playerView");
    if (!parent) return videoEl;
    if (videoEl) {
      try { videoEl.pause(); } catch (_) {}
      if (state.mseBlobUrl) {
        try { URL.revokeObjectURL(state.mseBlobUrl); } catch (_) {}
        state.mseBlobUrl = null;
      }
      if (videoEl.parentNode) {
        videoEl.parentNode.removeChild(videoEl);
      }
    }
    // No LG webOS (Starfish UMS / Chromium 87), chamar video.load() com src vazio
    // trava o pipeline MSE permanentemente. Recriar o elemento <video> garante
    // abertura limpa de MediaSource em toda troca de jogo.
    var fresh = document.createElement("video");
    fresh.id = "videoPlayer";
    fresh.className = "video-player hidden";
    fresh.autoplay = true;
    fresh.muted = true;
    fresh.setAttribute("autoplay", "");
    fresh.setAttribute("muted", "");
    fresh.setAttribute("playsinline", "");
    parent.insertBefore(fresh, canvas);
    videoEl = fresh;
    return videoEl;
  }

  function teardownWebRtc() {
    clearTimeout(state.rtcWatchdogTimer);
    state.rtcWatchdogTimer = null;
    if (state.rtcPc) {
      try { state.rtcPc.ontrack = null; } catch (_) {}
      try { state.rtcPc.onconnectionstatechange = null; } catch (_) {}
      try { state.rtcPc.close(); } catch (_) {}
      state.rtcPc = null;
    }
    if (videoEl && videoEl.srcObject) {
      try { videoEl.pause(); } catch (_) {}
      try { videoEl.srcObject = null; } catch (_) {}
      recreateVideoElement();
    }
  }

  function teardownMse() {
    teardownWebRtc();
    clearInterval(state.mseChaseTimer);
    state.mseChaseTimer = null;
    clearTimeout(state.mseWatchdogTimer);
    state.mseWatchdogTimer = null;
    state.mseInitSegment = null;
    state.mseInitSent = false;
    state.mseQueue = [];
    state.mseReady = false;
    state.sourceBuffer = null;
    if (state.mse) {
      try {
        if (state.mse.readyState === "open") state.mse.endOfStream();
      } catch (_) {}
      state.mse = null;
    }
    if (videoEl && (videoEl.src || state.mseBlobUrl)) {
      recreateVideoElement();
    } else if (videoEl) {
      videoEl.classList.add("hidden");
    }
    canvas.classList.remove("hidden");
    state.streamMode = "jpeg";
    state.lastVideoFrames = 0;
  }

  function flushMseQueue() {
    var sb = state.sourceBuffer;
    if (!sb || !state.mseReady || sb.updating) return;

    // Garante que o segmento de inicialização (ftyp+moov) sempre seja anexado primeiro
    if (state.mseInitSegment && !state.mseInitSent) {
      state.mseInitSent = true;
      try {
        sb.appendBuffer(state.mseInitSegment);
      } catch (_) {
        state.mseInitSent = false;
      }
      return;
    }
    if (!state.mseInitSent) return;

    // Mantém apenas os últimos 2 segundos de buffer em RAM na TV
    if (videoEl.currentTime > 4 && videoEl.buffered.length > 0) {
      var start = videoEl.buffered.start(0);
      var trimEnd = videoEl.currentTime - 2.0;
      if (trimEnd > start + 1.0) {
        try {
          sb.remove(start, trimEnd);
          return;
        } catch (_) {}
      }
    }

    if (state.mseQueue.length === 0) return;
    // Se a fila acumular (Wi-Fi oscilou), descarta fragmentos antigos para manter baixa latência
    if (state.mseQueue.length > 32) {
      state.mseQueue.splice(0, state.mseQueue.length - 4);
    }
    var chunk = state.mseQueue.shift();
    try {
      sb.appendBuffer(chunk);
    } catch (_) {
      state.mseQueue = [];
    }
  }

  function setupH264Mse(codec) {
    teardownMse();
    var mime = 'video/mp4; codecs="' + (codec || "avc1.42402a") + '"';
    if (!MediaSource.isTypeSupported(mime)) {
      mime = 'video/mp4; codecs="avc1.42E01F"';
    }
    if (!MediaSource.isTypeSupported(mime)) {
      return false;
    }

    var ms = new MediaSource();
    state.mse = ms;
    state.streamMode = "h264";
    videoEl.classList.remove("hidden");
    canvas.classList.add("hidden");
    videoEl.muted = true; // áudio vem pelo WebAudio PCM sem latência

    var opened = false;
    var onSourceOpen = function () {
      if (opened || state.mse !== ms) return;
      opened = true;
      try {
        var sb = ms.addSourceBuffer(mime);
        sb.mode = "segments";
        sb.addEventListener("updateend", flushMseQueue);
        state.sourceBuffer = sb;
        state.mseReady = true;
        flushMseQueue();
        videoEl.play().catch(function () {});
      } catch (_) {
        teardownMse();
      }
    };

    // IMPORTANTE no LG webOS: registrar `sourceopen` SEMPRE antes de atribuir `videoEl.src`
    ms.addEventListener("sourceopen", onSourceOpen);
    var blobUrl = URL.createObjectURL(ms);
    state.mseBlobUrl = blobUrl;
    videoEl.src = blobUrl;
    if (ms.readyState === "open") {
      onSourceOpen();
    }

    // Watchdog: se em 4,5 s o decodificador HW não renderizar nenhum quadro, cai para JPEG
    state.mseWatchdogTimer = setTimeout(function () {
      if (!state.playing || state.streamMode !== "h264") return;
      var decoded = (videoEl && typeof videoEl.getVideoPlaybackQuality === "function")
        ? (videoEl.getVideoPlaybackQuality().totalVideoFrames || 0)
        : 0;
      if (decoded === 0 && videoEl.readyState < 2) {
        connectMediaStream("jpeg");
      }
    }, 4500);

    // Perseguição suave de borda ao vivo sem dar seek agressivo:
    // no decodificador HW da LG webOS (Starfish), cada seek limpa o pipeline
    // e derruba o FPS esperando o próximo keyframe. Usamos ajuste suave de
    // playbackRate e só fazemos seek no gap inicial ou se o atraso passar de 1,2 s.
    state.mseChaseTimer = setInterval(function () {
      if (!state.playing || state.streamMode !== "h264" || !videoEl) return;
      if (videoEl.buffered && videoEl.buffered.length > 0) {
        var start = videoEl.buffered.start(0);
        var end = videoEl.buffered.end(videoEl.buffered.length - 1);
        var lag = end - videoEl.currentTime;
        if (videoEl.currentTime < start || lag > 1.5) {
          videoEl.currentTime = Math.max(start, end - 0.15);
          videoEl.playbackRate = 1.0;
        } else if (lag > 0.35) {
          videoEl.playbackRate = 1.25;
        } else if (lag > 0.16) {
          videoEl.playbackRate = 1.06;
        } else {
          videoEl.playbackRate = 1.0;
        }
      }
      if (videoEl.paused && videoEl.readyState >= 2) {
        videoEl.play().catch(function () {});
      }
    }, 200);

    return true;
  }

  function startWebRtcVideo() {
    if (!state.activeHost || !supportsWebRtc()) return false;
    teardownMse();
    recreateVideoElement();

    var pc = new window.RTCPeerConnection({ iceServers: [] });
    state.rtcPc = pc;
    state.streamMode = "webrtc";
    state.lastVideoFrames = 0;
    videoEl.classList.remove("hidden");
    canvas.classList.add("hidden");
    videoEl.muted = true;

    pc.ontrack = function (ev) {
      if (state.rtcPc !== pc) return;
      try {
        // 16 ms (~1 quadro) de de-jitter absorve pequenas oscilações de pacotes UDP
        // no Wi-Fi e elimina engasgos em scrolling horizontal sem adicionar lag perceptível.
        if (ev.receiver && "playoutDelayHint" in ev.receiver) {
          ev.receiver.playoutDelayHint = 0.016;
        }
        if (ev.receiver && "jitterBufferTarget" in ev.receiver) {
          ev.receiver.jitterBufferTarget = 16;
        }
      } catch (_) {}
      var stream = (ev.streams && ev.streams[0]) || new window.MediaStream([ev.track]);
      videoEl.srcObject = stream;
      videoEl.play().catch(function () {});
    };

    pc.onconnectionstatechange = function () {
      if (state.rtcPc !== pc) return;
      if (pc.connectionState === "failed" || pc.connectionState === "disconnected") {
        if (state.playing) {
          connectMediaStream("mse");
        }
      }
    };

    try {
      pc.addTransceiver("video", { direction: "recvonly" });
    } catch (_) {
      connectMediaStream("mse");
      return false;
    }

    var host = state.activeHost;
    pc.createOffer()
      .then(function (offer) { return pc.setLocalDescription(offer); })
      .then(function () {
        return new Promise(function (resolve) {
          if (pc.iceGatheringState === "complete") { resolve(); return; }
          var done = false;
          var finish = function () {
            if (done) return;
            done = true;
            pc.removeEventListener("icegatheringstatechange", onState);
            resolve();
          };
          var onState = function () {
            if (pc.iceGatheringState === "complete") finish();
          };
          pc.addEventListener("icegatheringstatechange", onState);
          setTimeout(finish, 400);
        });
      })
      .then(function () {
        if (state.rtcPc !== pc || !pc.localDescription) return null;
        return apiFetch(host, "/api/v1/webrtc/offer", {
          method: "POST",
          body: JSON.stringify({ sdp: pc.localDescription.sdp, kind: "webos_tv" })
        });
      })
      .then(function (ans) {
        if (!ans || !ans.sdp || state.rtcPc !== pc) return;
        return pc.setRemoteDescription(new window.RTCSessionDescription({ type: "answer", sdp: ans.sdp }));
      })
      .catch(function () {
        if (state.playing && state.rtcPc === pc) {
          connectMediaStream("mse");
        }
      });

    // Watchdog: se em 4,5 s o WebRTC não renderizar quadros (ex.: firewall UDP), cai para MSE/JPEG
    state.rtcWatchdogTimer = setTimeout(function () {
      if (!state.playing || state.rtcPc !== pc) return;
      var decoded = (videoEl && typeof videoEl.getVideoPlaybackQuality === "function")
        ? (videoEl.getVideoPlaybackQuality().totalVideoFrames || 0)
        : 0;
      if (decoded === 0 && pc.connectionState !== "connected") {
        connectMediaStream("mse");
      }
    }, 4500);

    return true;
  }

  function connectMediaStream(fallbackMode) {
    closeMediaStream();
    if (!state.activeHost) return;
    requestWakeLock();

    var useWebRtc = !fallbackMode && supportsWebRtc();
    var codecParam;
    if (useWebRtc) {
      if (!startWebRtcVideo()) return;
      codecParam = "&codec=audio";
    } else if (fallbackMode !== "jpeg" && supportsH264Mse()) {
      codecParam = "&codec=h264";
    } else {
      codecParam = "";
    }
    var url = wsBaseUrl(state.activeHost) + "/ws/media?kind=webos_tv" + codecParam +
      "&token=" + encodeURIComponent(state.activeHost.token);
    var ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    state.mediaWs = ws;

    ws.onmessage = function (ev) {
      if (typeof ev.data === "string") {
        try {
          var msg = JSON.parse(ev.data);
          if (msg && msg.type === "h264_init") {
            setupH264Mse(msg.codec);
          }
        } catch (_) {}
        return;
      }
      if (!(ev.data instanceof ArrayBuffer)) return;
      var bytes = new Uint8Array(ev.data);
      if (bytes.length > 8 && bytes[0] === 0x52 && bytes[1] === 0x41 &&
          bytes[2] === 0x55 && bytes[3] === 0x44) {
        playPcmPacket(ev.data);
        return;
      }
      if (bytes.length > 5 && bytes[0] === 0x46 && bytes[1] === 0x4D &&
          bytes[2] === 0x50 && bytes[3] === 0x34) {
        // Pacote FMP4: byte 4 = 0 (init ftyp+moov) ou 1 (fragment moof+mdat)
        var kind = bytes[4];
        var payload = bytes.slice(5);
        if (kind === 0) {
          state.mseInitSegment = payload;
          state.mseInitSent = false;
        } else {
          state.mseQueue.push(payload);
        }
        flushMseQueue();
        return;
      }
      drawJpegFrame(ev.data);
    };
    ws.onclose = function () {
      if (state.playing && state.mediaWs === ws) {
        showToast(t("player.reconnecting"));
        state.reconnectTimer = setTimeout(connectMediaStream, 1200);
      }
    };
  }

  function closeMediaStream() {
    clearTimeout(state.reconnectTimer);
    teardownMse();
    releaseWakeLock();
    if (state.mediaWs) { try { state.mediaWs.close(); } catch (_) {} state.mediaWs = null; }
  }

  function connectInputStream() {
    if (!state.activeHost) return;
    if (state.inputWs && state.inputWs.readyState <= 1) return;
    var url = wsBaseUrl(state.activeHost) + "/ws/input?name=LG-webOS-TV&token=" +
      encodeURIComponent(state.activeHost.token);
    var ws = new WebSocket(url);
    state.inputWs = ws;
    ws.onclose = function () {
      if (state.activeHost && state.inputWs === ws) setTimeout(connectInputStream, 1500);
    };
  }

  function closeStreams() {
    closeMediaStream();
    if (state.inputWs) { try { state.inputWs.close(); } catch (_) {} state.inputWs = null; }
  }

  // --- Conexão e pareamento ---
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
      var row = document.createElement("div");
      row.className = "host-row";
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "host-card focusable";
      btn.innerHTML = '<div class="host-name"></div><div class="host-addr"></div>';
      btn.querySelector(".host-name").textContent = h.name || "ReEmu PC";
      btn.querySelector(".host-addr").textContent = h.ip + ":" + h.port;
      btn.onclick = function () { connectToHost(h); };

      var del = document.createElement("button");
      del.type = "button";
      del.className = "btn btn-ghost focusable";
      del.textContent = t("connect.removeHost");
      del.onclick = function () {
        state.hosts = state.hosts.filter(function (x) { return x.id !== h.id; });
        saveHosts();
        renderSavedHosts();
        focusFirstIn($("connectView"));
      };

      row.appendChild(btn);
      row.appendChild(del);
      listEl.appendChild(row);
    });
  }

  function extractIpv4Prefix(ip) {
    var m = /^(\d{1,3}\.\d{1,3}\.\d{1,3})\.\d{1,3}$/.exec((ip || "").trim());
    return m ? m[1] : null;
  }

  function detectLocalIpv4Prefix() {
    return new Promise(function (resolve) {
      if (typeof window.RTCPeerConnection !== "function") {
        resolve(null);
        return;
      }
      var settled = false;
      var pc = null;
      var finish = function (prefix) {
        if (settled) return;
        settled = true;
        if (pc) { try { pc.close(); } catch (_) {} pc = null; }
        resolve(prefix);
      };
      try {
        pc = new window.RTCPeerConnection({ iceServers: [] });
        pc.createDataChannel("lan-probe");
        pc.onicecandidate = function (ev) {
          if (!ev || !ev.candidate || !ev.candidate.candidate) {
            if (ev && !ev.candidate) finish(null);
            return;
          }
          var match = /(\b(?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3})\.\d{1,3}\b/.exec(
            ev.candidate.candidate
          );
          if (match) finish(match[1]);
        };
        pc.createOffer()
          .then(function (offer) { return pc.setLocalDescription(offer); })
          .catch(function () { finish(null); });
        setTimeout(function () { finish(null); }, 350);
      } catch (_) {
        finish(null);
      }
    });
  }

  function renderDiscoveredHosts() {
    var listEl = $("discoveredHostsList");
    var hintEl = $("discoverHint");
    var btnEl = $("discoverHostsBtn");
    if (!listEl || !hintEl) return;
    listEl.innerHTML = "";
    if (btnEl) btnEl.disabled = state.discovering;

    if (state.discoveredHosts.length === 0) {
      hintEl.classList.remove("hidden");
      if (state.discovering) {
        hintEl.textContent = t("connect.discoverScanning");
      } else if (state.discoveryDoneOnce) {
        hintEl.textContent = t("connect.discoverNone");
      } else {
        hintEl.textContent = t("connect.discoverIdle");
      }
      return;
    }

    hintEl.classList.toggle("hidden", !state.discovering);
    if (state.discovering) hintEl.textContent = t("connect.discoverScanning");

    state.discoveredHosts.forEach(function (found) {
      var row = document.createElement("div");
      row.className = "host-row";
      var btn = document.createElement("button");
      btn.type = "button";
      btn.className = "host-card focusable";
      btn.innerHTML = '<div class="host-name"></div><div class="host-addr"></div>';
      btn.querySelector(".host-name").textContent = found.hostName || ("ReEmu (" + found.ip + ")");
      btn.querySelector(".host-addr").textContent = found.ip + ":" + found.port;
      btn.onclick = function () {
        var saved = state.hosts.find(function (h) {
          return h.ip === found.ip && h.port === found.port && h.token;
        });
        if (saved) {
          connectToHost(saved);
          return;
        }
        $("hostIpInput").value = found.ip;
        $("hostPortInput").value = String(found.port);
        setConnectStatus(t("connect.foundHost", { name: found.hostName || found.ip }), false);
        focusElement($("pinInput"));
      };
      row.appendChild(btn);
      listEl.appendChild(row);
    });
  }

  function probeReemuPing(ip, port, timeoutMs) {
    return new Promise(function (resolve) {
      var ctrl = typeof window.AbortController === "function" ? new window.AbortController() : null;
      var timer = setTimeout(function () {
        if (ctrl) { try { ctrl.abort(); } catch (_) {} }
        resolve(null);
      }, timeoutMs);
      var opts = ctrl ? { signal: ctrl.signal } : {};
      fetch("http://" + ip + ":" + port + "/api/v1/ping", opts)
        .then(function (r) { return r.ok ? r.json() : null; })
        .then(function (data) {
          clearTimeout(timer);
          if (data && data.service === "reemu-remote-play") {
            resolve({
              ip: ip,
              port: port,
              hostName: data.hostName || ("ReEmu (" + ip + ")"),
              hostUuid: data.hostUuid || ""
            });
          } else {
            resolve(null);
          }
        })
        .catch(function () {
          clearTimeout(timer);
          resolve(null);
        });
    });
  }

  function discoverLanHosts() {
    if (state.discovering) return;
    state.discovering = true;
    state.discoveryDoneOnce = true;
    state.discoveredHosts = [];
    renderDiscoveredHosts();

    var port = parseInt($("hostPortInput").value, 10) || 47990;
    detectLocalIpv4Prefix().then(function (rtcPrefix) {
      var prefixes = [];
      var addPrefix = function (p) {
        if (p && prefixes.indexOf(p) === -1) prefixes.push(p);
      };
      addPrefix(rtcPrefix);
      addPrefix(extractIpv4Prefix($("hostIpInput").value));
      state.hosts.forEach(function (h) { addPrefix(extractIpv4Prefix(h.ip)); });
      ["192.168.0", "192.168.1", "192.168.15", "192.168.100", "10.0.0"].forEach(addPrefix);

      var maxSubnets = rtcPrefix ? 2 : 4;
      var selectedPrefixes = prefixes.slice(0, maxSubnets);
      var targets = [];
      for (var s = 0; s < selectedPrefixes.length; s++) {
        for (var hostNum = 1; hostNum <= 254; hostNum++) {
          targets.push(selectedPrefixes[s] + "." + hostNum);
        }
      }

      var cursor = 0;
      var concurrency = 28;
      var activeWorkers = 0;

      var finishIfDone = function () {
        if (activeWorkers === 0 && cursor >= targets.length) {
          state.discovering = false;
          renderDiscoveredHosts();
        }
      };

      var spawnWorker = function () {
        if (cursor >= targets.length || state.tab !== "connect") {
          if (state.tab !== "connect") cursor = targets.length;
          finishIfDone();
          return;
        }
        var ip = targets[cursor++];
        activeWorkers++;
        probeReemuPing(ip, port, 420).then(function (hit) {
          activeWorkers--;
          if (hit) {
            var exists = state.discoveredHosts.some(function (x) {
              return x.ip === hit.ip && x.port === hit.port;
            });
            if (!exists) {
              state.discoveredHosts.push(hit);
              if (!$("hostIpInput").value) {
                $("hostIpInput").value = hit.ip;
              }
              renderDiscoveredHosts();
            }
          }
          spawnWorker();
        });
      };

      for (var w = 0; w < concurrency; w++) {
        spawnWorker();
      }
    });
  }

  function readHostForm() {
    return {
      ip: ($("hostIpInput").value || "").trim(),
      port: parseInt($("hostPortInput").value, 10) || 47990,
      pin: ($("pinInput").value || "").trim()
    };
  }

  function testHost() {
    var f = readHostForm();
    if (!f.ip) { setConnectStatus(t("connect.unreachable"), true); return; }
    setConnectStatus(t("connect.testing"), false);
    fetch("http://" + f.ip + ":" + f.port + "/api/v1/ping")
      .then(function (r) { if (!r.ok) throw new Error(); return r.json(); })
      .then(function (info) {
        setConnectStatus(t("connect.foundHost", { name: info.hostName || f.ip }), false);
        focusElement($("pinInput"));
      })
      .catch(function () { setConnectStatus(t("connect.unreachable"), true); });
  }

  function pairHost() {
    var f = readHostForm();
    if (!f.ip) { setConnectStatus(t("connect.unreachable"), true); return; }
    if (f.pin.length !== 4) { setConnectStatus(t("connect.pinInvalid"), true); return; }
    setConnectStatus(t("connect.pairing"), false);
    fetch("http://" + f.ip + ":" + f.port + "/api/v1/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pin: f.pin, name: "LG webOS TV", kind: "webos_tv" })
    })
      .then(function (r) { return r.json().then(function (d) { return { ok: r.ok, data: d }; }); })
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
      .catch(function () { setConnectStatus(t("connect.unreachable"), true); });
  }

  function connectToHost(host) {
    state.activeHost = host;
    saveHosts();
    Promise.all([
      apiFetch(host, "/api/v1/info"),
      apiFetch(host, "/api/v1/library")
    ])
      .then(function (results) {
        var info = results[0], lib = results[1];
        if (info && info.hostName) { host.name = info.hostName; saveHosts(); }
        state.games = (lib && lib.games) || [];
        $("hostBadge").textContent = host.name || host.ip;
        $("resumeGameBtn").classList.toggle("hidden", !(info && info.activeRomId));
        connectInputStream();
        setTab("home");
      })
      .catch(function (err) {
        if (err && err.message === "UNAUTHORIZED") {
          setConnectStatus(t("connect.pinInvalid"), true);
          $("hostIpInput").value = host.ip;
          $("hostPortInput").value = String(host.port);
        } else {
          setConnectStatus(t("connect.unreachable"), true);
        }
        setTab("connect");
      });
  }

  // --- Gamepad Bluetooth/USB a 125 Hz (desacoplado da renderização de vídeo!) ---
  function pollGamepadsFast() {
    var pads = navigator.getGamepads ? navigator.getGamepads() : [];
    var connected = 0;
    var now = Date.now();

    for (var p = 0; p < Math.min(pads.length, 4); p++) {
      var gp = pads[p];
      if (!gp) continue;
      connected++;

      var pressed = function (idx) { return !!(gp.buttons[idx] && gp.buttons[idx].pressed); };
      var ax0 = gp.axes[0] || 0, ax1 = gp.axes[1] || 0;
      var ax2 = gp.axes[2] || 0, ax3 = gp.axes[3] || 0;

      // Marca atividade do controle BT para impedir o screensaver da LG TV
      if (Math.abs(ax0) > 0.35 || Math.abs(ax1) > 0.35 || Math.abs(ax2) > 0.35 || Math.abs(ax3) > 0.35) {
        state.lastGamepadActivity = now;
      } else {
        for (var bi = 0; bi < gp.buttons.length; bi++) {
          if (gp.buttons[bi] && gp.buttons[bi].pressed) {
            state.lastGamepadActivity = now;
            break;
          }
        }
      }

      // Navegação nos menus (Controle 1)
      if (p === 0 && (!state.playing || state.overlayOpen || state.exitModalOpen)) {
        if (now - state.lastNavTime > 170) {
          if (pressed(12) || ax1 < -0.6) { moveFocus("up"); state.lastNavTime = now; }
          else if (pressed(13) || ax1 > 0.6) { moveFocus("down"); state.lastNavTime = now; }
          else if (pressed(14) || ax0 < -0.6) { moveFocus("left"); state.lastNavTime = now; }
          else if (pressed(15) || ax0 > 0.6) { moveFocus("right"); state.lastNavTime = now; }
          else if (pressed(0)) {
            if (document.activeElement) document.activeElement.click();
            state.lastNavTime = now + 90;
          } else if (pressed(1)) {
            handleBackKey();
            state.lastNavTime = now + 110;
          }
        }
      }

      var menuNow = pressed(16) || (pressed(8) && pressed(9));
      if (p === 0 && menuNow && !state.lastMenuBtn && state.playing) {
        setOverlayOpen(!state.overlayOpen);
      }
      if (p === 0) state.lastMenuBtn = menuNow;

      // Envio instantâneo por evento de mudança (+ heartbeat a cada 120ms)
      if (state.playing && !state.overlayOpen &&
          state.inputWs && state.inputWs.readyState === 1) {
        var mask = 0;
        if (pressed(0)) mask |= (1 << 0);
        if (pressed(2)) mask |= (1 << 1);
        if (pressed(8)) mask |= (1 << 2);
        if (pressed(9)) mask |= (1 << 3);
        if (pressed(12) || ax1 < -0.45) mask |= (1 << 4);
        if (pressed(13) || ax1 > 0.45) mask |= (1 << 5);
        if (pressed(14) || ax0 < -0.45) mask |= (1 << 6);
        if (pressed(15) || ax0 > 0.45) mask |= (1 << 7);
        if (pressed(1)) mask |= (1 << 8);
        if (pressed(3)) mask |= (1 << 9);
        if (pressed(4)) mask |= (1 << 10);
        if (pressed(5)) mask |= (1 << 11);
        if (pressed(6)) mask |= (1 << 12);
        if (pressed(7)) mask |= (1 << 13);
        if (pressed(10)) mask |= (1 << 14);
        if (pressed(11)) mask |= (1 << 15);

        var lx = Math.abs(ax0) < 0.08 ? 0 : Math.round(ax0 * 32767);
        var ly = Math.abs(ax1) < 0.08 ? 0 : Math.round(ax1 * 32767);
        var rx = Math.abs(ax2) < 0.08 ? 0 : Math.round(ax2 * 32767);
        var ry = Math.abs(ax3) < 0.08 ? 0 : Math.round(ax3 * 32767);
        var l2 = Math.round(((gp.buttons[6] && gp.buttons[6].value) || 0) * 32767);
        var r2 = Math.round(((gp.buttons[7] && gp.buttons[7].value) || 0) * 32767);

        var sig = mask + "|" + lx + "|" + ly + "|" + rx + "|" + ry + "|" + l2 + "|" + r2;
        if (sig !== state.lastPadState[p] || (now - state.lastPadSendAt[p]) >= 120) {
          state.lastPadState[p] = sig;
          state.lastPadSendAt[p] = now;
          var pkt = new ArrayBuffer(18);
          var dv = new DataView(pkt);
          dv.setUint8(0, 1);
          dv.setUint8(1, p);
          dv.setUint16(2, mask, true);
          dv.setInt16(4, lx, true);
          dv.setInt16(6, ly, true);
          dv.setInt16(8, rx, true);
          dv.setInt16(10, ry, true);
          dv.setUint16(12, l2, true);
          dv.setUint16(14, r2, true);
          dv.setUint16(16, 0, true);
          state.inputWs.send(pkt);
        }
      }
    }

    var badgeText = connected > 0
      ? t("gamepad.active", { count: connected })
      : t("gamepad.none");
    var cls = "pill" + (connected > 0 ? " pill-host" : "");
    $("connectPadBadge").textContent = badgeText;
    $("connectPadBadge").className = cls;
    $("padBadge").textContent = badgeText;
    $("padBadge").className = cls;
  }

  // --- Teclado / Magic Remote LG ---
  function handleBackKey() {
    if (state.exitModalOpen) { setExitModalOpen(false); return; }
    if (state.playing) { setOverlayOpen(!state.overlayOpen); return; }
    if (state.detailGame) { closeDetail(); return; }
    if (state.tab === "library" || state.tab === "favorites") { setTab("home"); return; }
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

    if (state.playing && !state.overlayOpen) {
      if (code === KEY_RED) { e.preventDefault(); quickSave(); return; }
      if (code === KEY_GREEN) { e.preventDefault(); quickLoad(); return; }
      if (code === KEY_YELLOW) { e.preventDefault(); toggleAudio(); return; }
      if (code === KEY_BLUE || code === 13) { e.preventDefault(); setOverlayOpen(true); return; }
    }

    if (activeTag === "INPUT" && (code === 37 || code === 39)) return;
    if (code === 37) { e.preventDefault(); moveFocus("left"); }
    else if (code === 38) { e.preventDefault(); moveFocus("up"); }
    else if (code === 39) { e.preventDefault(); moveFocus("right"); }
    else if (code === 40) { e.preventDefault(); moveFocus("down"); }
  });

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
    closePlayerView();
  }

  document.addEventListener("visibilitychange", function () {
    if (document.hidden && state.playing) closeMediaStream();
    else if (!document.hidden && state.playing) connectMediaStream();
  });

  // --- Bindings ---
  $("navHomeBtn").onclick = function () { setTab("home"); };
  $("navLibraryBtn").onclick = function () { setTab("library"); };
  $("navFavBtn").onclick = function () { setTab("favorites"); };
  $("navConnectBtn").onclick = function () { setTab("connect"); };

  var cycleLanguage = function () {
    window.ReemuI18n.cycle();
    if (state.tab === "home") renderHome();
    else if (state.tab === "library" || state.tab === "favorites") renderLibrary();
    else { renderSavedHosts(); renderDiscoveredHosts(); }
  };
  $("langToggleBtn").onclick = cycleLanguage;
  $("railLangBtn").onclick = cycleLanguage;

  $("testHostBtn").onclick = testHost;
  $("pairBtn").onclick = pairHost;
  $("discoverHostsBtn").onclick = discoverLanHosts;
  $("resumeGameBtn").onclick = function () { openPlayerView(state.activeGame); };
  $("refreshLibBtn").onclick = function () { if (state.activeHost) connectToHost(state.activeHost); };

  $("homePlayBtn").onclick = function () { if (state.heroGame) launchGame(state.heroGame); };
  $("homeDetailBtn").onclick = function () { if (state.heroGame) openDetail(state.heroGame); };
  $("sortBtn").onclick = function () {
    var order = ["recent", "alpha", "played"];
    state.sortMode = order[(order.indexOf(state.sortMode) + 1) % order.length];
    renderLibrary();
  };

  $("detailPlayBtn").onclick = function () { if (state.detailGame) launchGame(state.detailGame); };
  $("detailCloseBtn").onclick = closeDetail;

  $("ovResumeBtn").onclick = function () { setOverlayOpen(false); ensureAudio(); };
  $("ovAudioBtn").onclick = toggleAudio;
  $("ovPauseBtn").onclick = pauseCore;
  $("ovSaveBtn").onclick = quickSave;
  $("ovLoadBtn").onclick = quickLoad;
  $("ovExitBtn").onclick = stopAndReturnToLibrary;

  $("exitCancelBtn").onclick = function () { setExitModalOpen(false); };
  $("exitConfirmBtn").onclick = exitApp;

  // --- Boot ---
  initWebOSScreenSaverBlocker();
  window.ReemuI18n.apply();
  updateClock();
  setInterval(updateClock, 15000);
  setInterval(pollGamepadsFast, 8); // 125 Hz independente do frame rate de vídeo
  setInterval(function () {
    if (state.playing) {
      if ((state.streamMode === "webrtc" || state.streamMode === "h264") && videoEl &&
          typeof videoEl.getVideoPlaybackQuality === "function") {
        var total = videoEl.getVideoPlaybackQuality().totalVideoFrames || 0;
        var delta = Math.max(0, total - state.lastVideoFrames);
        state.lastVideoFrames = total;
        var tag = state.streamMode === "webrtc" ? "WebRTC HW · " : "H.264 HW · ";
        $("streamFpsBadge").textContent = tag + delta + " fps";
      } else {
        $("streamFpsBadge").textContent = "JPEG · " + state.fpsCount + " fps";
      }
    }
    state.fpsCount = 0;
  }, 1000);

  var lastId = localStorage.getItem(STORAGE_ACTIVE);
  var autoHost = state.hosts.find(function (h) { return h.id === lastId; }) || state.hosts[0];
  if (autoHost) connectToHost(autoHost);
  else setTab("connect");
})();
