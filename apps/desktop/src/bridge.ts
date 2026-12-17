// Bridge selection. Production always uses the Tauri host. The fixture bridge
// is loaded only in a Vite dev server outside Tauri (dynamic import guarded by
// import.meta.env.DEV so it is absent from the production bundle).

import type { Bridge } from "./types";
import { isTauri, TauriBridge } from "./tauri-bridge";

export async function createBridge(): Promise<Bridge> {
  if (isTauri()) return new TauriBridge();
  if (import.meta.env.DEV) {
    const { FixtureBridge } = await import("./dev/fixture-bridge");
    return new FixtureBridge();
  }
  return new TauriBridge();
}

export { isTauri };
