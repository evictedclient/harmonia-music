// Custom window title bar. The main window is undecorated in Tauri
// (`decorations: false`, `shadow: true`), so this bar supplies the drag area
// and the minimize / maximize / close buttons. In the browser dev preview it
// renders the same bar with inactive buttons so the frame can be reviewed.

import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "./tauri-bridge";
import { brandMark } from "./icons";

export function initTitlebar(): void {
  const root = document.documentElement;
  const frame = document.getElementById("app-frame");
  const bar = document.getElementById("titlebar");
  if (!frame || !bar) return;
  const mark = document.getElementById("titlebar-mark");
  if (mark) mark.innerHTML = brandMark(18);

  const tauri = isTauri();
  root.classList.toggle("is-tauri", tauri);
  root.classList.toggle("is-preview", !tauri);
  if (!tauri) return;

  const win = getCurrentWindow();
  const maxBtn = bar.querySelector<HTMLButtonElement>('[data-window-action="toggle-maximize"]');

  const syncMaximized = async (): Promise<void> => {
    try {
      const maximized = await win.isMaximized();
      frame.classList.toggle("is-maximized", maximized);
      root.classList.toggle("is-maximized", maximized);
      if (maxBtn) {
        const label = maximized ? "Restore" : "Maximize";
        maxBtn.setAttribute("aria-label", label);
        maxBtn.title = label;
      }
    } catch {
      // Ignore a closed window or an unsupported platform.
    }
  };

  bar.addEventListener("click", (event) => {
    const target = event.target as HTMLElement | null;
    const btn = target?.closest<HTMLButtonElement>("[data-window-action]");
    if (!btn) return;
    event.stopPropagation();
    switch (btn.dataset.windowAction) {
      case "minimize":
        void win.minimize();
        break;
      case "toggle-maximize":
        void win.toggleMaximize();
        break;
      case "close":
        // Fires CloseRequested, which the host turns into hide-to-tray.
        void win.close();
        break;
      default:
        break;
    }
  });

  void syncMaximized();
  void win.onResized(() => void syncMaximized()).catch(() => undefined);
}
