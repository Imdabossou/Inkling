// Inkling browser client. Talks to the server over one WebSocket.
"use strict";

const W = 800, H = 600, SCALE = 2;
const PALETTE = [
  "#ffffff", "#000000", "#a6a6a6", "#555555", "#e53935", "#8b1a1a", "#ff8a00", "#b85c00",
  "#ffd600", "#c7a200", "#43c843", "#1b6e2a", "#7fe0b0", "#29b6f6", "#1565c0", "#0d1b6e",
  "#8e44ad", "#4a1466", "#f06292", "#9c2a5a", "#ffcc99", "#d29b6c", "#8d5524", "#4e2a10",
  "#f8bbd0", "#b3e5fc",
];
const SIZES = [4, 10, 20, 36];
const AV_COLOURS = ["#ef5350", "#ff9800", "#fdd835", "#9ccc65", "#26a69a", "#29b6f6",
  "#5c6bc0", "#ab47bc", "#ec407a", "#8d6e63", "#bdbdbd", "#ffcc80"];
const AV_PARTS = [12, 8, 8];

const $ = (id) => document.getElementById(id);
const store = {
  get(k, d) { try { const v = localStorage.getItem(k); return v === null ? d : v; } catch { return d; } },
  set(k, v) { try { localStorage.setItem(k, v); } catch { /* private mode */ } },
};
const session = {
  get() { try { return JSON.parse(sessionStorage.getItem("inkling-session") || "null"); } catch { return null; } },
  set(v) { try { sessionStorage.setItem("inkling-session", JSON.stringify(v)); } catch { /* ignore */ } },
  clear() { try { sessionStorage.removeItem("inkling-session"); } catch { /* ignore */ } },
};

