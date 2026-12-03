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

const pages = ["play", "console", "settings"] as const;
let latest: Status | null = null;
let page: (typeof pages)[number] = "play";
let paceTimer = 0;
let logTimer = 0;

function show(name: (typeof pages)[number]) {
  page = name;
  for (const id of pages) {
    document.getElementById(id)?.classList.toggle("hidden", id !== name);
    document.querySelector(`[data-page="${id}"]`)?.classList.toggle("on", id === name);
  }
  const crumb = name === "play" ? "Play" : name === "console" ? "Console" : "Settings";
  const node = document.getElementById("crumb");
  if (node) node.textContent = crumb;
  window.clearInterval(logTimer);
  if (name === "console") {
    void refreshLog();
    logTimer = window.setInterval(() => void refreshLog(), 1000);
  }
}

function text(id: string, value: string) {
  const node = document.getElementById(id);
  if (node) node.textContent = value;
}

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
  document.getElementById("side-pulse")?.classList.toggle("live", status.running);
  text("about", `TZ-VI Launcher ${status.version}  ·  ${status.sha256}`);
  document.getElementById("stats")?.classList.toggle("hidden", !status.running);
  document.getElementById("stop")?.classList.toggle("hidden", !status.running);
  const found = document.getElementById("exe-name");
  if (found) {
    found.textContent = status.game_ok ? "Game found" : "Game not found";
    found.classList.toggle("ok", status.game_ok);
  }
  const ready = status.game_ok && status.save_dir.length > 0;
  document.getElementById("need")?.classList.toggle("hidden", ready || status.running);
  const play = document.getElementById("play-go");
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

// The last 60 readings of each live number, for the small graphs under them.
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

let lastLog = "";

// One log line as a coloured row: the time, the level, then the text.
function logRow(line: string) {
  const row = document.createElement("p");
  const match = /^(\S+Z)\s+(INFO|WARN|ERROR|DEBUG|TRACE|info|warn|error|debug|trace)\s+(.*)$/.exec(line);
  if (!match) {
    row.textContent = line;
    return row;
  }
  const level = match[2].toLowerCase();
  row.className = level;
  if (/\bfps\b/.test(match[3]) && /ms/.test(match[3])) row.classList.add("pace");
  const time = document.createElement("span");
  time.className = "t";
  time.textContent = match[1].replace(/^.*T/, "").replace(/\.\d+Z$/, "");
  const tag = document.createElement("span");
  tag.className = "lv";
  tag.textContent = level;
  row.append(time, tag, match[3]);
  return row;
}

function renderLog() {
  const out = document.getElementById("console-out");
  if (!out) return;
  const filter = (document.getElementById("log-filter") as HTMLInputElement | null)?.value.trim().toLowerCase() ?? "";
  const atBottom = out.scrollHeight - out.scrollTop - out.clientHeight < 40;
  out.replaceChildren();
  const lines = lastLog.split(/\r?\n/).filter((l) => l.length > 0 && (!filter || l.toLowerCase().includes(filter)));
  if (lines.length === 0) {
    const empty = document.createElement("p");
    empty.className = "empty";
    empty.textContent = lastLog ? "No line matches the filter." : "No log yet. It fills in once TZ-VI is running.";
    out.append(empty);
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

document.getElementById("log-filter")?.addEventListener("input", () => renderLog());

// The picture settings in one line on the Play page.
function summary() {
  const pick = (id: string) => {
    const node = document.getElementById(id);
    return node instanceof HTMLSelectElement ? node.selectedOptions[0]?.textContent ?? "" : "";
  };
  const dlss = pick("TZVI_MENU_DLSS");
  const parts = [pick("TZVI_MENU_CONSOLE"), pick("TZVI_MENU_RES"), dlss === "Off" ? "No DLSS" : `DLSS ${dlss}`];
  text("sum-picture", parts.filter(Boolean).join("  ·  "));
}

document.querySelectorAll<HTMLButtonElement>(".tile[data-goto]").forEach((tile) => {
  tile.addEventListener("click", () => {
    const name = tile.dataset.goto;
    if (name === "console" || name === "settings") show(name);
  });
});

function grouped(n: number) {
  return n.toLocaleString("en-US");
}

function onPreload(payload: Preload) {
  const box = document.getElementById("prepare");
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
  const fill = document.getElementById("bar-fill");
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
    const node = document.getElementById(row.key);
    if (node instanceof HTMLSelectElement) node.value = row.value || (row.key === "TZVI_MENU_RT" ? "off" : node.value);
  }
  summary();
}

document.getElementById("titlebar")?.addEventListener("mousedown", (event) => {
  if ((event.target as HTMLElement).closest("button")) return;
  void getCurrentWindow().startDragging();
});

document.querySelectorAll<HTMLButtonElement>(".nav").forEach((button) => {
  button.addEventListener("click", () => {
    const name = button.dataset.page;
    if (name === "play" || name === "console" || name === "settings") show(name);
  });
});

document.getElementById("min")?.addEventListener("click", () => void getCurrentWindow().minimize());
document.getElementById("close")?.addEventListener("click", () => void getCurrentWindow().close());
document.getElementById("max")?.addEventListener("click", async () => {
  const win = getCurrentWindow();
  await win.toggleMaximize();
});

document.getElementById("play-go")?.addEventListener("click", async () => {
  if (latest?.running) return;
  if (!latest?.game_ok) {
    apply(await invoke<Status>("choose_game"));
    return;
  }
  const status = await invoke<Status>("play");
  apply(status);
  text("status", status.exe_ready ? "Starting" : "Unpacking TZ-VI.exe");
});

async function pickGame() {
  apply(await invoke<Status>("choose_game"));
}
async function pickSave() {
  apply(await invoke<Status>("choose_save"));
}

document.getElementById("pick-game")?.addEventListener("click", () => void pickGame());
document.getElementById("set-game")?.addEventListener("click", () => void pickGame());
document.getElementById("pick-save")?.addEventListener("click", () => void pickSave());
document.getElementById("set-save")?.addEventListener("click", () => void pickSave());
document.getElementById("play-now")?.addEventListener("click", () => void invoke("play_now"));
document.getElementById("quit-prep")?.addEventListener("click", async () => {
  await invoke("quit_preload");
  document.getElementById("prepare")?.classList.add("hidden");
  await refresh();
});
document.getElementById("stop")?.addEventListener("click", async () => {
  apply(await invoke<Status>("stop"));
  document.getElementById("prepare")?.classList.add("hidden");
});
document.getElementById("open-logs")?.addEventListener("click", () => void invoke("open_logs"));
document.getElementById("open-settings")?.addEventListener("click", () => void invoke("open_settings"));

void listen<Preload>("preload", (event) => onPreload(event.payload));
void listen("preload-closed", () => void refresh());
void listen("stopped", () => {
  document.getElementById("prepare")?.classList.add("hidden");
  void refresh();
});

for (const key of MENU) {
  document.getElementById(key)?.addEventListener("change", (event) => {
    const node = event.target;
    if (!(node instanceof HTMLSelectElement)) return;
    void invoke("set_menu", { key, value: node.value });
    summary();
  });
}

void refresh();
void loadMenu();
