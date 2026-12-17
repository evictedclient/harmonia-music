#!/usr/bin/env node
// Builds the Tauri v2 static updater manifest (latest.json) for a Windows
// release. Run from the repository root after `tauri build` has produced the
// NSIS installer and its `.sig` file.
//
// Required env:
//   TAG             git tag, e.g. v0.2.0
//   INSTALLER_PATH  path to *-setup.exe
//   SIG_PATH        path to *-setup.exe.sig
//   GITHUB_REPOSITORY owner/repo (or set RELEASE_URL_BASE)
// Optional env:
//   NOTES           release notes text
//   NOTES_FILE      path to a release notes file (overrides NOTES)
// Usage: node scripts/make-updater-manifest.mjs [output.json]

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

function fail(message) {
  console.error(`make-updater-manifest: ${message}`);
  process.exit(1);
}

const tag = (process.env.TAG ?? "").trim();
if (!/^v\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(tag)) {
  fail(`TAG must be a semver tag such as v0.2.0 (got "${tag}")`);
}
const version = tag.slice(1);

const installerPath = (process.env.INSTALLER_PATH ?? "").trim();
const sigPath = (process.env.SIG_PATH ?? "").trim();
if (!installerPath || !sigPath) {
  fail("INSTALLER_PATH and SIG_PATH are required");
}

const installerName = path.basename(installerPath);
const signature = readFileSync(sigPath, "utf8").trim();
if (!signature) {
  fail(`signature file is empty: ${sigPath}`);
}

let urlBase = (process.env.RELEASE_URL_BASE ?? "").trim().replace(/\/+$/, "");
if (!urlBase) {
  const repo = (process.env.GITHUB_REPOSITORY ?? "").trim();
  if (!/^[^/\s]+\/[^/\s]+$/.test(repo)) {
    fail("GITHUB_REPOSITORY (owner/repo) or RELEASE_URL_BASE is required");
  }
  urlBase = `https://github.com/${repo}/releases/download/${tag}`;
}
const url = `${urlBase}/${encodeURIComponent(installerName)}`;

const notesFile = (process.env.NOTES_FILE ?? "").trim();
const notes = notesFile
  ? readFileSync(notesFile, "utf8").trim()
  : (process.env.NOTES ?? "").trim();

const outputPath = process.argv[2] || "artifacts/latest.json";
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature,
      url,
    },
  },
};

writeFileSync(outputPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
console.log(`Wrote ${outputPath} for ${version} (${installerName})`);
