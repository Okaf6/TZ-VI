import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

type Status = {
  version: string;
  sha256: string;
  game_dir: string;
  save_dir: string;
  game_ok: boolean;
  exe_ready: boolean;
  running: boolean;
  status: string;
};

type Pace = { fps: string; ms: string; draws: string };

type Preload = {
  event?: string;
  step?: number;
  done?: number;
  total?: number;
  percent?: number;
  left?: string;
  title?: string;
  detail?: string;
};

type Session = {
  file: string;
  started: string;
  seconds: number;
  readings: number;
  average: number;
  median: number;
  low5: number;
  low1: number;
  bands: number[];
  peak_vram_mb: number;
  vram_budget_mb: number;
  peak_ram_mb: number;
  console: string;
  gpu: string;
  ended: string;
};

type Check = { level: string; title: string; value: string; note: string };
type System = {
  gpu: string;
  vram_gb: number;
  driver: string;
  ram_gb: number;
  commit_gb: number;
  cpu: string;
  cores: number;
  threads: number;
  os: string;
  avx2: boolean;
  checks: Check[];
  verdict: string;
};

type Update = {
  checked: boolean;
  available: boolean;
  tag: string;
  name: string;
  published: string;
  url: string;
  notes: string;
  error: string;
};

type ModFile = { name: string; file: string; on: boolean; size_kb: number };

const tabs = ["play", "sessions", "mods", "system", "console", "settings"] as const;
type Tab = (typeof tabs)[number];

let latest: Status | null = null;
let paceTimer = 0;
let logTimer = 0;
let sessionList: Session[] = [];
let update: Update | null = null;

const $ = (id: string) => document.getElementById(id);

function text(id: string, value: string) {
  const node = $(id);
  if (node) node.textContent = value;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, body?: string) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (body !== undefined) node.textContent = body;
  return node;
}

// ---------- tabs ----------

function show(name: Tab) {
  for (const id of tabs) $(id)?.classList.toggle("hidden", id !== name);
  document.querySelectorAll<HTMLElement>("[data-tab]").forEach((b) => {
    if (b.classList.contains("tab") || b.classList.contains("lib-item")) b.classList.toggle("on", b.dataset.tab === name);
  });
  window.clearInterval(logTimer);
  if (name === "console") {
    void refreshLog();
    logTimer = window.setInterval(() => void refreshLog(), 1000);
  }
  if (name === "sessions") void loadSessions();
  if (name === "mods") void loadMods();
}

document.querySelectorAll<HTMLElement>("[data-tab]").forEach((b) => {
  b.addEventListener("click", () => {
    const name = b.dataset.tab as Tab;
    if (tabs.includes(name)) show(name);
  });
});

// ---------- status ----------

function shownPath(path: string) {
  if (!path) return "Click to choose";
  return path.replace(/([\\/])Users[\\/][^\\/]+/gi, "$1Users$1…");
}

function apply(status: Status) {
  latest = status;
  text("status", status.status);
  text("set-game-dir", shownPath(status.game_dir));
  text("set-save-dir", shownPath(status.save_dir));
  text("tile-game", status.game_dir ? shownPath(status.game_dir) : "Not chosen");
  text("tile-save", status.save_dir ? shownPath(status.save_dir) : "Not chosen");
  text("side-version", status.version);
  text("side-state", status.running ? "Running" : "Idle");
  text("foot-build", `build ${status.sha256.slice(0, 7)}`);
  $("side-pulse")?.classList.toggle("live", status.running);
  text("about", `TZ-VI Launcher ${status.version}  ·  TZ-VI.exe ${status.sha256}`);
  $("stats")?.classList.toggle("hidden", !status.running);
  $("figures")?.classList.toggle("hidden", status.running);
  $("stop")?.classList.toggle("hidden", !status.running);
  const found = $("exe-name");
  if (found) {
    found.textContent = status.game_ok ? "Game found" : "Game not found";
    found.classList.toggle("ok", status.game_ok);
  }
  const ready = status.game_ok && status.save_dir.length > 0;
  $("need")?.classList.toggle("hidden", ready || status.running);
  const play = $("play-go");
  if (play instanceof HTMLButtonElement) {
    const label = play.querySelector("span");
    if (label) label.textContent = status.running ? "Running" : "Play";
    play.disabled = !status.running && !ready;
    play.classList.toggle("off", play.disabled);
    play.classList.toggle("running", status.running);
  }
  if (!status.running) {
    history.fps = [];
    history.ms = [];
    history.draws = [];
  }
  if (status.running) {
    if (!paceTimer) {
      void refreshPace();
      paceTimer = window.setInterval(() => void refreshPace(), 2000);
    }
  } else {
    window.clearInterval(paceTimer);
    paceTimer = 0;
  }
}

