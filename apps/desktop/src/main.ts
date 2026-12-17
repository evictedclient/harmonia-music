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

async function start(): Promise<void> {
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
      root.innerHTML = `<div class="fatal-screen"><h1>Harmonia could not start.</h1><p>${String((error as Error)?.message ?? error)}</p></div>`;
    }
  }
}

void start();
