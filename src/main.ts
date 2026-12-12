import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";

/** What the backend says about an added file. */
interface FileInfo {
  path: string;
  format: string;
  targets: string[];
  /** Audio and video, which need the optional pack. */
  needs_pack: boolean;
  error: string | null;
}

/** Whether the audio/video pack is installed. */
interface PackStatus {
  installed: boolean;
  download_size: number;
}

/** Progress of one file in a batch, sent by the backend. */
type Progress =
  | { state: "started"; index: number }
  | { state: "progress"; index: number; fraction: number }
  | { state: "done"; index: number; saved: string }
  | { state: "failed"; index: number; message: string }
  | { state: "cancelled"; index: number };

type State = "ready" | "busy" | "done" | "failed";

interface Row extends FileInfo {
  state: State;
  message: string;
  /** Formats this file has already been converted to, so they aren't redone. */
  doneAs: string[];
  element?: HTMLLIElement;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const drop = $<HTMLElement>("drop");
const list = $<HTMLUListElement>("files");
const format = $<HTMLSelectElement>("format");
const outLabel = $<HTMLSpanElement>("out-label");
const outChange = $<HTMLButtonElement>("out-change");
const outReset = $<HTMLButtonElement>("out-reset");
const convertButton = $<HTMLButtonElement>("convert");
const cancelButton = $<HTMLButtonElement>("cancel");
const clearButton = $<HTMLButtonElement>("clear");
const addButton = $<HTMLButtonElement>("add");
const progress = $<HTMLProgressElement>("progress");
const summary = $<HTMLSpanElement>("summary");
const packBox = $<HTMLElement>("pack");
const packText = $<HTMLParagraphElement>("pack-text");
const packGet = $<HTMLButtonElement>("pack-get");
const packCancel = $<HTMLButtonElement>("pack-cancel");
const packProgress = $<HTMLProgressElement>("pack-progress");

let rows: Row[] = [];
let outDir: string | null = null;
let busy = false;
/** Progress or the outcome of the last run, shown under the buttons. */
let status = "";
let pack: PackStatus = await invoke<PackStatus>("pack_status");
/** Set while the audio/video pack is downloading. */
let downloading = false;
let packError = "";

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
      doneAs: [],
    });
  }
  if (!busy) status = "";
  render();
}

const convertible = (row: Row) => !row.error && row.targets.length > 0;

/** Formats every convertible file in the list can be turned into. */
function commonTargets(): string[] {
  const usable = rows.filter(convertible);
  if (usable.length === 0) return [];
  return usable[0].targets.filter((t) => usable.every((row) => row.targets.includes(t)));
}

/** Files that still need converting to `to`. */
const pending = (to: string) =>
  rows.filter((row) => convertible(row) && row.targets.includes(to) && !row.doneAs.includes(to));

/** Refresh one file's line without rebuilding the list. */
function showRow(row: Row) {
  if (!row.element) return;
  row.element.className = row.state;
  row.element.querySelector(".message")!.textContent = row.message;
}

/** Rebuild the list and refresh the controls. */
function render() {
  list.replaceChildren(
    ...rows.map((row) => {
      const item = document.createElement("li");
      const name = document.createElement("span");
      name.className = "name";
      name.textContent = fileName(row.path);
      name.title = row.path;
      const kind = document.createElement("span");
      kind.className = "kind";
      kind.textContent = row.format.toUpperCase();
      const message = document.createElement("span");
      message.className = "message";
      const remove = document.createElement("button");
      remove.className = "remove";
      remove.textContent = "×";
      remove.title = "Remove from list";
      remove.setAttribute("aria-label", `Remove ${fileName(row.path)}`);
      remove.disabled = busy;
      remove.onclick = () => {
        rows = rows.filter((other) => other !== row);
        status = "";
        render();
      };
      item.append(name, kind, message, remove);
      row.element = item;
      showRow(row);
      return item;
    }),
  );
  updateControls();
}

/** Files in the list that can't be converted until the pack is installed. */
const waitingForPack = () => !pack.installed && rows.some((row) => convertible(row) && row.needs_pack);