// ---------- theme and sound ----------
const THEMES = ["system", "light", "dark"];
function applyTheme(t) {
  if (t === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = t;
  $("themeBtn").textContent = "Theme: " + t;
}
let theme = store.get("inkling-theme", "system");
if (!THEMES.includes(theme)) theme = "system";
applyTheme(theme);
$("themeBtn").onclick = () => {
  theme = THEMES[(THEMES.indexOf(theme) + 1) % THEMES.length];
  store.set("inkling-theme", theme);
  applyTheme(theme);
};

let soundOn = store.get("inkling-sound", "on") === "on";
let audio = null;
function updateSoundBtn() { $("soundBtn").textContent = "Sound: " + (soundOn ? "on" : "off"); }
updateSoundBtn();
$("soundBtn").onclick = () => { soundOn = !soundOn; store.set("inkling-sound", soundOn ? "on" : "off"); updateSoundBtn(); };
function beep(notes) {
  if (!soundOn) return;
  try {
    audio = audio || new AudioContext();
    let t = audio.currentTime;
    for (const [freq, dur] of notes) {
      const o = audio.createOscillator(), g = audio.createGain();
      o.type = "triangle";
      o.frequency.value = freq;
      g.gain.setValueAtTime(0.0001, t);
      g.gain.exponentialRampToValueAtTime(0.18, t + 0.01);
      g.gain.exponentialRampToValueAtTime(0.0001, t + dur);
      o.connect(g).connect(audio.destination);
      o.start(t);
      o.stop(t + dur + 0.02);
      t += dur * 0.8;
    }
  } catch { /* audio unavailable */ }
}
const SFX = {
  correct: () => beep([[660, 0.12], [880, 0.2]]),
  turn: () => beep([[523, 0.12], [659, 0.12], [784, 0.22]]),
  tick: () => beep([[1200, 0.05]]),
  end: () => beep([[784, 0.15], [659, 0.15], [523, 0.3]]),
};

// ---------- avatars ----------
const SVG_NS = "http://www.w3.org/2000/svg";
function el(tag, attrs, parent) {
  const n = document.createElementNS(SVG_NS, tag);
  for (const k in attrs) n.setAttribute(k, attrs[k]);
  if (parent) parent.appendChild(n);
  return n;
}
function avatarSvg(av) {
  const [c, e, m] = av;
  const s = el("svg", { viewBox: "0 0 100 100", class: "av", "aria-hidden": "true" });
  el("path", { d: "M50 8c24 0 42 16 42 42S74 92 50 92 8 76 8 50 26 8 50 8z", fill: AV_COLOURS[c % 12], stroke: "#16161a", "stroke-width": 4 }, s);
  const ink = { fill: "none", stroke: "#16161a", "stroke-width": 5, "stroke-linecap": "round", "stroke-linejoin": "round" };
  const dot = (x, y, r) => el("circle", { cx: x, cy: y, r, fill: "#16161a" }, s);
  switch (e % 8) {
    case 0: dot(36, 42, 6); dot(64, 42, 6); break;
    case 1: el("path", { d: "M28 42q8-8 16 0M56 42q8-8 16 0", ...ink }, s); break;
    case 2: el("circle", { cx: 36, cy: 42, r: 9, fill: "#fff", stroke: "#16161a", "stroke-width": 4 }, s);
      el("circle", { cx: 64, cy: 42, r: 9, fill: "#fff", stroke: "#16161a", "stroke-width": 4 }, s);
      dot(38, 43, 4); dot(66, 43, 4); break;
    case 3: el("path", { d: "M28 42h16M56 42h16", ...ink }, s); break;
    case 4: dot(36, 42, 6); el("path", { d: "M56 42q8 6 16 0", ...ink }, s); break;
    case 5: el("path", { d: "M29 36l14 10M43 36L29 46M57 36l14 10M71 36L57 46", ...ink }, s); break;
    case 6: el("path", { d: "M26 34l18 6M74 34l-18 6", ...ink }, s); dot(37, 46, 5); dot(63, 46, 5); break;
    default: el("rect", { x: 24, y: 36, width: 22, height: 12, rx: 3, fill: "#16161a" }, s);
      el("rect", { x: 54, y: 36, width: 22, height: 12, rx: 3, fill: "#16161a" }, s);
      el("path", { d: "M46 41h8", ...ink }, s); break;
  }
  switch (m % 8) {
    case 0: el("path", { d: "M34 64q16 14 32 0", ...ink }, s); break;
    case 1: el("path", { d: "M38 68h24", ...ink }, s); break;
    case 2: el("ellipse", { cx: 50, cy: 68, rx: 8, ry: 10, fill: "#16161a" }, s); break;
    case 3: el("path", { d: "M34 72q16-12 32 0", ...ink }, s); break;
    case 4: el("path", { d: "M32 62q18 22 36 0z", fill: "#16161a", stroke: "#16161a", "stroke-width": 4, "stroke-linejoin": "round" }, s); break;
    case 5: el("path", { d: "M34 68q4-6 8 0t8 0 8 0 8 0", ...ink }, s); break;
    case 6: el("path", { d: "M36 66q14 8 28-2", ...ink }, s); el("path", { d: "M54 68q4 10 10 4", fill: "#ef5350", stroke: "#16161a", "stroke-width": 3 }, s); break;
    default: el("path", { d: "M40 66q10 10 20 0", ...ink }, s); break;
  }
  return s;
}

// ---------- home screen ----------
let avatar = (store.get("inkling-avatar", "") || "").split(",").map(Number);
if (avatar.length !== 3 || avatar.some((n) => !Number.isInteger(n) || n < 0)) {
  avatar = AV_PARTS.map((n) => Math.floor(Math.random() * n));
}
function renderAvatarPreview() {
  const box = $("avatarPreview");
  box.replaceChildren(avatarSvg(avatar));
  store.set("inkling-avatar", avatar.join(","));
}
renderAvatarPreview();
document.querySelectorAll(".avatar-edit .arrow").forEach((b) => {
  b.onclick = () => {
    const part = +b.dataset.part, dir = +b.dataset.dir;
    avatar[part] = (avatar[part] + dir + AV_PARTS[part]) % AV_PARTS[part];
    renderAvatarPreview();
  };
});
$("randomAvatar").onclick = () => { avatar = AV_PARTS.map((n) => Math.floor(Math.random() * n)); renderAvatarPreview(); };

const nameInput = $("nameInput");
if (!nameInput.value) nameInput.value = store.get("inkling-name", "");
nameInput.oninput = () => store.set("inkling-name", nameInput.value);

const inviteMatch = location.pathname.match(/^\/r\/([A-Za-z0-9]{4,8})\/?$/);
const inviteCode = inviteMatch ? inviteMatch[1].toUpperCase() : null;
if (inviteCode) {
  $("joinInvite").hidden = false;
  $("joinInvite").textContent = "Join room " + inviteCode;
  $("joinInvite").onclick = () => connect({ mode: "code", code: inviteCode });
  $("playBtn").classList.remove("primary");
}
$("playBtn").onclick = () => connect({ mode: "public" });
$("createBtn").onclick = () => connect({ mode: "create" });
$("codeForm").onsubmit = (e) => {
  e.preventDefault();
  const code = $("codeInput").value.trim().toUpperCase();
  if (code) connect({ mode: "code", code });
};
$("brand").onclick = (e) => { if (ws) { e.preventDefault(); leave(); } };

function homeError(msg) { $("homeError").textContent = msg || ""; }
function setHomeBusy(busy) {
  for (const id of ["joinInvite", "playBtn", "createBtn"]) $(id).disabled = busy;
}

// ---------- connection ----------
let ws = null;
let joinReq = null;
let me = null;
let token = null;
let roomCode = null;
let state = null;
let leaving = false;
let retries = 0;
let pingTimer = null;

function connect(req, reconnecting) {
  homeError("");
  const name = nameInput.value.trim();
  if (!reconnecting) {
    store.set("inkling-name", name);
    setHomeBusy(true);
  }
  joinReq = { t: "join", name, avatar, mode: req.mode, code: req.code || "", token: req.token || "" };
  leaving = false;
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  const sock = new WebSocket(proto + "//" + location.host + "/ws");
  ws = sock;
  let welcomed = false;
  sock.onopen = () => sock.send(JSON.stringify(joinReq));
  sock.onmessage = (ev) => {
    let m;
    try { m = JSON.parse(ev.data); } catch { return; }
    if (m.t === "welcome") welcomed = true;
    onMessage(m);
  };
  sock.onclose = () => {
    if (ws !== sock) return;
    clearInterval(pingTimer);
    ws = null;
    if (leaving) return;
    if (welcomed || reconnecting) {
      // Dropped mid-game: try to get our seat back.
      if (roomCode && token && retries < 10) {
        retries++;
        $("reconnect").hidden = false;
        setTimeout(() => connect({ mode: "code", code: roomCode, token }, true), 1000 + retries * 400);
        return;
      }
      showHome("Lost connection to the room.");
    } else {
      setHomeBusy(false);
      if (!$("homeError").textContent) homeError("Couldn't reach the server. Please try again.");
    }
  };
}

function send(obj) { if (ws && ws.readyState === 1) ws.send(JSON.stringify(obj)); }

function leave() {
  leaving = true;
  send({ t: "leave" });
  if (ws) ws.close();
  ws = null;
  session.clear();
  showHome("");
}
$("leaveBtn").onclick = leave;

function showHome(err) {
  clearInterval(pingTimer);
  $("game").hidden = true;
  $("home").hidden = false;
  $("reconnect").hidden = true;
  setHomeBusy(false);
  homeError(err);
  state = null; me = null; roomCode = null; token = null;
  if (location.pathname !== "/" && !inviteCode) history.replaceState(null, "", "/");
  document.title = "Inkling";
}

function onMessage(m) {
  switch (m.t) {
    case "welcome":
      me = m.you; token = m.token; roomCode = m.code; retries = 0;
      session.set({ code: m.code, token: m.token });
      $("reconnect").hidden = true;
      $("home").hidden = true;
      $("game").hidden = false;
      clearInterval(pingTimer);
      pingTimer = setInterval(() => send({ t: "ping" }), 25000);
      break;
    case "state": onState(m); break;
    case "history":
      board.reset(m.ops);
      for (const op of m.ops) strokeId = Math.max(strokeId, op.s);
      break;
    case "draw": board.apply(m.ops); break;
    case "undo": board.undo(m.s); break;
    case "clear": board.reset([]); break;
    case "chat": addChat(m); break;
    case "error":
      leaving = true;
      session.clear();
      if (!$("game").hidden) showHome(m.msg); else { setHomeBusy(false); homeError(m.msg); }
      break;
    case "kicked":
      leaving = true;
      session.clear();
      showHome(m.msg);
      break;
  }
}

// ---------- drawing board ----------
const canvas = $("canvas");
const ctx = canvas.getContext("2d", { willReadFrequently: true });
ctx.scale(SCALE, SCALE);

const board = {
  ops: [],
  wipe() {
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.restore();
  },
  reset(ops) { this.ops = []; this.wipe(); this.apply(ops); },
  apply(ops) { for (const op of ops) { this.ops.push(op); drawOp(op); } },
  redraw() { const ops = this.ops; this.ops = []; this.wipe(); this.apply(ops); },
  undo(s) {
    let changed = false;
    while (this.ops.length && this.ops[this.ops.length - 1].s === s) { this.ops.pop(); changed = true; }
    if (changed) this.redraw();
  },
  lastStroke() { return this.ops.length ? this.ops[this.ops.length - 1].s : null; },
};
board.wipe();

function drawOp(op) {
  if (op.k === "l") {
    const p = op.p;
    ctx.strokeStyle = ctx.fillStyle = PALETTE[op.c] || "#000";
    if (p.length === 2) {
      ctx.beginPath();
      ctx.arc(p[0], p[1], op.w / 2, 0, Math.PI * 2);
      ctx.fill();
      return;
    }
    ctx.lineWidth = op.w;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(p[0], p[1]);
    for (let i = 2; i < p.length; i += 2) ctx.lineTo(p[i], p[i + 1]);
    ctx.stroke();
  } else if (op.k === "f") {
    floodFill(op.x, op.y, PALETTE[op.c] || "#000");
  }
}

function hexRgb(hex) {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

// Scanline flood fill on the full-resolution canvas, with a tolerance so
// anti-aliased edges don't leave a halo.
function floodFill(lx, ly, colour) {
  const w = canvas.width, h = canvas.height;
  const x0 = Math.min(w - 1, Math.max(0, Math.floor(lx * SCALE)));
  const y0 = Math.min(h - 1, Math.max(0, Math.floor(ly * SCALE)));
  const img = ctx.getImageData(0, 0, w, h);
  const d = img.data;
  const start = (y0 * w + x0) * 4;
  const tr = d[start], tg = d[start + 1], tb = d[start + 2];
  const [fr, fg, fb] = hexRgb(colour);
  if (Math.abs(tr - fr) + Math.abs(tg - fg) + Math.abs(tb - fb) < 6) return;
  const TOL = 90;
  const seen = new Uint8Array(w * h);
  const match = (i) => {
    const o = i * 4;
    return !seen[i] && Math.abs(d[o] - tr) + Math.abs(d[o + 1] - tg) + Math.abs(d[o + 2] - tb) <= TOL;
  };
  const paint = (i) => { const o = i * 4; d[o] = fr; d[o + 1] = fg; d[o + 2] = fb; d[o + 3] = 255; seen[i] = 1; };
  const stack = [y0 * w + x0];
  while (stack.length) {
    const i = stack.pop();
    if (!match(i)) continue;
    const y = (i / w) | 0;
    let l = i, r = i;
    const rowStart = y * w, rowEnd = rowStart + w - 1;
    while (l > rowStart && match(l - 1)) l--;
    while (r < rowEnd && match(r + 1)) r++;
    for (let j = l; j <= r; j++) {
      paint(j);
      if (y > 0 && match(j - w)) stack.push(j - w);
      if (y < h - 1 && match(j + w)) stack.push(j + w);
    }
  }
  // Grow the fill by one pixel to cover the soft edge of lines.
  for (let y = 1; y < h - 1; y++) {
    for (let x = 1; x < w - 1; x++) {
      const i = y * w + x;
      if (seen[i] !== 1) continue;
      for (const n of [i - 1, i + 1, i - w, i + w]) {
        if (!seen[n]) { seen[n] = 2; const o = n * 4; d[o] = fr; d[o + 1] = fg; d[o + 2] = fb; d[o + 3] = 255; }
      }
    }
  }
  ctx.putImageData(img, 0, 0);
}

// ---------- tools ----------
let tool = "pen", colour = 1, size = 1;
let strokeId = 1;
const palette = $("palette");
PALETTE.forEach((c, i) => {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "swatch";
  b.style.background = c;
  b.setAttribute("role", "radio");
  b.setAttribute("aria-label", "Colour " + (i + 1));
  b.onclick = () => { colour = i; if (tool === "eraser") tool = "pen"; updateTools(); };
  palette.appendChild(b);
});
SIZES.forEach((s, i) => {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "tool size";
  b.setAttribute("role", "radio");
  b.setAttribute("aria-label", "Brush size " + (i + 1));
  b.title = "Brush size " + (i + 1) + " (" + (i + 1) + ")";
  const dot = document.createElement("span");
  dot.className = "dot";
  const px = 4 + i * 5;
  dot.style.width = dot.style.height = px + "px";
  b.appendChild(dot);
  b.onclick = () => { size = i; if (tool === "fill") tool = "pen"; updateTools(); };
  $("sizes").appendChild(b);
});
document.querySelectorAll("[data-tool]").forEach((b) => {
  b.setAttribute("role", "radio");
  b.onclick = () => { tool = b.dataset.tool; updateTools(); };
});
function updateTools() {
  palette.querySelectorAll(".swatch").forEach((b, i) => b.setAttribute("aria-checked", String(i === colour && tool !== "eraser")));
  $("sizes").querySelectorAll(".tool").forEach((b, i) => b.setAttribute("aria-checked", String(i === size)));
  document.querySelectorAll("[data-tool]").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.tool === tool)));
}
updateTools();
$("undoBtn").onclick = () => doUndo();
$("clearBtn").onclick = () => {
  if (!canDraw()) return;
  flush();
  board.reset([]);
  send({ t: "clear" });
};
function doUndo() {
  if (!canDraw()) return;
  flush();
  const s = board.lastStroke();
  if (s === null) return;
  board.undo(s);
  send({ t: "undo" });
}

