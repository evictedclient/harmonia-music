// Harmonia desktop UI entry point.
import "@fontsource-variable/syne";
import "@fontsource-variable/manrope";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/layout.css";
import "./styles/pages.css";
import "./styles/overlays.css";
import "./styles/visualizer.css";
import "./styles/signin.css";
import { App } from "./app";
import { initTitlebar } from "./titlebar";

async function start(): Promise<void> {
  initTitlebar();
  const app = new App();
  if (import.meta.env.DEV) {
    (window as unknown as { __harmoniaDev?: App }).__harmoniaDev = app;
  }
  try {
    await app.init();
  } catch (error) {
    console.error("Harmonia failed to start", error);
    const root = document.getElementById("app");
    if (root) {
      const screen = document.createElement("div");
      screen.className = "fatal-screen";
      const title = document.createElement("h1");
      title.textContent = "Harmonia could not start.";
      const detail = document.createElement("p");
      detail.textContent = String((error as Error)?.message ?? error);
      screen.append(title, detail);
      root.replaceChildren(screen);
    }
  }
}

void start();
