//! Clientes web embutidos servidos diretamente pela LAN pelo ReEmu Desktop:
//! - `/tv`: interface 10-foot (Google TV / Android TV / Smart TV / navegador)
//!   com navegação por biblioteca, capas, streaming ao vivo vídeo+áudio e
//!   suporte nativo a controles Bluetooth via Web Gamepad API;
//! - `/receiver`: Custom Web Receiver para Google Chromecast (`urn:x-cast:com.reemu.cast`);
//! - `/gamepad`: controle Wi-Fi (ponte Bluetooth de celular/tablet + gamepad
//!   virtual multi-touch para jogar na TV ou navegar na biblioteca).

pub const TV_CLIENT_HTML: &str = r##"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1" />
<title>ReEmu TV</title>
<style>
  :root {
    --bg: #0e1015; --surface: #181c24; --surface2: #222834; --accent: #107c10;
    --accent2: #2ea043; --text: #f3f5f8; --muted: #9aa4b2; --ring: #6ee7b7;
  }
  * { box-sizing: border-box; user-select: none; }
  html, body { margin: 0; height: 100%; background: var(--bg); color: var(--text); font-family: system-ui, -apple-system, Segoe UI, Roboto, sans-serif; overflow: hidden; }
  .shell { display: flex; flex-direction: column; height: 100%; }
  header { display: flex; align-items: center; justify-content: space-between; padding: 18px 36px; background: linear-gradient(180deg, rgba(24,28,36,.95), rgba(14,16,21,.6)); gap: 16px; }
  .brand { font-size: 26px; font-weight: 700; letter-spacing: .04em; display: flex; align-items: center; gap: 12px; }
  .pill { font-size: 13px; padding: 4px 10px; border-radius: 999px; background: var(--surface2); color: var(--muted); }
  .pill.ok { background: rgba(46,160,67,.22); color: #86efac; }
  .platforms { display: flex; gap: 10px; padding: 8px 36px 14px; overflow-x: auto; }
  .chip { background: var(--surface); color: var(--text); border: 2px solid transparent; border-radius: 999px; padding: 8px 18px; font-size: 15px; cursor: pointer; white-space: nowrap; }
  .chip.active { background: var(--accent); }
  .chip:focus { outline: none; border-color: var(--ring); }
  main { flex: 1; overflow-y: auto; padding: 12px 36px 36px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(185px, 1fr)); gap: 20px; }
  .card { background: var(--surface); border-radius: 12px; overflow: hidden; border: 3px solid transparent; cursor: pointer; display: flex; flex-direction: column; text-align: left; color: var(--text); padding: 0; transition: transform .12s ease; }
  .card:focus, .card:hover { outline: none; border-color: var(--ring); transform: translateY(-2px); }
  .cover { aspect-ratio: 3/4; background: #12151c; width: 100%; object-fit: cover; display: block; }
  .meta { padding: 10px 12px; }
  .title { font-size: 15px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { font-size: 12px; color: var(--muted); margin-top: 3px; }
  .center { display: flex; flex-direction: column; align-items: center; justify-content: center; height: 100%; gap: 16px; padding: 24px; text-align: center; }
  .pin-box { background: var(--surface); padding: 28px 32px; border-radius: 16px; max-width: 420px; width: 100%; display: flex; flex-direction: column; gap: 14px; }
  input { background: var(--bg); color: var(--text); border: 2px solid var(--surface2); border-radius: 10px; padding: 14px; font-size: 24px; text-align: center; letter-spacing: .3em; }
  input:focus { outline: none; border-color: var(--ring); }
  button.primary { background: var(--accent); color: #fff; border: 2px solid transparent; border-radius: 10px; padding: 12px 20px; font-size: 16px; font-weight: 600; cursor: pointer; }
  button.primary:focus { outline: none; border-color: var(--ring); }
  #player { position: fixed; inset: 0; background: #000; display: none; flex-direction: column; }
  #player.open { display: flex; }
  #screen { width: 100%; height: 100%; object-fit: contain; background: #000; }
  .hud { position: fixed; top: 16px; right: 20px; display: flex; gap: 10px; z-index: 10; opacity: .88; }
  .hud button { background: rgba(24,28,36,.85); color: #fff; border: 1px solid rgba(255,255,255,.2); border-radius: 8px; padding: 8px 14px; font-size: 14px; cursor: pointer; }
  .hud button:focus { outline: 2px solid var(--ring); }
</style>
</head>
<body>
<div class="shell" id="pairView" style="display:none">
  <div class="center">
    <div class="pin-box">
      <div class="brand" style="justify-content:center">ReEmu TV</div>
      <div style="color:var(--muted);font-size:14px">Digite o PIN de 4 dígitos exibido em Configurações › TV e Transmissão no ReEmu do PC.</div>
      <input id="pinInput" maxlength="4" inputmode="numeric" placeholder="0000" />
      <button class="primary" id="pairBtn">Conectar ao PC</button>
      <div id="pairErr" style="color:#fca5a5;font-size:13px"></div>
    </div>
  </div>
</div>

<div class="shell" id="libView" style="display:none">
  <header>
    <div class="brand">ReEmu <span class="pill" id="hostLabel">PC</span></div>
    <div style="display:flex;gap:10px;align-items:center">
      <span class="pill" id="padStatus">Sem controle BT</span>
      <button class="chip" id="resumeBtn" style="display:none">Voltar ao jogo</button>
      <a class="chip" href="/gamepad" style="text-decoration:none">Controle Wi-Fi</a>
    </div>
  </header>
  <div class="platforms" id="platforms"></div>
  <main><div class="grid" id="grid"></div></main>
</div>

<div id="player">
  <img id="screen" alt="ReEmu Stream" />
  <div class="hud">
    <button id="audioBtn">Ativar áudio</button>
    <button id="pauseBtn">Pausar</button>
    <button id="saveBtn">Salvar rápido</button>
    <button id="exitBtn">Biblioteca</button>
  </div>
</div>

<script>
const qs = new URLSearchParams(location.search);
let token = qs.get("token") || localStorage.getItem("reemu_tv_token") || "";
let games = [];
let selectedPlatform = "ALL";
let mediaWs = null, inputWs = null, audioCtx = null, nextAudioTime = 0, lastMask = -1;

const $ = (id) => document.getElementById(id);

function authHeaders() {
  return token ? { "Authorization": "Bearer " + token } : {};
}

async function api(path, opts = {}) {
  const res = await fetch(path, {
    ...opts,
    headers: { "Content-Type": "application/json", ...authHeaders(), ...(opts.headers || {}) }
  });
  if (res.status === 401) { showPair(); throw new Error("unauthorized"); }
  return res.json();
}

function showPair() {
  $("pairView").style.display = "flex";
  $("libView").style.display = "none";
  $("pinInput").focus();
}

async function doPair() {
  const pin = $("pinInput").value.trim();
  $("pairErr").textContent = "";
  try {
    const res = await fetch("/api/v1/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pin, name: "Google TV / Navegador", kind: "google_tv" })
    });
    const data = await res.json();
    if (!res.ok || !data.token) {
      $("pairErr").textContent = data.error || "PIN inválido ou expirado.";
      return;
    }
    token = data.token;
    localStorage.setItem("reemu_tv_token", token);
    bootLibrary();
  } catch (e) {
    $("pairErr").textContent = "Não foi possível conectar ao PC.";
  }
}

async function bootLibrary() {
  try {
    const info = await api("/api/v1/info");
    $("hostLabel").textContent = info.hostName || "ReEmu PC";
    const lib = await api("/api/v1/library");
    games = lib.games || [];
    $("pairView").style.display = "none";
    $("libView").style.display = "flex";
    if (info.activeRomId) {
      $("resumeBtn").style.display = "inline-block";
    }
    renderPlatforms();
    renderGrid();
    connectInputWs();
  } catch (_) {}
}

function renderPlatforms() {
  const set = new Map([["ALL", "Todos (" + games.length + ")"]]);
  for (const g of games) {
    if (!set.has(g.platformId)) set.set(g.platformId, g.platformName);
  }
  const el = $("platforms");
  el.innerHTML = "";
  for (const [id, label] of set) {
    const b = document.createElement("button");
    b.className = "chip" + (id === selectedPlatform ? " active" : "");
    b.textContent = label;
    b.onclick = () => { selectedPlatform = id; renderPlatforms(); renderGrid(); };
    el.appendChild(b);
  }
}

function renderGrid() {
  const el = $("grid");
  el.innerHTML = "";
  const list = selectedPlatform === "ALL" ? games : games.filter(g => g.platformId === selectedPlatform);
  for (const g of list) {
    const card = document.createElement("button");
    card.className = "card";
    card.innerHTML = `<img class="cover" loading="lazy" src="/api/v1/covers/${encodeURIComponent(g.romId)}?token=${encodeURIComponent(token)}" alt="" />
      <div class="meta"><div class="title"></div><div class="sub"></div></div>`;
    card.querySelector(".title").textContent = g.title;
    card.querySelector(".sub").textContent = g.platformName;
    card.onclick = () => launchGame(g.romId);
    el.appendChild(card);
  }
  const first = el.querySelector(".card");
  if (first) first.focus();
}

async function launchGame(romId) {
  await api("/api/v1/session/launch", { method: "POST", body: JSON.stringify({ romId }) });
  openPlayer();
}

function openPlayer() {
  $("player").classList.add("open");
  $("resumeBtn").style.display = "inline-block";
  connectMediaWs();
  ensureAudio();
}

function closePlayer() {
  $("player").classList.remove("open");
  if (mediaWs) { mediaWs.close(); mediaWs = null; }
}

function ensureAudio() {
  if (!audioCtx) {
    const AC = window.AudioContext || window.webkitAudioContext;
    if (AC) { audioCtx = new AC(); nextAudioTime = 0; }
  }
  if (audioCtx && audioCtx.state === "suspended") audioCtx.resume();
}

function connectMediaWs() {
  if (mediaWs) mediaWs.close();
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  mediaWs = new WebSocket(`${proto}//${location.host}/ws/media?token=${encodeURIComponent(token)}`);
  mediaWs.binaryType = "arraybuffer";
  let prevUrl = null;
  mediaWs.onmessage = (ev) => {
    if (!(ev.data instanceof ArrayBuffer)) return;
    const view = new Uint8Array(ev.data);
    if (view.length > 8 && view[0] === 0x52 && view[1] === 0x41 && view[2] === 0x55 && view[3] === 0x44) {
      // RAUD: PCM stereo i16 LE
      if (!audioCtx || audioCtx.state !== "running") return;
      const dv = new DataView(ev.data);
      const sr = dv.getUint32(4, true);
      const samples = new Int16Array(ev.data, 8);
      const frames = samples.length >> 1;
      if (frames === 0) return;
      const buf = audioCtx.createBuffer(2, frames, sr);
      const l = buf.getChannelData(0), r = buf.getChannelData(1);
      for (let i = 0; i < frames; i++) {
        l[i] = samples[i * 2] / 32768;
        r[i] = samples[i * 2 + 1] / 32768;
      }
      const src = audioCtx.createBufferSource();
      src.buffer = buf;
      src.connect(audioCtx.destination);
      const now = audioCtx.currentTime;
      if (nextAudioTime < now || nextAudioTime > now + 0.18) nextAudioTime = now + 0.025;
      src.start(nextAudioTime);
      nextAudioTime += buf.duration;
      return;
    }
    const blob = new Blob([ev.data], { type: "image/jpeg" });
    const url = URL.createObjectURL(blob);
    $("screen").src = url;
    if (prevUrl) URL.revokeObjectURL(prevUrl);
    prevUrl = url;
  };
}

function connectInputWs() {
  if (inputWs && inputWs.readyState <= 1) return;
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  inputWs = new WebSocket(`${proto}//${location.host}/ws/input?token=${encodeURIComponent(token)}&name=GoogleTV`);
}

// Mapeamento W3C Standard Gamepad -> RetroPad bitmask
// B=0, Y=1, Select=2, Start=3, Up=4, Down=5, Left=6, Right=7, A=8, X=9, L=10, R=11, L2=12, R2=13, L3=14, R3=15
function pollGamepads() {
  const pads = navigator.getGamepads ? navigator.getGamepads() : [];
  let connected = 0;
  for (let p = 0; p < Math.min(pads.length, 4); p++) {
    const gp = pads[p];
    if (!gp) continue;
    connected++;
    const b = (i) => gp.buttons[i] && gp.buttons[i].pressed;
    let mask = 0;
    if (b(0)) mask |= (1 << 0);  // B / Cross
    if (b(2)) mask |= (1 << 1);  // Y / Square
    if (b(8)) mask |= (1 << 2);  // Select
    if (b(9)) mask |= (1 << 3);  // Start
    if (b(12) || (gp.axes[1] || 0) < -0.5) mask |= (1 << 4);
    if (b(13) || (gp.axes[1] || 0) > 0.5) mask |= (1 << 5);
    if (b(14) || (gp.axes[0] || 0) < -0.5) mask |= (1 << 6);
    if (b(15) || (gp.axes[0] || 0) > 0.5) mask |= (1 << 7);
    if (b(1)) mask |= (1 << 8);  // A / Circle
    if (b(3)) mask |= (1 << 9);  // X / Triangle
    if (b(4)) mask |= (1 << 10); // L
    if (b(5)) mask |= (1 << 11); // R
    if (b(6)) mask |= (1 << 12); // L2
    if (b(7)) mask |= (1 << 13); // R2
    if (b(10)) mask |= (1 << 14);
    if (b(11)) mask |= (1 << 15);
    const lx = Math.round((gp.axes[0] || 0) * 32767);
    const ly = Math.round((gp.axes[1] || 0) * 32767);
    const rx = Math.round((gp.axes[2] || 0) * 32767);
    const ry = Math.round((gp.axes[3] || 0) * 32767);
    const l2 = Math.round(((gp.buttons[6] && gp.buttons[6].value) || 0) * 32767);
    const r2 = Math.round(((gp.buttons[7] && gp.buttons[7].value) || 0) * 32767);
    if (inputWs && inputWs.readyState === 1 && ($("player").classList.contains("open") || mask !== lastMask)) {
      lastMask = mask;
      const pkt = new ArrayBuffer(18);
      const dv = new DataView(pkt);
      dv.setUint8(0, 1); // tipo 1 = estado gamepad
      dv.setUint8(1, p);
      dv.setUint16(2, mask, true);
      dv.setInt16(4, lx, true);
      dv.setInt16(6, ly, true);
      dv.setInt16(8, rx, true);
      dv.setInt16(10, ry, true);
      dv.setUint16(12, l2, true);
      dv.setUint16(14, r2, true);
      dv.setUint16(16, b(16) ? 1 : 0, true);
      inputWs.send(pkt);
    }
  }
  const el = $("padStatus");
  if (connected > 0) {
    el.textContent = connected + " controle(s) BT ativo(s)";
    el.className = "pill ok";
  } else {
    el.textContent = "Sem controle BT";
    el.className = "pill";
  }
  requestAnimationFrame(pollGamepads);
}

$("pairBtn").onclick = doPair;
$("pinInput").onkeydown = (e) => { if (e.key === "Enter") doPair(); };
$("resumeBtn").onclick = openPlayer;
$("audioBtn").onclick = ensureAudio;
$("pauseBtn").onclick = () => api("/api/v1/session/pause", { method: "POST" });
$("saveBtn").onclick = () => api("/api/v1/session/savestate", { method: "POST" });
$("exitBtn").onclick = async () => { closePlayer(); await api("/api/v1/session/stop", { method: "POST" }); $("resumeBtn").style.display = "none"; };

requestAnimationFrame(pollGamepads);
if (token) bootLibrary(); else showPair();
</script>
</body>
</html>
"##;

pub const CAST_RECEIVER_HTML: &str = r##"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>ReEmu Cast Receiver</title>
<script src="https://www.gstatic.com/cast/sdk/libs/caf_receiver/v3/cast_receiver_framework.js"></script>
<style>
  html, body { margin: 0; width: 100%; height: 100%; background: #0e1015; color: #f3f5f8; font-family: system-ui, sans-serif; overflow: hidden; }
  iframe { width: 100%; height: 100%; border: 0; display: none; }
  .wait { display: flex; flex-direction: column; align-items: center; justify-content: center; height: 100%; gap: 12px; }
</style>
</head>
<body>
  <div class="wait" id="wait">
    <h1 style="margin:0;font-size:36px">ReEmu Cast</h1>
    <div id="status" style="color:#9aa4b2">Aguardando conexão do PC na rede local…</div>
  </div>
  <iframe id="tvFrame" allow="autoplay"></iframe>
<script>
const NS = "urn:x-cast:com.reemu.cast";
function openTv(url) {
  document.getElementById("wait").style.display = "none";
  const f = document.getElementById("tvFrame");
  f.src = url;
  f.style.display = "block";
}
const qs = new URLSearchParams(location.search);
if (qs.get("token")) {
  openTv("/tv?token=" + encodeURIComponent(qs.get("token")));
} else if (window.cast && cast.framework) {
  const ctx = cast.framework.CastReceiverContext.getInstance();
  ctx.addCustomMessageListener(NS, (ev) => {
    const data = typeof ev.data === "string" ? JSON.parse(ev.data) : ev.data;
    if (data && data.tvUrl) openTv(data.tvUrl);
  });
  ctx.start({ disableIdleTimeout: true });
}
</script>
</body>
</html>
"##;

pub const WIFI_GAMEPAD_HTML: &str = r##"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no" />
<title>ReEmu — Controle Wi-Fi</title>
<style>
  :root { --bg: #0e1015; --panel: #191e28; --btn: #262e3d; --active: #16a34a; --text: #f3f5f8; --muted: #94a3b8; }
  * { box-sizing: border-box; user-select: none; -webkit-user-select: none; touch-action: none; }
  html, body { margin: 0; height: 100%; background: var(--bg); color: var(--text); font-family: system-ui, sans-serif; overflow: hidden; }
  .top { display: flex; justify-content: space-between; align-items: center; padding: 10px 14px; background: var(--panel); gap: 8px; }
  .status { font-size: 13px; color: var(--muted); }
  .status.ok { color: #86efac; }
  .pad { display: flex; justify-content: space-between; align-items: center; height: calc(100% - 54px); padding: 14px 20px; gap: 12px; }
  .dpad { display: grid; grid-template-columns: repeat(3, 62px); grid-template-rows: repeat(3, 62px); gap: 6px; }
  .abxy { display: grid; grid-template-columns: repeat(3, 62px); grid-template-rows: repeat(3, 62px); gap: 6px; }
  .mid { display: flex; flex-direction: column; gap: 10px; align-items: center; }
  .b { background: var(--btn); color: #fff; border: 1px solid rgba(255,255,255,.14); border-radius: 14px; font-weight: 700; font-size: 16px; display: flex; align-items: center; justify-content: center; }
  .b.round { border-radius: 999px; }
  .b.on { background: var(--active); }
  .shoulders { display: flex; gap: 8px; }
  .shoulders .b { padding: 10px 18px; font-size: 14px; }
  .pair { display: flex; flex-direction: column; align-items: center; justify-content: center; height: 100%; gap: 12px; padding: 24px; }
  input { background: var(--panel); color: #fff; border: 1px solid #334155; border-radius: 10px; padding: 12px; font-size: 22px; text-align: center; width: 180px; letter-spacing: .25em; }
  button.go { background: #107c10; color: #fff; border: 0; border-radius: 10px; padding: 12px 24px; font-size: 16px; font-weight: 600; }
</style>
</head>
<body>
<div class="pair" id="pairBox" style="display:none">
  <h2 style="margin:0">Controle Wi-Fi ReEmu</h2>
  <div style="color:var(--muted);font-size:14px;text-align:center">Digite o PIN de 4 dígitos do ReEmu Desktop. Controles Bluetooth conectados a este aparelho também são enviados automaticamente.</div>
  <input id="pin" maxlength="4" inputmode="numeric" placeholder="0000" />
  <button class="go" id="pairBtn">Conectar</button>
  <div id="err" style="color:#fca5a5;font-size:13px"></div>
</div>

<div id="padBox" style="display:none;height:100%">
  <div class="top">
    <div class="shoulders">
      <div class="b" data-bit="10">L</div>
      <div class="b" data-bit="12">L2</div>
    </div>
    <div style="display:flex;align-items:center;gap:8px">
      <select id="portSel" style="background:#262e3d;color:#fff;border:0;border-radius:6px;padding:6px 8px">
        <option value="0">Jogador 1</option>
        <option value="1">Jogador 2</option>
        <option value="2">Jogador 3</option>
        <option value="3">Jogador 4</option>
      </select>
      <span class="status" id="st">Conectando…</span>
    </div>
    <div class="shoulders">
      <div class="b" data-bit="13">R2</div>
      <div class="b" data-bit="11">R</div>
    </div>
  </div>
  <div class="pad">
    <div class="dpad">
      <div></div><div class="b" data-bit="4">▲</div><div></div>
      <div class="b" data-bit="6">◀</div><div></div><div class="b" data-bit="7">▶</div>
      <div></div><div class="b" data-bit="5">▼</div><div></div>
    </div>
    <div class="mid">
      <div style="display:flex;gap:10px">
        <div class="b" style="padding:10px 14px;font-size:13px" data-bit="2">SELECT</div>
        <div class="b" style="padding:10px 14px;font-size:13px" data-bit="3">START</div>
      </div>
      <div class="b" style="padding:10px 18px;font-size:13px" id="menuBtn">MENU</div>
    </div>
    <div class="abxy">
      <div></div><div class="b round" data-bit="9">X</div><div></div>
      <div class="b round" data-bit="1">Y</div><div></div><div class="b round" data-bit="8">A</div>
      <div></div><div class="b round" data-bit="0">B</div><div></div>
    </div>
  </div>
</div>

<script>
const qs = new URLSearchParams(location.search);
let token = qs.get("token") || localStorage.getItem("reemu_tv_token") || "";
let ws = null, touchMask = 0, menuPulse = 0;
const $ = (id) => document.getElementById(id);

function connect() {
  $("pairBox").style.display = "none";
  $("padBox").style.display = "block";
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  ws = new WebSocket(`${proto}//${location.host}/ws/input?token=${encodeURIComponent(token)}&name=ControleWiFi`);
  ws.onopen = () => { $("st").textContent = "Conectado (Wi-Fi)"; $("st").className = "status ok"; };
  ws.onclose = () => { $("st").textContent = "Desconectado"; $("st").className = "status"; setTimeout(connect, 2000); };
}

async function doPair() {
  const res = await fetch("/api/v1/pair", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ pin: $("pin").value.trim(), name: "Controle Wi-Fi", kind: "wifi_gamepad" })
  });
  const d = await res.json();
  if (!res.ok || !d.token) { $("err").textContent = d.error || "PIN inválido"; return; }
  token = d.token;
  localStorage.setItem("reemu_tv_token", token);
  connect();
}

for (const el of document.querySelectorAll("[data-bit]")) {
  const bit = Number(el.dataset.bit);
  const set = (on) => {
    if (on) { touchMask |= (1 << bit); el.classList.add("on"); }
    else { touchMask &= ~(1 << bit); el.classList.remove("on"); }
  };
  el.addEventListener("pointerdown", (e) => { e.preventDefault(); el.setPointerCapture(e.pointerId); set(true); });
  el.addEventListener("pointerup", () => set(false));
  el.addEventListener("pointercancel", () => set(false));
}
$("menuBtn").addEventListener("pointerdown", (e) => { e.preventDefault(); menuPulse = 1; });

function tick() {
  let mask = touchMask, lx = 0, ly = 0, rx = 0, ry = 0, l2 = 0, r2 = 0;
  const pads = navigator.getGamepads ? navigator.getGamepads() : [];
  const gp = pads[0];
  if (gp) {
    const b = (i) => gp.buttons[i] && gp.buttons[i].pressed;
    if (b(0)) mask |= (1 << 0); if (b(2)) mask |= (1 << 1);
    if (b(8)) mask |= (1 << 2); if (b(9)) mask |= (1 << 3);
    if (b(12) || (gp.axes[1] || 0) < -0.5) mask |= (1 << 4);
    if (b(13) || (gp.axes[1] || 0) > 0.5) mask |= (1 << 5);
    if (b(14) || (gp.axes[0] || 0) < -0.5) mask |= (1 << 6);
    if (b(15) || (gp.axes[0] || 0) > 0.5) mask |= (1 << 7);
    if (b(1)) mask |= (1 << 8); if (b(3)) mask |= (1 << 9);
    if (b(4)) mask |= (1 << 10); if (b(5)) mask |= (1 << 11);
    if (b(6)) mask |= (1 << 12); if (b(7)) mask |= (1 << 13);
    if (b(10)) mask |= (1 << 14); if (b(11)) mask |= (1 << 15);
    if (b(16)) menuPulse = 1;
    lx = Math.round((gp.axes[0] || 0) * 32767);
    ly = Math.round((gp.axes[1] || 0) * 32767);
    rx = Math.round((gp.axes[2] || 0) * 32767);
    ry = Math.round((gp.axes[3] || 0) * 32767);
    l2 = Math.round(((gp.buttons[6] && gp.buttons[6].value) || 0) * 32767);
    r2 = Math.round(((gp.buttons[7] && gp.buttons[7].value) || 0) * 32767);
  }
  if (ws && ws.readyState === 1) {
    const pkt = new ArrayBuffer(18);
    const dv = new DataView(pkt);
    dv.setUint8(0, 1);
    dv.setUint8(1, Number($("portSel").value) || 0);
    dv.setUint16(2, mask, true);
    dv.setInt16(4, lx, true); dv.setInt16(6, ly, true);
    dv.setInt16(8, rx, true); dv.setInt16(10, ry, true);
    dv.setUint16(12, l2, true); dv.setUint16(14, r2, true);
    dv.setUint16(16, menuPulse, true);
    menuPulse = 0;
    ws.send(pkt);
  }
  requestAnimationFrame(tick);
}

$("pairBtn").onclick = doPair;
requestAnimationFrame(tick);
if (token) connect(); else $("pairBox").style.display = "flex";
</script>
</body>
</html>
"##;