function canDraw() { return state && state.phase === "drawing" && state.drawer === me; }

// Pointer input: draw locally at once, send batches every 40 ms.
let drawing = false, pending = null, lastPt = null, outbox = [], flushTimer = null;
function toLogical(e) {
  const r = canvas.getBoundingClientRect();
  return [Math.round(((e.clientX - r.left) / r.width) * W), Math.round(((e.clientY - r.top) / r.height) * H)];
}
function queue(op) {
  outbox.push(op);
  if (!flushTimer) flushTimer = setTimeout(flush, 40);
}
function flush() {
  clearTimeout(flushTimer);
  flushTimer = null;
  if (pending && pending.p.length > 2) {
    // Send what we have; the next piece starts at its last point so lines join.
    const p = pending.p;
    outbox.push(pending);
    board.ops.push(pending);
    pending = { ...pending, p: p.slice(-2) };
  }
  if (!outbox.length) return;
  // Server takes at most 64 ops of 512 points per message.
  while (outbox.length) send({ t: "draw", ops: outbox.splice(0, 64) });
}
canvas.addEventListener("pointerdown", (e) => {
  if (!canDraw() || e.button > 0) return;
  e.preventDefault();
  const [x, y] = toLogical(e);
  strokeId++;
  if (tool === "fill") {
    const op = { k: "f", s: strokeId, c: colour, x, y };
    board.apply([op]);
    queue(op);
    return;
  }
  canvas.setPointerCapture(e.pointerId);
  drawing = true;
  const c = tool === "eraser" ? 0 : colour;
  const dot = { k: "l", s: strokeId, c, w: SIZES[size], p: [x, y] };
  board.apply([dot]);
  queue(dot);
  pending = { k: "l", s: strokeId, c, w: SIZES[size], p: [x, y] };
  lastPt = [x, y];
});
canvas.addEventListener("pointermove", (e) => {
  if (!drawing || !pending) return;
  const events = e.getCoalescedEvents ? e.getCoalescedEvents() : [e];
  for (const ev of events.length ? events : [e]) {
    const [x, y] = toLogical(ev);
    if (Math.abs(x - lastPt[0]) + Math.abs(y - lastPt[1]) < 2) continue;
    ctx.strokeStyle = PALETTE[pending.c];
    ctx.lineWidth = pending.w;
    ctx.lineCap = ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(lastPt[0], lastPt[1]);
    ctx.lineTo(x, y);
    ctx.stroke();
    pending.p.push(x, y);
    lastPt = [x, y];
    if (pending.p.length >= 1000) flush();
  }
  if (!flushTimer) flushTimer = setTimeout(flush, 40);
});
function endStroke() {
  if (!drawing) return;
  drawing = false;
  flush();
  pending = null;
}
canvas.addEventListener("pointerup", endStroke);
canvas.addEventListener("pointercancel", endStroke);
canvas.addEventListener("lostpointercapture", endStroke);

