import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";

/** What the backend says about an added file. */
interface FileInfo {
  path: string;
  format: string;
  targets: string[];
  error: string | null;
}

type State = "ready" | "busy" | "done" | "failed";

interface Row extends FileInfo {
  state: State;
  message: string;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const drop = $<HTMLElement>("drop");
const list = $<HTMLUListElement>("files");
const format = $<HTMLSelectElement>("format");
const outLabel = $<HTMLSpanElement>("out-label");
const outChange = $<HTMLButtonElement>("out-change");
const outReset = $<HTMLButtonElement>("out-reset");
const convertButton = $<HTMLButtonElement>("convert");
const clearButton = $<HTMLButtonElement>("clear");
const addButton = $<HTMLButtonElement>("add");
const summary = $<HTMLSpanElement>("summary");

let rows: Row[] = [];
let outDir: string | null = null;
let busy = false;
/** Progress or the outcome of the last run, shown under the buttons. */
let status = "";

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

async function addFiles(paths: string[]) {
  const known = new Set(rows.map((row) => row.path));
  const fresh = [...new Set(paths)].filter((path) => !known.has(path));
  if (fresh.length === 0) return;
  const infos = await invoke<FileInfo[]>("inspect", { paths: fresh });
  for (const info of infos) {
    const unsupported = !info.error && info.targets.length === 0;
    rows.push({
      ...info,
      state: info.error || unsupported ? "failed" : "ready",
      message:
        (info.error && sentence(info.error)) ??
        (unsupported ? `${info.format.toUpperCase() || "This file type"} isn't supported` : ""),
    });
  }
  status = "";
  render();
}

/** Formats every convertible file in the list can be turned into. */
function commonTargets(): string[] {
  const usable = rows.filter((row) => !row.error && row.targets.length > 0);
  if (usable.length === 0) return [];
  return usable[0].targets.filter((t) => usable.every((row) => row.targets.includes(t)));
}

function render() {
  list.replaceChildren(
    ...rows.map((row, index) => {
      const item = document.createElement("li");
      item.className = row.state;
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = fileName(row.path);
      name.title = row.path;
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = row.format.toUpperCase();
      const message = document.createElement("span");
      message.className = "message";
      message.textContent = row.message;
      const remove = document.createElement("button");
      remove.className = "remove";
      remove.textContent = "×";
      remove.title = "Remove from list";
      remove.setAttribute("aria-label", `Remove ${fileName(row.path)}`);
      remove.disabled = busy;
      remove.onclick = () => {
        rows.splice(index, 1);
        status = "";
        render();
      };
      item.append(name, kind, message, remove);
      return item;
    }),
  );

  const previous = format.value;
  const targets = commonTargets();
  format.replaceChildren(
    ...targets.map((target) => new Option(target.toUpperCase(), target)),
  );
  if (targets.includes(previous)) format.value = previous;

  drop.classList.toggle("compact", rows.length > 0);
  format.disabled = busy || targets.length === 0;
  convertButton.disabled = busy || targets.length === 0;
  clearButton.disabled = busy || rows.length === 0;
  addButton.disabled = busy;
  outChange.disabled = busy;
  outReset.disabled = busy;
  outReset.hidden = outDir === null;
  outLabel.textContent = outDir ? `Save to ${outDir}` : "Save next to the originals";
  const noCommonFormat =
    targets.length === 0 && rows.some((row) => !row.error && row.targets.length > 0);
  summary.textContent =
    status || (noCommonFormat ? "These files have no format in common. Remove some to continue." : "");
}

async function convertAll() {
  const to = format.value;
  const jobs = rows.filter((row) => !row.error && row.targets.includes(to));
  busy = true;
  status = "";
  for (const row of jobs) {
    row.state = "ready";
    row.message = "Waiting";
  }
  render();

  let done = 0;
  let failed = 0;
  for (const row of jobs) {
    row.state = "busy";
    row.message = "Converting…";
    render();
    try {
      const saved = await invoke<string>("convert", { path: row.path, to, outDir });
      row.state = "done";
      row.message = `Saved as ${fileName(saved)}`;
      done++;
    } catch (error) {
      row.state = "failed";
      row.message = sentence(String(error));
      failed++;
    }
    status = `Converting ${done + failed} of ${jobs.length}…`;
    render();
  }

  busy = false;
  status = failed
    ? `${done} converted, ${failed} failed`
    : `${done} converted`;
  render();
}

addButton.onclick = async () => {
  const picked = await open({ multiple: true, title: "Add files" });
  if (picked) await addFiles(picked);
};

outChange.onclick = async () => {
  const picked = await open({ directory: true, title: "Save converted files to" });
  if (picked) {
    outDir = picked;
    render();
  }
};

outReset.onclick = () => {
  outDir = null;
  render();
};

clearButton.onclick = () => {
  rows = [];
  status = "";
  render();
};

convertButton.onclick = convertAll;

await getCurrentWebview().onDragDropEvent((event) => {
  const kind = event.payload.type;
  drop.classList.toggle("over", kind === "enter" || kind === "over");
  if (kind === "drop" && !busy) void addFiles(event.payload.paths);
});

render();