async function refresh() {
  apply(await invoke<Status>("launcher_status"));
}

// ---------- live numbers ----------

const history: { fps: number[]; ms: number[]; draws: number[] } = { fps: [], ms: [], draws: [] };

function spark(id: string, values: number[]) {
  const path = document.querySelector(`#${id} path`);
  if (!path) return;
  if (values.length < 2) {
    path.setAttribute("d", "");
    return;
  }
  const low = Math.min(...values);
  const high = Math.max(...values);
  const span = high - low || 1;
  const step = 120 / (values.length - 1);
  const d = values
    .map((v, i) => `${i ? "L" : "M"}${(i * step).toFixed(1)},${(29 - ((v - low) / span) * 26).toFixed(1)}`)
    .join(" ");
  path.setAttribute("d", d);
}

function remember(list: number[], raw: string) {
  const value = Number.parseFloat(raw.replace(/,/g, ""));
  if (Number.isFinite(value)) {
    list.push(value);
    if (list.length > 60) list.shift();
  }
}

async function refreshPace() {
  const pace = await invoke<Pace>("pace");
  text("fps-num", pace.fps || "—");
  text("ms-num", pace.ms || "—");
  text("draws-num", pace.draws || "—");
  remember(history.fps, pace.fps);
  remember(history.ms, pace.ms);
  remember(history.draws, pace.draws);
  spark("fps-spark", history.fps);
  spark("ms-spark", history.ms);
  spark("draws-spark", history.draws);
}

// ---------- console ----------

let lastLog = "";

function logRow(line: string) {
  const row = document.createElement("p");
  const match = /^(\S+)\s+(info|warn|error)\s+(.*)$/.exec(line);
  const pace = /^(\S+)\s+([\d.]+ fps.*)$/.exec(line);
  if (pace) {
    row.className = "pace";
    row.append(el("span", "t", pace[1]), el("span", "lv", "fps"), pace[2]);
    return row;
  }
  if (!match) {
    row.textContent = line;
    return row;
  }
  row.className = match[2];
  row.append(el("span", "t", match[1]), el("span", "lv", match[2]), match[3]);
  return row;
}

function renderLog() {
  const out = $("console-out");
  if (!out) return;
  const filter = ($("log-filter") as HTMLInputElement | null)?.value.trim().toLowerCase() ?? "";
  const atBottom = out.scrollHeight - out.scrollTop - out.clientHeight < 40;
  out.replaceChildren();
  const lines = lastLog.split(/\r?\n/).filter((l) => l.length > 0 && (!filter || l.toLowerCase().includes(filter)));
  if (lines.length === 0) {
    out.append(el("p", "empty", lastLog ? "No line matches the filter." : "No log yet. It fills in once TZ-VI is running."));
    return;
  }
  for (const line of lines) out.append(logRow(line));
  if (atBottom) out.scrollTop = out.scrollHeight;
}

async function refreshLog() {
  const body = await invoke<string>("log_tail");
  if (body === lastLog) return;
  lastLog = body;
  renderLog();
}

$("log-filter")?.addEventListener("input", () => renderLog());