document.addEventListener("keydown", (e) => {
  if ($("game").hidden) return;
  const typing = document.activeElement && /^(INPUT|TEXTAREA|SELECT)$/.test(document.activeElement.tagName);
  if (canDraw() && !typing) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") { e.preventDefault(); doUndo(); return; }
    const k = e.key.toLowerCase();
    if (k === "b") { tool = "pen"; updateTools(); return; }
    if (k === "e") { tool = "eraser"; updateTools(); return; }
    if (k === "f") { tool = "fill"; updateTools(); return; }
    if (["1", "2", "3", "4"].includes(k)) { size = +k - 1; updateTools(); return; }
  }
  // Guessers can just start typing.
  if (!typing && !canDraw() && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
    $("chatInput").focus();
  }
});

// ---------- chat ----------
const log = $("log");
function addChat(m) {
  const li = document.createElement("li");
  if (m.name) {
    const n = document.createElement("span");
    n.className = "n";
    n.textContent = m.name + ": ";
    li.appendChild(n);
    li.appendChild(document.createTextNode(m.text));
    if (m.kind === "secret") li.className = "secret";
  } else {
    li.textContent = m.text;
    li.className = m.kind;
  }
  const atBottom = log.scrollHeight - log.scrollTop - log.clientHeight < 40;
  log.appendChild(li);
  while (log.children.length > 200) log.firstChild.remove();
  if (atBottom) log.scrollTop = log.scrollHeight;
  if (m.kind === "good" && /guessed the word!$/.test(m.text)) SFX.correct();
}
$("chatForm").onsubmit = (e) => {
  e.preventDefault();
  const input = $("chatInput");
  const text = input.value.trim();
  if (!text) return;
  send({ t: "chat", text });
  input.value = "";
};

