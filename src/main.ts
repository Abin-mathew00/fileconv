import { getVersion } from "@tauri-apps/api/app";

const version = document.querySelector<HTMLParagraphElement>("#version");
if (version) {
  version.textContent = `Version ${await getVersion()}`;
}