// ---------- sessions ----------

const fmt = (n: number, digits = 1) => (n > 0 ? n.toFixed(digits) : "—");

function duration(seconds: number) {
  const m = Math.round(seconds / 60);
  if (m < 60) return `${m} min`;
  return `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

function whenText(started: string) {
  // "2026-12-03 04:24"
  const d = new Date(started.replace(" ", "T"));
  if (Number.isNaN(d.getTime())) return started;
  const today = new Date();
  const days = Math.floor((new Date(today.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / 86400000);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (days === 0) return `Today, ${time}`;
  if (days === 1) return `Yesterday, ${time}`;
  return `${d.toLocaleDateString([], { month: "short", day: "numeric" })}, ${time}`;
}

function played(list: Session[]) {
  return list.filter((s) => s.readings >= 3);
}

function endedTag(ended: string) {
  const level = ended === "Closed normally" ? "ok" : ended === "Crashed" ? "bad" : "warn";
  return el("span", `tag ${level}`, ended);
}

function sessionCard(s: Session) {
  const card = el("div", "card");
  const head = el("div", "s-head");
  head.append(el("strong", "", whenText(s.started)), el("small", "", duration(s.seconds)), endedTag(s.ended));
  if (s.console) head.append(el("span", "tag", s.console.replace("series-", "Series ").replace(/\bs$/, "S").replace(/\bx$/, "X")));
  card.append(head);

  const nums = el("div", "s-nums");
  for (const [v, label] of [
    [s.average, "Average"],
    [s.median, "Median"],
    [s.low5, "5 % low"],
    [s.low1, "1 % low"],
  ] as const) {
    const box = el("div");
    box.append(el("b", "", `${fmt(v)} fps`), el("span", "", label));
    nums.append(box);
  }
  card.append(nums);

  const bands = el("div", "bands");
  s.bands.forEach((share, i) => {
    const part = el("i", `b${i}`);
    part.style.width = `${(share * 100).toFixed(1)}%`;
    bands.append(part);
  });
  card.append(bands);
  const legend = el("p", "legend");
  ["30+", "20 to 30", "10 to 20", "5 to 10", "Under 5"].forEach((name, i) => {
    const item = el("span");
    item.append(el("i", `b${i}`), `${name}  ${Math.round((s.bands[i] ?? 0) * 100)} %`);
    legend.append(item);
  });
  card.append(legend);

  const foot = el("div", "s-foot");
  const reached = s.vram_budget_mb > 0 && s.peak_vram_mb >= s.vram_budget_mb * 0.97;
  for (const [label, value] of [
    ["Peak RAM of the game", s.peak_ram_mb ? `${(s.peak_ram_mb / 1024).toFixed(1)} GB` : "—"],
    ["Peak video memory", s.peak_vram_mb ? `${(s.peak_vram_mb / 1024).toFixed(1)} of ${(s.vram_budget_mb / 1024).toFixed(1)} GB` : "—"],
    ["Readings in the world", `${s.readings}${reached ? "  ·  hit the card's limit" : ""}`],
  ]) {
    const box = el("div");
    box.append(el("span", "", label), el("b", "", value));
    foot.append(box);
  }
  card.append(foot);
  return card;
}

function compareCard(now: Session, before: Session) {
  const box = $("compare");
  if (!box) return;
  box.replaceChildren();
  const title = el("div", "card-title");
  title.append(el("strong", "", "This session against the one before"), el("small", "", `${whenText(before.started)}  →  ${whenText(now.started)}`));
  box.append(title);
  const table = el("table", "compare");
  const head = el("tr");
  head.append(el("th", "", "Measure"), el("th", "", "Before"), el("th", "", "Latest"));
  table.append(head);
  const rows: [string, number, number, boolean, string][] = [
    ["Median", before.median, now.median, true, " fps"],
    ["Average", before.average, now.average, true, " fps"],
    ["1 % low", before.low1, now.low1, true, " fps"],
    ["Time at 30+", before.bands[0] * 100, now.bands[0] * 100, true, " %"],
    ["Peak video memory", before.peak_vram_mb / 1024, now.peak_vram_mb / 1024, false, " GB"],
    ["Peak RAM", before.peak_ram_mb / 1024, now.peak_ram_mb / 1024, false, " GB"],
  ];
  for (const [name, a, b, higherBetter, unit] of rows) {
    const tr = el("tr");
    const cls = Math.abs(b - a) < 0.05 ? "" : (b > a) === higherBetter ? "better" : "worse";
    tr.append(el("td", "", name), el("td", "", `${a.toFixed(1)}${unit}`), el("td", `now ${cls}`, `${b.toFixed(1)}${unit}`));
    table.append(tr);
  }
  const tr = el("tr");
  const endedNow = el("td", "now");
  endedNow.append(endedTag(now.ended));
  const endedBefore = el("td");
  endedBefore.append(endedTag(before.ended));
  tr.append(el("td", "", "How it ended"), endedBefore, endedNow);
  table.append(tr);
  box.append(table);
  box.classList.remove("hidden");
}

function playSummary() {
  const list = played(sessionList);
  const total = sessionList.reduce((sum, s) => sum + s.seconds, 0);
  text("f-playtime", total > 0 ? duration(total) : "—");
  const last = list[0];
  text("f-median", last ? `${fmt(last.median)} fps` : "—");
  text("f-average", last ? `${fmt(last.average)} fps` : "—");
  text("f-low", last ? `${fmt(last.low1)} fps` : "—");
  const badge = $("lib-badge");
  if (badge && !update?.available) badge.textContent = last ? `${fmt(last.median)} fps` : "";
  text("lib-sub", last ? `NVIDIA · ${fmt(last.median, 0)} fps median` : "NVIDIA · Not played yet");
  if (latest && !latest.running && latest.game_ok && sessionList[0]) {
    text("status", `Last played ${whenText(sessionList[0].started)}`);
  }
  // On the System page.
  const sys = $("sys-sessions");
  if (sys) {
    sys.replaceChildren();
    if (list.length === 0) {
      sys.append(el("p", "empty", "No sessions yet."));
    } else {
      const medians = list.map((s) => s.median).sort((a, b) => a - b);
      const mid = medians[Math.floor(medians.length / 2)];
      const peakV = Math.max(...list.map((s) => s.peak_vram_mb));
      const peakR = Math.max(...list.map((s) => s.peak_ram_mb));
      const hit = list.filter((s) => s.vram_budget_mb > 0 && s.peak_vram_mb >= s.vram_budget_mb * 0.97).length;
      const crashes = sessionList.filter((s) => s.ended === "Crashed").length;
      for (const [k, v] of [
        ["Sessions", `${sessionList.length}`],
        ["Time played", duration(total)],
        ["Median frame rate", `${fmt(mid)} fps`],
        ["Peak video memory", `${(peakV / 1024).toFixed(1)} GB`],
        ["Reached the card's limit", `${hit} of ${list.length} sessions`],
        ["Peak RAM of the game", `${(peakR / 1024).toFixed(1)} GB`],
        ["Crashed", `${crashes}`],
      ]) {
        const row = el("div");
        row.append(el("span", "", k), el("b", "", v));
        sys.append(row);
      }
    }
  }
}

async function loadSessions() {
  sessionList = await invoke<Session[]>("sessions");
  playSummary();
  const out = $("session-list");
  if (!out) return;
  out.replaceChildren();
  const list = played(sessionList);
  if (list.length === 0) {
    out.append(el("p", "empty", "No sessions yet. Play for a few minutes and they show up here."));
    $("compare")?.classList.add("hidden");
    return;
  }
  if (list.length >= 2) compareCard(list[0], list[1]);
  for (const s of list) out.append(sessionCard(s));
}

$("sessions-refresh")?.addEventListener("click", () => void loadSessions());

// ---------- system ----------

async function loadSystem() {
  text("sys-verdict", "Looking at this PC…");
  const sys = await invoke<System>("system_info");
  text("sys-verdict", sys.verdict);
  text("pc-gpu", sys.gpu.replace(/^NVIDIA\s+/, ""));
  text("pc-line", `${Math.round(sys.vram_gb)} GB video · ${Math.round(sys.ram_gb)} GB RAM`);
  const worst = sys.checks.some((c) => c.level === "bad") ? "bad" : sys.checks.some((c) => c.level === "warn") ? "warn" : "ok";
  const dot = $("pc-dot");
  if (dot) dot.className = `dot ${worst}`;

  const box = $("sys-checks");
  if (box) {
    box.replaceChildren();
    for (const c of sys.checks) {
      const row = el("div", "check");
      row.append(el("span", `ic ${c.level}`, c.level === "ok" ? "✓" : c.level === "warn" ? "!" : "✕"), el("strong", "", c.title), el("span", "val", c.value), el("small", "", c.note));
      box.append(row);
    }
  }
  const details = $("sys-details");
  if (details) {
    details.replaceChildren();
    for (const [k, v] of [
      ["Graphics driver", sys.driver || "—"],
      ["Processor", `${sys.cores} cores, ${sys.threads} threads`],
      ["AVX2", sys.avx2 ? "Yes" : "No"],
      ["Commit limit", `${Math.round(sys.commit_gb)} GB`],
      ["Windows", sys.os],
    ]) {
      const row = el("div");
      row.append(el("span", "", k), el("b", "", v));
      details.append(row);
    }
  }
}

$("sys-refresh")?.addEventListener("click", () => void loadSystem());

// ---------- mods ----------

function modCard(m: ModFile) {
  const card = el("div", "mod");
  card.append(el("div", "mod-icon grey", "DLL"));
  const body = el("div", "mod-text");
  body.append(el("strong", "", m.name), el("small", "", `${m.file}  ·  ${m.size_kb.toLocaleString()} KB`));
  card.append(body);
  const sw = el("label", "switch");
  const box = el("input");
  box.type = "checkbox";
  box.checked = m.on;
  box.addEventListener("change", async () => {
    try {
      renderMods(await invoke<ModFile[]>("mod_toggle", { file: m.file, on: box.checked }));
    } catch {
      box.checked = !box.checked;
    }
  });
  sw.append(box, el("i"));
  card.append(sw);
  return card;
}

function renderMods(list: ModFile[]) {
  const out = $("mod-list");
  if (!out) return;
  out.replaceChildren();
  if (list.length === 0) {
    out.append(el("p", "empty", "No mods in the folder. Add a mod (.dll) to load it at the next start."));
    return;
  }
  for (const m of list) out.append(modCard(m));
}

async function loadMods() {
  renderMods(await invoke<ModFile[]>("mods_list"));
  const values = await invoke<{ key: string; value: string }[]>("menu_values");
  const get = (k: string) => values.find((v) => v.key === k)?.value ?? "";
  const trainer = $("mod-trainer") as HTMLInputElement | null;
  if (trainer) trainer.checked = get("TZVI_TRAINER") !== "0";
  const mfg = $("mod-mfg") as HTMLInputElement | null;
  if (mfg) mfg.checked = get("TZVI_MFG_UNLOCKER") === "1";
}

$("mod-trainer")?.addEventListener("change", (e) => {
  const on = (e.target as HTMLInputElement).checked;
  void invoke("set_menu", { key: "TZVI_TRAINER", value: on ? "" : "0" });
});
$("mod-mfg")?.addEventListener("change", (e) => {
  const on = (e.target as HTMLInputElement).checked;
  void invoke("set_menu", { key: "TZVI_MFG_UNLOCKER", value: on ? "1" : "" });
});
$("mods-add")?.addEventListener("click", async () => renderMods(await invoke<ModFile[]>("mod_add")));
$("mods-open")?.addEventListener("click", () => void invoke("open_mods"));

// ---------- updates ----------

async function checkUpdate() {
  text("update-state", "Checking…");
  update = await invoke<Update>("check_update");
  const banner = $("update-banner");
  if (!update.checked) {
    text("update-state", `Could not check: ${update.error || "no answer"}`);
    return;
  }
  const date = update.published ? new Date(update.published).toLocaleDateString() : "";
  if (update.available) {
    text("update-state", `${update.name} is out (${date}). This launcher is older.`);
    text("update-title", `${update.name} is out`);
    text("update-sub", `Released ${date}. Download the new launcher from GitHub.`);
    banner?.classList.remove("hidden");
    $("update-pill")?.classList.remove("hidden");
    const badge = $("lib-badge");
    if (badge) {
      badge.textContent = "Update";
      badge.classList.add("update");
    }
  } else {
    text("update-state", `Up to date (${update.name})`);
    banner?.classList.add("hidden");
    $("update-pill")?.classList.add("hidden");
  }
}

function openUpdate() {
  if (update?.url) void invoke("open_url", { url: update.url });
}

$("update-go")?.addEventListener("click", openUpdate);
$("update-pill")?.addEventListener("click", openUpdate);
$("update-check")?.addEventListener("click", () => void checkUpdate());

// ---------- look ----------

function setAccent(name: string) {
  document.body.dataset.accent = name;
  localStorage.setItem("tzvi-accent", name);
  document.querySelectorAll<HTMLButtonElement>("#swatches button").forEach((b) => b.classList.toggle("on", b.dataset.accent === name));
}
document.querySelectorAll<HTMLButtonElement>("#swatches button").forEach((b) => {
  b.addEventListener("click", () => setAccent(b.dataset.accent ?? "violet"));
});
setAccent(localStorage.getItem("tzvi-accent") ?? "violet");

// ---------- picture settings ----------

function summary() {
  const pick = (id: string) => {
    const node = $(id);
    return node instanceof HTMLSelectElement ? node.selectedOptions[0]?.textContent ?? "" : "";
  };
  const dlss = pick("TZVI_MENU_DLSS");
  const parts = [pick("TZVI_MENU_CONSOLE"), pick("TZVI_MENU_RES"), dlss === "Off" ? "No DLSS" : `DLSS ${dlss}`];
  text("sum-picture", parts.filter(Boolean).join("  ·  "));
}

const MENU = [
  "TZVI_MENU_CONSOLE",
  "TZVI_MENU_RES",
  "TZVI_MENU_S_RES",
  "TZVI_MENU_DLSS",
  "TZVI_DLSS_PRESET",
  "TZVI_TEXTURE_QUALITY",
  "TZVI_MENU_FRAMEGEN",
  "TZVI_MENU_FG_TYPE",
  "TZVI_MENU_FPS",
  "TZVI_FULLSCREEN",
  "TZVI_MENU_RT",
  "TZVI_VRAM_BUDGET_MB",
];

async function loadMenu() {
  const rows = await invoke<{ key: string; value: string }[]>("menu_values");
  for (const row of rows) {
    const node = $(row.key);
    if (node instanceof HTMLSelectElement) node.value = row.value || (row.key === "TZVI_MENU_RT" ? "off" : node.value);
  }
  summary();
}

for (const key of MENU) {
  $(key)?.addEventListener("change", (event) => {
    const node = event.target;
    if (!(node instanceof HTMLSelectElement)) return;
    void invoke("set_menu", { key, value: node.value });
    summary();
  });
}

// ---------- preparing shaders ----------

function grouped(n: number) {
  return n.toLocaleString("en-US");
}

function onPreload(payload: Preload) {
  const box = $("prepare");
  if (payload.event === "done" || payload.event === "play" || payload.event === "skip") {
    box?.classList.add("hidden");
    show("play");
    void refresh();
    return;
  }
  show("play");
  box?.classList.remove("hidden");
  text("prep-step", payload.title || "Getting started");
  const total = payload.total ?? 0;
  const done = payload.done ?? 0;
  const percent = payload.percent ?? 0;
  const fill = $("bar-fill");
  if (fill) fill.style.width = `${Math.min(100, percent)}%`;
  if (payload.detail) {
    text("prep-count", payload.detail);
    return;
  }
  if (total === 0) {
    text("prep-count", "Counting");
    return;
  }
  const what = payload.step === 1 ? "files" : "pipelines";
  const left = payload.left ? `  ${payload.left}` : "";
  text("prep-count", `${grouped(done)} of ${grouped(total)} ${what}  (${percent} %)${left}`);
}

// ---------- window and buttons ----------

$("titlebar")?.addEventListener("mousedown", (event) => {
  if ((event.target as HTMLElement).closest("button")) return;
  void getCurrentWindow().startDragging();
});
$("brand-drag")?.addEventListener("mousedown", () => void getCurrentWindow().startDragging());
$("min")?.addEventListener("click", () => void getCurrentWindow().minimize());
$("close")?.addEventListener("click", () => void getCurrentWindow().close());
$("max")?.addEventListener("click", () => void getCurrentWindow().toggleMaximize());

async function startPlay(prepare: boolean) {
  if (latest?.running) return;
  if (!latest?.game_ok) {
    apply(await invoke<Status>("choose_game"));
    return;
  }
  const status = await invoke<Status>("play", { prepare });
  apply(status);
  text("status", status.exe_ready ? "Starting" : "Unpacking TZ-VI.exe");
  // Shown at once for a prepare asked for; otherwise TZ-VI.exe says if one is needed.
  if (prepare) onPreload({ step: 0 });
}

$("play-go")?.addEventListener("click", () => void startPlay(false));

const menu = $("more-menu");
$("more-btn")?.addEventListener("click", (e) => {
  e.stopPropagation();
  menu?.classList.toggle("hidden");
});
document.addEventListener("click", () => menu?.classList.add("hidden"));
menu?.querySelectorAll<HTMLButtonElement>("button").forEach((b) => {
  b.addEventListener("click", () => {
    const act = b.dataset.act;
    if (act === "prepare") void startPlay(true);
    if (act === "game-dir") void invoke("open_game_dir");
    if (act === "logs") void invoke("open_logs");
    if (act === "f1") void invoke("open_settings");
    if (act === "mods") void invoke("open_mods");
    if (act === "folders") show("settings");
  });
});

$("set-game")?.addEventListener("click", async () => apply(await invoke<Status>("choose_game")));
$("set-save")?.addEventListener("click", async () => apply(await invoke<Status>("choose_save")));
$("play-now")?.addEventListener("click", () => void invoke("play_now"));
$("quit-prep")?.addEventListener("click", async () => {
  await invoke("quit_preload");
  $("prepare")?.classList.add("hidden");
  await refresh();
});
$("stop")?.addEventListener("click", async () => {
  apply(await invoke<Status>("stop"));
  $("prepare")?.classList.add("hidden");
  void loadSessions();
});
$("open-logs")?.addEventListener("click", () => void invoke("open_logs"));
$("open-settings")?.addEventListener("click", () => void invoke("open_settings"));

void listen<Preload>("preload", (event) => onPreload(event.payload));
void listen("preload-closed", () => void refresh());
void listen("stopped", () => {
  $("prepare")?.classList.add("hidden");
  void refresh().then(() => loadSessions());
});

// Status every few seconds, so a game closed from inside shows as Idle.
window.setInterval(() => {
  const was = latest?.running;
  void refresh().then(() => {
    if (was && !latest?.running) void loadSessions();
  });
}, 4000);

void refresh().then(() => loadSessions());
void loadMenu();
void loadSystem();
void checkUpdate();