// ---------- players ----------
const BADGE = {
  pen: "M4 20l4-1 11-11-3-3L5 16z",
  crown: "M4 18h16M5 15l-1-8 5 4 3-6 3 6 5-4-1 8z",
  check: "M5 12l5 5 9-10",
};
function badge(kind, title) {
  const span = document.createElement("span");
  span.className = "badge";
  span.title = title;
  const s = el("svg", { viewBox: "0 0 24 24", "aria-label": title }, span);
  el("path", { d: BADGE[kind] }, s);
  return span;
}
function renderPlayers() {
  const box = $("players");
  const ranked = [...state.players].sort((a, b) => b.score - a.score);
  const rankOf = new Map(ranked.map((p, i) => [p.id, i + 1]));
  box.replaceChildren();
  for (const p of state.players) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "player" + (p.guessed ? " guessed" : "") + (p.connected ? "" : " away");
    const rank = document.createElement("span");
    rank.className = "rank";
    rank.textContent = "#" + rankOf.get(p.id);
    const who = document.createElement("span");
    who.className = "who";
    const nm = document.createElement("span");
    nm.className = "pname";
    nm.textContent = p.name;
    if (p.id === me) {
      const you = document.createElement("span");
      you.className = "you";
      you.textContent = " (you)";
      nm.appendChild(you);
    }
    const sc = document.createElement("span");
    sc.className = "pscore";
    sc.textContent = p.score + " points" + (p.connected ? "" : " · away");
    who.append(nm, sc);
    let b = document.createElement("span");
    if (state.drawer === p.id && state.phase !== "lobby") b = badge("pen", "Drawing");
    else if (p.guessed) b = badge("check", "Guessed it");
    else if (state.host === p.id) b = badge("crown", "Host");
    row.append(rank, avatarSvg(p.avatar), who, b);
    row.onclick = (e) => openPlayerMenu(p, e);
    box.appendChild(row);
  }
}

