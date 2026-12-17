// Zero-dependency Chrome DevTools helper for visual QA in development.
// Usage: node scripts/cdp-shot.mjs <out.png> [js-expression] [width] [height] [waitMs]
// Requires Chrome running with --remote-debugging-port=9333 on the dev server.
import fs from "node:fs";

const [, , out, expr = "", widthArg = "1440", heightArg = "900", waitArg = "900"] = process.argv;
const port = process.env.CDP_PORT ?? "9333";
const width = Number(widthArg);
const height = Number(heightArg);
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
const target = targets.find((t) => t.type === "page");
if (!target) {
  console.error("No page target. Is Chrome running with --remote-debugging-port?");
  process.exit(1);
}

const ws = new WebSocket(target.webSocketDebuggerUrl);
let nextId = 1;
const pending = new Map();
const errors = [];

ws.addEventListener("message", (event) => {
  const msg = JSON.parse(event.data);
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) reject(new Error(msg.error.message));
    else resolve(msg.result);
    return;
  }
  if (msg.method === "Runtime.exceptionThrown") {
    errors.push(`exception: ${msg.params.exceptionDetails?.exception?.description ?? msg.params.exceptionDetails?.text}`);
  }
  if (msg.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(msg.params.type)) {
    errors.push(`${msg.params.type}: ${msg.params.args.map((a) => a.value ?? a.description ?? "").join(" ")}`);
  }
  if (msg.method === "Log.entryAdded" && msg.params.entry.level === "error") {
    errors.push(`log: ${msg.params.entry.text} ${msg.params.entry.url ?? ""}`);
  }
});

await new Promise((resolve, reject) => {
  ws.addEventListener("open", resolve);
  ws.addEventListener("error", reject);
});

function send(method, params = {}) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
}

await send("Runtime.enable");
await send("Log.enable");
await send("Page.enable");
await send("Emulation.setDeviceMetricsOverride", {
  width,
  height,
  deviceScaleFactor: 1,
  mobile: width < 600,
});

if (expr) {
  try {
    const res = await send("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
    if (res.exceptionDetails) errors.push(`eval: ${res.exceptionDetails.exception?.description ?? res.exceptionDetails.text}`);
    else if (res.result?.value !== undefined) console.log("eval:", JSON.stringify(res.result.value));
  } catch (error) {
    errors.push(`eval: ${error.message}`);
  }
}

await wait(Number(waitArg));
const shot = await send("Page.captureScreenshot", { format: "png", fromSurface: true });
fs.writeFileSync(out, Buffer.from(shot.data, "base64"));
console.log(`wrote ${out} (${width}x${height})`);
if (errors.length) {
  console.log("CONSOLE ISSUES:");
  for (const e of errors) console.log(" - " + e);
} else {
  console.log("console: clean");
}
ws.close();