function updateControls() {
  const previous = format.value;
  const targets = commonTargets();
  const options = targets.map((target) => target.toUpperCase()).join();
  if ([...format.options].map((o) => o.text).join() !== options) {
    format.replaceChildren(...targets.map((t) => new Option(t.toUpperCase(), t)));
    if (targets.includes(previous)) format.value = previous;
  }

  drop.classList.toggle("compact", rows.length > 0);
  format.disabled = busy || targets.length === 0;
  convertButton.hidden = busy;
  convertButton.disabled =
    targets.length === 0 || pending(format.value).length === 0 || waitingForPack() || downloading;
  cancelButton.hidden = !busy;
  clearButton.disabled = busy || rows.length === 0;
  outChange.disabled = busy;
  outReset.disabled = busy;
  outReset.hidden = outDir === null;
  outLabel.textContent = outDir ? `Save to ${outDir}` : "Save next to the originals";
  progress.hidden = !busy;

  packBox.hidden = !waitingForPack() && !downloading;
  packGet.hidden = downloading;
  packCancel.hidden = !downloading;
  packProgress.hidden = !downloading;
  const megabytes = Math.round(pack.download_size / 1e6);
  packText.textContent = downloading
    ? "Downloading the audio/video pack…"
    : packError ||
      `Audio and video need the free audio/video pack (${megabytes} MB, downloaded once from fileconv's GitHub page).`;

  const noCommonFormat = targets.length === 0 && rows.some(convertible);
  summary.textContent =
    status || (noCommonFormat ? "These files have no format in common. Remove some to continue." : "");
}

async function convertAll() {
  const to = format.value;
  const jobs = pending(to);
  if (jobs.length === 0) return;
  busy = true;
  for (const row of jobs) {
    row.state = "ready";
    row.message = "Waiting";
  }
  let done = 0;
  let failed = 0;
  let cancelled = 0;
  /** How far along each file under way is, for long audio/video files. */
  const fractions = new Map<number, number>();
  const showStatus = () => {
    const finished = done + failed + cancelled;
    const partly = [...fractions.values()].reduce((sum, f) => sum + f, 0);
    progress.max = jobs.length;
    progress.value = finished + partly;
    status = `Converted ${finished} of ${jobs.length}`;
  };
  showStatus();
  render();

  const channel = new Channel<Progress>();
  channel.onmessage = (update) => {
    const row = jobs[update.index];
    switch (update.state) {
      case "started":
        row.state = "busy";
        row.message = "Converting…";
        break;
      case "progress":
        row.message = `Converting… ${Math.floor(update.fraction * 100)}%`;
        fractions.set(update.index, update.fraction);
        break;
      case "done":
        row.state = "done";
        row.message = `Saved as ${fileName(update.saved)}`;
        row.doneAs.push(to);
        done++;
        break;
      case "failed":
        row.state = "failed";
        row.message = sentence(update.message);
        failed++;
        break;
      case "cancelled":
        row.state = "ready";
        row.message = "Cancelled";
        cancelled++;
        break;
    }
    if (update.state !== "progress" && update.state !== "started") fractions.delete(update.index);
    showRow(row);
    showStatus();
    if (update.state === "progress") summary.textContent = status;
    else updateControls();
  };

  try {
    await invoke("convert", { paths: jobs.map((row) => row.path), to, outDir, onProgress: channel });
  } catch (error) {
    failed = jobs.length - done;
    status = sentence(String(error));
  }
  // Let any progress messages still in flight arrive first.
  await new Promise((resolve) => setTimeout(resolve, 0));

  busy = false;
  const parts = [`${done} converted`];
  if (failed) parts.push(`${failed} failed`);
  if (cancelled) parts.push(`${cancelled} cancelled`);
  status = parts.join(", ");
  render();
}

packGet.onclick = async () => {
  downloading = true;
  packError = "";
  packProgress.removeAttribute("value");
  updateControls();
  const channel = new Channel<{ done: number; total: number }>();
  channel.onmessage = ({ done, total }) => {
    packProgress.max = total;
    packProgress.value = done;
    packText.textContent = `Downloading the audio/video pack… ${Math.round(done / 1e6)} of ${Math.round(total / 1e6)} MB`;
  };
  try {
    await invoke("install_pack", { onProgress: channel });
  } catch (error) {
    packError = String(error) === "cancelled" ? "" : sentence(String(error));
  }
  pack = await invoke<PackStatus>("pack_status");
  downloading = false;
  updateControls();
};

packCancel.onclick = () => void invoke("cancel");

addButton.onclick = async () => {
  const picked = await open({ multiple: true, title: "Add files" });
  if (picked) await addFiles(picked);
};

outChange.onclick = async () => {
  const picked = await open({ directory: true, title: "Save converted files to" });
  if (picked) {
    outDir = picked;
    updateControls();
  }
};

outReset.onclick = () => {
  outDir = null;
  updateControls();
};

clearButton.onclick = () => {
  rows = [];
  status = "";
  render();
};

format.onchange = updateControls;
convertButton.onclick = convertAll;
cancelButton.onclick = () => {
  cancelButton.disabled = true;
  status = "Cancelling…";
  updateControls();
  void invoke("cancel").finally(() => (cancelButton.disabled = false));
};

await getCurrentWebview().onDragDropEvent((event) => {
  const kind = event.payload.type;
  drop.classList.toggle("over", kind === "enter" || kind === "over");
  // Files dropped during a batch join the list for the next run.
  if (kind === "drop") void addFiles(event.payload.paths);
});

render();