const menu = $("playerMenu");
function openPlayerMenu(p, e) {
  if (p.id === me) return;
  menu.replaceChildren();
  const t = document.createElement("div");
  t.className = "mtitle";
  t.textContent = p.name;
  menu.appendChild(t);
  if (!state.public && state.host === me) {
    const k = document.createElement("button");
    k.type = "button";
    k.textContent = "Kick from room";
    k.onclick = () => { send({ t: "kick", id: p.id }); closeMenu(); };
    menu.appendChild(k);
  }
  const v = document.createElement("button");
  v.type = "button";
  v.textContent = "Vote to kick";
  v.disabled = state.players.length < 3;
  v.title = v.disabled ? "Needs at least 3 players" : "";
  v.onclick = () => { send({ t: "vote_kick", id: p.id }); closeMenu(); };
  menu.appendChild(v);
  menu.hidden = false;
  const r = e.currentTarget.getBoundingClientRect();
  const mw = 180;
  menu.style.left = Math.min(window.innerWidth - mw - 8, r.right - 20) + "px";
  menu.style.top = Math.min(window.innerHeight - 120, r.top + 8) + "px";
}
function closeMenu() { menu.hidden = true; }
document.addEventListener("pointerdown", (e) => { if (!menu.hidden && !menu.contains(e.target) && !e.target.closest(".player")) closeMenu(); });
document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeMenu(); });

// ---------- state and overlays ----------
let deadline = 0, startsAt = 0, lastPhase = null, lastDrawer = null, lastTickSec = null;
function nameOf(id) { const p = state.players.find((x) => x.id === id); return p ? p.name : "Someone"; }

function onState(s) {
  const prev = state;
  state = s;
  deadline = performance.now() + s.remaining_ms;
  startsAt = s.starts_in_ms == null ? 0 : performance.now() + s.starts_in_ms;
  if (!s.public && location.pathname !== "/r/" + s.code) history.replaceState(null, "", "/r/" + s.code);
  document.title = s.phase === "lobby" ? "Inkling · Lobby" : "Inkling · Round " + s.round;

  const phaseChanged = !prev || prev.phase !== s.phase || lastDrawer !== s.drawer || prev.host !== s.host;
  if (phaseChanged) {
    if (s.phase === "choosing" && s.drawer === me) SFX.turn();
    if (s.phase === "game_end") SFX.end();
    if (s.phase !== "drawing") endStroke();
  }
  lastPhase = s.phase;
  lastDrawer = s.drawer;

  $("roundLabel").textContent = s.phase === "lobby" ? "Lobby" : "Round " + Math.max(1, s.round) + " of " + s.settings.rounds;
  renderWord();
  renderPlayers();
  const drawer = canDraw();
  $("tools").classList.toggle("off", !drawer);
  canvas.classList.toggle("can-draw", drawer);
  const input = $("chatInput");
  const iKnow = s.phase === "drawing" && (s.drawer === me || (s.players.find((p) => p.id === me) || {}).guessed);
  input.placeholder = iKnow ? "Chat with players who know the word..." : s.phase === "drawing" ? "Type your guess here..." : "Say something...";
  renderOverlay(phaseChanged);
}

function renderWord() {
  const box = $("wordLabel");
  box.replaceChildren();
  const s = state;
  if (s.phase === "drawing" && s.word) {
    const label = document.createElement("span");
    label.className = "label";
    label.textContent = s.drawer === me ? "Draw this" : "You guessed it";
    box.append(label, document.createTextNode(s.word));
  } else if (s.phase === "drawing" && s.hint) {
    const label = document.createElement("span");
    label.className = "label";
    label.textContent = "Guess this";
    const h = document.createElement("span");
    h.className = "hint";
    h.textContent = s.hint.replace(/ /g, " ");
    const lens = document.createElement("span");
    lens.className = "lens";
    lens.textContent = s.hint.split(/[ ]+/).map((w) => w.length).join(" ");
    box.append(label, h, lens);
  } else if (s.phase === "choosing") {
    box.textContent = s.drawer === me ? "Choose a word" : "Waiting…";
  } else if (s.phase === "turn_end" && s.word) {
    const label = document.createElement("span");
    label.className = "label";
    label.textContent = "The word was";
    box.append(label, document.createTextNode(s.word));
  } else {
    box.textContent = "";
  }
}

const overlay = $("overlay");
let settingsTimer = null;
function renderOverlay(phaseChanged) {
  const s = state;
  $("paper").classList.toggle("tall", s.phase === "lobby");
  if (s.phase === "drawing") { overlay.hidden = true; return; }
  // The host's lobby form is kept while they're editing it.
  if (!phaseChanged && s.phase === "lobby" && overlay.dataset.kind === "lobby") {
    updateLobby();
    return;
  }
  overlay.hidden = false;
  overlay.dataset.kind = s.phase;
  const panel = document.createElement("div");
  panel.className = "panel";
  const h = document.createElement("h2");
  const p = (text) => { const x = document.createElement("p"); x.textContent = text; panel.appendChild(x); return x; };
  panel.appendChild(h);
  if (s.phase === "lobby") {
    buildLobby(panel, h);
  } else if (s.phase === "choosing") {
    if (s.drawer === me && s.choices) {
      h.textContent = "Choose a word to draw";
      const row = document.createElement("div");
      row.className = "choices";
      s.choices.forEach((w, i) => {
        const b = document.createElement("button");
        b.type = "button";
        b.textContent = w;
        b.onclick = () => send({ t: "pick", i });
        row.appendChild(b);
      });
      panel.appendChild(row);
    } else {
      h.textContent = nameOf(s.drawer) + " is choosing a word";
      p("Get ready to guess!");
    }
  } else if (s.phase === "turn_end") {
    h.textContent = "The word was “" + (s.word || "?") + "”";
    const ul = document.createElement("ul");
    ul.className = "gains";
    const gains = new Map((s.gains || []).map(([id, g]) => [id, g]));
    const rows = s.players.map((pl) => [pl, gains.get(pl.id) || 0]).sort((a, b) => b[1] - a[1]);
    for (const [pl, g] of rows) {
      const li = document.createElement("li");
      const n = document.createElement("span");
      n.textContent = pl.name + (pl.id === s.drawer ? " (drew)" : "");
      const v = document.createElement("span");
      v.className = g > 0 ? "plus" : "zero";
      v.textContent = g > 0 ? "+" + g : "0";
      li.append(n, v);
      ul.appendChild(li);
    }
    panel.appendChild(ul);
  } else if (s.phase === "game_end") {
    h.textContent = "Game over!";
    const ranked = [...s.players].sort((a, b) => b.score - a.score);
    const pod = document.createElement("div");
    pod.className = "podium";
    const order = [1, 0, 2];
    for (const i of order) {
      const pl = ranked[i];
      if (!pl) continue;
      const step = document.createElement("div");
      step.className = "step";
      const nm = document.createElement("span");
      nm.className = "nm";
      nm.textContent = pl.name;
      const sc = document.createElement("span");
      sc.textContent = pl.score + " pts";
      const block = document.createElement("div");
      block.className = "block";
      block.style.height = [96, 68, 48][i] + "px";
      block.textContent = String(i + 1);
      step.append(avatarSvg(pl.avatar), nm, sc, block);
      pod.appendChild(step);
    }
    panel.appendChild(pod);
    for (const pl of ranked.slice(3)) p(ranked.indexOf(pl) + 1 + ". " + pl.name + " – " + pl.score);
    p("Back to the lobby in a moment…");
  }
  overlay.replaceChildren(panel);
}

const SETTING_FIELDS = [
  ["rounds", "Rounds", [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]],
  ["draw_time", "Draw time (seconds)", [30, 45, 60, 80, 100, 120, 150, 180, 240]],
  ["max_players", "Max players", [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]],
  ["word_count", "Words to choose from", [1, 2, 3, 4, 5]],
  ["hints", "Letter hints", [0, 1, 2, 3, 4, 5]],
];
function buildLobby(panel, h) {
  const s = state;
  if (s.public) {
    h.textContent = "Waiting for players";
    const info = document.createElement("p");
    info.id = "lobbyInfo";
    panel.appendChild(info);
    updateLobby();
    return;
  }
  const isHost = s.host === me;
  h.textContent = isHost ? "Your private room" : "Private room";
  const inv = document.createElement("div");
  inv.className = "invite-row";
  const link = document.createElement("input");
  link.readOnly = true;
  link.value = location.origin + "/r/" + s.code;
  link.setAttribute("aria-label", "Invite link");
  link.onfocus = () => link.select();
  const copy = document.createElement("button");
  copy.type = "button";
  copy.textContent = "Copy link";
  copy.onclick = copyInvite;
  inv.append(link, copy);
  panel.appendChild(inv);

  const form = document.createElement("div");
  form.className = "settings";
  for (const [key, label, opts] of SETTING_FIELDS) {
    const l = document.createElement("label");
    l.textContent = label;
    const sel = document.createElement("select");
    sel.id = "set-" + key;
    for (const o of opts) {
      const op = document.createElement("option");
      op.value = o;
      op.textContent = o;
      sel.appendChild(op);
    }
    sel.value = s.settings[key];
    sel.disabled = !isHost;
    sel.onchange = pushSettings;
    l.appendChild(sel);
    form.appendChild(l);
  }
  const cw = document.createElement("label");
  cw.className = "wide";
  cw.textContent = isHost ? "Custom words, separated by commas" : "Custom words";
  const ta = document.createElement("textarea");
  ta.id = "set-custom";
  ta.maxLength = 20000;
  ta.placeholder = isHost ? "e.g. pizza, my dog, office party" : "";
  ta.disabled = !isHost;
  ta.value = isHost ? s.custom_words || "" : s.custom_count ? s.custom_count + " custom words added" : "None";
  ta.oninput = () => { clearTimeout(settingsTimer); settingsTimer = setTimeout(pushSettings, 600); };
  cw.appendChild(ta);
  form.appendChild(cw);
  const co = document.createElement("label");
  co.className = "wide check";
  const cb = document.createElement("input");
  cb.type = "checkbox";
  cb.id = "set-custom-only";
  cb.checked = s.settings.custom_only;
  cb.disabled = !isHost;
  cb.onchange = pushSettings;
  co.append(cb, document.createTextNode("Use custom words only (needs 10 or more)"));
  form.appendChild(co);
  panel.appendChild(form);

  const start = document.createElement("button");
  start.type = "button";
  start.id = "startBtn";
  start.className = "big";
  start.onclick = () => send({ t: "start" });
  panel.appendChild(start);
  const info = document.createElement("p");
  info.id = "lobbyInfo";
  panel.appendChild(info);
  setTimeout(() => updateLobby(), 0);
}
function pushSettings() {
  const v = (k) => +$("set-" + k).value;
  send({
    t: "settings",
    rounds: v("rounds"), draw_time: v("draw_time"), max_players: v("max_players"),
    word_count: v("word_count"), hints: v("hints"),
    custom_words: $("set-custom").value, custom_only: $("set-custom-only").checked,
  });
}
function updateLobby() {
  const s = state;
  const info = $("lobbyInfo");
  if (!info) return;
  const n = s.players.length;
  if (s.public) {
    info.textContent = startsAt ? "" : n + " of " + s.settings.max_players + " players. The game starts when someone else joins.";
    return;
  }
  const isHost = s.host === me;
  for (const [key] of SETTING_FIELDS) {
    const sel = $("set-" + key);
    if (sel && document.activeElement !== sel) sel.value = s.settings[key];
  }
  const ta = $("set-custom");
  if (ta && !isHost) ta.value = s.custom_count ? s.custom_count + " custom words added" : "None";
  const cb = $("set-custom-only");
  if (cb) cb.checked = s.settings.custom_only;
  const start = $("startBtn");
  if (start) {
    start.hidden = !isHost;
    start.disabled = n < 2;
    start.textContent = n < 2 ? "Waiting for more players…" : "Start game";
  }
  info.textContent = isHost
    ? n + " player" + (n === 1 ? "" : "s") + " here. Share the link to invite friends."
    : "Waiting for " + nameOf(s.host) + " to start the game…";
}

function copyInvite() {
  if (!roomCode) return;
  const url = location.origin + "/r/" + roomCode;
  const done = () => toast("Invite link copied");
  if (navigator.clipboard) navigator.clipboard.writeText(url).then(done, () => toast(url));
  else toast(url);
}
$("inviteBtn").onclick = copyInvite;

let toastTimer = null;
function toast(text) {
  const t = $("toast");
  t.textContent = text;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), 2200);
}

// ---------- clock ----------
setInterval(() => {
  if (!state) return;
  const clock = $("clock");
  let secs = null, frac = 0;
  if (state.phase === "lobby" && startsAt) {
    secs = Math.max(0, Math.ceil((startsAt - performance.now()) / 1000));
    const info = $("lobbyInfo");
    if (info && state.public) info.textContent = "Game starts in " + secs + "…";
  } else if (state.phase !== "lobby") {
    const left = Math.max(0, deadline - performance.now());
    secs = Math.ceil(left / 1000);
    const total = state.phase === "drawing" ? state.settings.draw_time * 1000 : state.phase === "choosing" ? 15000 : 0;
    frac = total ? left / total : 0;
  }
  $("clockNum").textContent = secs === null ? "-" : String(secs);
  clock.style.setProperty("--p", Math.round(frac * 100) + "%");
  const low = state.phase === "drawing" && secs !== null && secs <= 10;
  clock.classList.toggle("low", low);
  if (low && secs !== lastTickSec && secs > 0) SFX.tick();
  lastTickSec = secs;
}, 200);

// Rejoin after a page refresh.
const saved = session.get();
if (saved && saved.code && saved.token && (!inviteCode || inviteCode === saved.code)) {
  connect({ mode: "code", code: saved.code, token: saved.token }, true);
}
