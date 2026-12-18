// Overlay regions: Resonance stage overlay, queue drawer, settings, devices,
// dialogs, account menu, context menu and toasts.

import type { App, SettingsTab } from "../app";
import type { DeviceSummary } from "../types";
import { brandMark, icon } from "../icons";
import {
  artistLine,
  clamp,
  cover,
  deviceTypeIcon,
  esc,
  estimatePosition,
  fmtCountdown,
  fmtDuration,
  fmtTime,
  iconButton,
  platformIcon,
  syncSleeveArt,
} from "../utils";
import { VISUALIZER_MODES, VISUALIZER_PALETTES } from "../visualizer";
import { updateLyricsUi } from "./lyrics";

// ------------------------------------------------------------ account menu

export function renderAccountMenu(app: App): string {
  if (!app.accountMenuOpen) return "";
  const spotify = app.auth.spotify;
  return `<div class="menu-layer">
    <div class="scrim scrim-clear" data-action="close:account-menu"></div>
    <div class="account-menu" role="menu" aria-label="Account">
      <div class="account-card">
        <span class="avatar avatar-lg">${esc((app.auth.account?.display_name ?? "H").slice(0, 1).toUpperCase())}</span>
        <div><strong>${esc(app.auth.account?.display_name ?? "Listener")}</strong><small>${spotify ? `Spotify connected as ${esc(spotify.display_name)}` : "Spotify not linked yet"}</small></div>
      </div>
      <div class="menu-sep"></div>
      <button type="button" class="menu-row" role="menuitem" data-action="nav:devices">${icon("devices", "", 18)} Devices</button>
      <button type="button" class="menu-row" role="menuitem" data-action="open:history">${icon("clockHistory", "", 18)} Played recently</button>
      <button type="button" class="menu-row" role="menuitem" data-action="open:settings">${icon("settings", "", 18)} Settings</button>
      <div class="menu-sep"></div>
      <button type="button" class="menu-row is-danger" role="menuitem" data-action="auth:logout">${icon("logout", "", 18)} Sign out</button>
    </div>
  </div>`;
}

// ------------------------------------------------------------ context menu

export function renderContextMenu(app: App): string {
  const menu = app.contextMenu;
  if (!menu) return "";
  const width = 248;
  const rowH = 38;
  const height = 36 + menu.items.length * rowH;
  const left = clamp(menu.x, 8, Math.max(8, window.innerWidth - width - 8));
  const top = clamp(menu.y, 8, Math.max(8, window.innerHeight - height - 8));
  return `<div class="menu-layer">
    <div class="scrim scrim-clear" data-action="close:context-menu"></div>
    <div class="context-menu" role="menu" style="left:${left}px;top:${top}px;width:${width}px">
      ${menu.title ? `<div class="context-title">${esc(menu.title)}</div>` : ""}
      ${menu.items
        .map(
          (item, i) =>
            `<button type="button" class="menu-row ${item.danger ? "is-danger" : ""}" role="menuitem" data-menu-index="${i}" ${item.disabled ? "disabled" : ""}>${item.icon ? icon(item.icon, "", 17) : ""}<span>${esc(item.label)}</span></button>`,
        )
        .join("")}
    </div>
  </div>`;
}

// ------------------------------------------------------ resonance stage overlay

export function stageOverlaySkeleton(): string {
  return `<div class="stage-overlay" role="dialog" aria-modal="true" aria-label="Resonance stage">
    <canvas id="overlay-canvas" class="stage-overlay-canvas" aria-hidden="true"></canvas>
    <div class="stage-overlay-wash" aria-hidden="true"></div>
    <header class="so-head">
      <div class="so-brand">${brandMark(26)}<span>Resonance stage</span></div>
      <div class="so-head-right">
        <div id="so-source"></div>
        ${iconButton("collapse", "Close full stage", { "data-action": "stage:close" })}
      </div>
    </header>
    <div class="so-body">
      <div class="so-left">
        <div class="so-art" id="so-art"></div>
        <div class="so-info" id="so-info"></div>
      </div>
      <div class="so-right">
        <div class="so-controls" id="so-controls"></div>
        <div class="so-viz" id="so-viz"></div>
        <div class="so-lyrics" id="so-lyrics" hidden></div>
        <div class="so-queue" id="so-queue"></div>
      </div>
    </div>
  </div>`;
}

function sourceBadgesHtml(app: App): string {
  const live = app.engine.isLive();
  const note =
    app.audio.active && !app.audio.capturing && app.audio.message
      ? `<span class="visual-note" title="${esc(app.audio.message)}">${icon("info", "", 13)} Visuals paused</span>`
      : "";
  return `<span class="source-badge ${live ? "is-live" : ""}" data-el="source-badge"><i></i>${live ? "Live from the song" : "Ambient"}</span>${note}`;
}

function transportHtml(app: App, big = false): string {
  const pb = app.playback;
  const track = pb?.track ?? null;
  const playing = pb?.status === "playing";
  const repeat = pb?.repeat ?? "off";
  const disabled = !track ? "disabled" : "";
  const repeatLabel = repeat === "off" ? "Repeat off" : repeat === "context" ? "Repeat playlist" : "Repeat track";
  return `<div class="transport ${big ? "transport-big" : ""}">
    <button type="button" class="icon-btn t-btn ${pb?.shuffle ? "is-active" : ""}" data-action="player:shuffle" ${disabled} aria-label="Shuffle" aria-pressed="${Boolean(pb?.shuffle)}" title="Shuffle">${icon("shuffle", "", 20)}</button>
    <button type="button" class="icon-btn t-btn" data-action="player:prev" ${disabled} aria-label="Previous track" title="Previous">${icon("prev", "", 24)}</button>
    <button type="button" class="play-btn ${big ? "play-btn-lg" : ""}" data-action="play:pause" aria-label="${playing ? "Pause" : "Play"}" title="${playing ? "Pause" : "Play"}">${icon(playing ? "pause" : "play", "", big ? 28 : 24)}</button>
    <button type="button" class="icon-btn t-btn" data-action="player:next" ${disabled} aria-label="Next track" title="Next">${icon("next", "", 24)}</button>
    <button type="button" class="icon-btn t-btn ${repeat !== "off" ? "is-active" : ""}" data-action="player:repeat" ${disabled} aria-label="${repeatLabel}" title="${repeatLabel}">${icon(repeat === "track" ? "repeatOne" : "repeat", "", 20)}</button>
  </div>`;
}

function seekHtml(app: App): string {
  const pb = app.playback;
  const track = pb?.track ?? null;
  const dur = track?.duration_ms ?? 0;
  const pos = pb ? estimatePosition(pb.position, app.now(), track?.duration_ms) : 0;
  const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;
  return `<div class="progress-row so-progress">
    <span class="time" data-el="elapsed">${fmtTime(pos)}</span>
    <input class="range seek-range" data-slider="seek" type="range" min="0" max="${Math.max(1, dur)}" step="250" value="${Math.max(0, Math.min(pos, Math.max(1, dur)))}" style="--fill:${pct.toFixed(2)}%" aria-label="Seek" aria-valuetext="${fmtTime(pos)} of ${fmtTime(dur)}" ${track ? "" : "disabled"} />
    <span class="time" data-el="duration">${fmtTime(dur)}</span>
  </div>`;
}

function volumeHtml(app: App): string {
  const vol = app.playback?.volume ?? 0;
  return `<div class="so-volume">
    <button type="button" class="icon-btn" data-action="player:mute" aria-label="${vol === 0 ? "Unmute" : "Mute"}" title="Mute">${icon(vol === 0 ? "volumeMute" : "volume", "", 20)}</button>
    <input class="range volume-range" data-slider="volume" type="range" min="0" max="100" step="1" value="${vol}" style="--fill:${vol}%" aria-label="Volume" aria-valuetext="${vol} percent" ${app.playback?.volume == null ? "disabled" : ""} />
    <span class="so-vol-num">${vol}</span>
  </div>`;
}

function vizControlsHtml(app: App, prefix: string): string {
  const cfg = app.settings.visualizer;
  return `<div class="viz-panel">
    <div class="viz-panel-head"><span class="viz-label">Visualiser</span><span class="viz-palette-name">${esc(VISUALIZER_PALETTES.find((p) => p.id === cfg.palette)?.label ?? "Lantern")}</span></div>
    <div class="segmented" role="group" aria-label="Visualiser mode">
      ${VISUALIZER_MODES.map((m) => `<button type="button" class="seg-btn ${cfg.mode === m.id ? "is-active" : ""}" data-action="visualizer:mode" data-mode="${m.id}" aria-pressed="${cfg.mode === m.id}" title="${esc(m.hint)}">${esc(m.label)}</button>`).join("")}
    </div>
    <div class="viz-panel-row">
      <div class="palette-row" role="group" aria-label="Visualiser palette">
        ${VISUALIZER_PALETTES.map((p) => `<button type="button" class="palette-dot ${cfg.palette === p.id ? "is-active" : ""}" data-action="visualizer:palette" data-palette="${p.id}" aria-label="${esc(p.label)} palette" aria-pressed="${cfg.palette === p.id}" title="${esc(p.label)}" style="--p1:${p.colors[0]};--p2:${p.colors[1]};--p3:${p.colors[2]}"><i></i></button>`).join("")}
      </div>
      <button type="button" class="mirror-toggle ${cfg.mirror ? "is-on" : ""}" data-action="visualizer:mirror" aria-pressed="${cfg.mirror}">Mirror</button>
    </div>
    <div class="viz-sliders">
      <label class="mini-slider"><span>Sensitivity</span><input class="range" data-slider="sensitivity" type="range" min="0.5" max="2" step="0.05" value="${cfg.sensitivity}" style="--fill:${(((cfg.sensitivity - 0.5) / 1.5) * 100).toFixed(1)}%" aria-label="Visualiser sensitivity" /></label>
      <label class="mini-slider"><span>Smoothing</span><input class="range" data-slider="smoothing" type="range" min="0" max="0.95" step="0.01" value="${cfg.smoothing}" style="--fill:${((cfg.smoothing / 0.95) * 100).toFixed(1)}%" aria-label="Visualiser smoothing" /></label>
    </div>
    <span class="sr-only">${esc(prefix)} visualiser controls</span>
  </div>`;
}

export function updateStageOverlay(app: App): void {
  const root = document.querySelector(".stage-overlay");
  if (!root) return;
  const pb = app.playback;
  const track = pb?.track ?? null;
  const source = root.querySelector<HTMLElement>("#so-source");
  const art = root.querySelector<HTMLElement>("#so-art");
  const info = root.querySelector<HTMLElement>("#so-info");
  const controls = root.querySelector<HTMLElement>("#so-controls");
  const viz = root.querySelector<HTMLElement>("#so-viz");
  const queue = root.querySelector<HTMLElement>("#so-queue");
  if (source) source.innerHTML = sourceBadgesHtml(app);
  if (art) {
    const buildOverlaySleeve = (t: { album: { id: string; name: string }; cover_url: string | null; title: string }) =>
      `<button type="button" class="so-sleeve" data-action="open:album" data-id="${esc(t.album.id)}" aria-label="Open album ${esc(t.album.name)}">${cover(t.cover_url, t.title, "cover-so", { eager: true })}</button><div class="so-sleeve-glow" aria-hidden="true"></div>`;
    syncSleeveArt(art, track, `<div class="so-idle">${brandMark(120)}</div>`, buildOverlaySleeve, (root, t) => {
      const sleeve = root.querySelector<HTMLButtonElement>(".so-sleeve");
      if (sleeve) {
        sleeve.dataset.id = t.album.id;
        sleeve.setAttribute("aria-label", `Open album ${t.album.name}`);
      }
    });
  }
  if (info) {
    if (track) {
      const saved = app.isSaved(track.uri);
      const remote = Boolean(app.localDeviceId && pb && pb.owner_device_id !== app.localDeviceId);
      info.innerHTML = `
        <div class="stage-context">${pb?.context?.title ? `Playing from ${esc(pb.context.title)}` : remote ? `Playing on ${esc(pb?.owner_device_name ?? "another device")}` : app.syncEnabled ? "On this PC" : "Unsynced · On this PC"}</div>
        <div class="so-title-row"><h1 class="so-title">${esc(track.title)}</h1><button type="button" class="icon-btn ${saved ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(track.uri)}" aria-label="${saved ? "Remove from Liked songs" : "Save to Liked songs"}" aria-pressed="${saved}">${icon(saved ? "heartFilled" : "heart", "", 23)}</button></div>
        <div class="so-artists">${track.artists.map((a) => `<button type="button" class="link-subtle" data-action="open:artist" data-id="${esc(a.id)}">${esc(a.name)}</button>`).join('<span class="slash">/</span>')}</div>`;
    } else {
      info.innerHTML = `<div class="stage-context">${app.syncEnabled ? "On this PC" : "Unsynced · On this PC"}</div><h1 class="so-title is-idle">Nothing is playing yet.</h1><p class="stage-empty-copy">${app.syncEnabled ? "Choose something from your library, or play from your phone." : "Devices are unsynced. Play something here, or sync devices to share one session."}</p>`;
    }
  }
  if (controls) {
    controls.innerHTML = `${seekHtml(app)}${transportHtml(app, true)}<div class="so-meta-row">${volumeHtml(app)}<div class="so-meta-actions"><button type="button" class="icon-btn ${app.lyricsOpen ? "is-active" : ""}" data-action="toggle:lyrics" aria-label="${app.lyricsOpen ? "Hide lyrics" : "Show lyrics"}" aria-pressed="${app.lyricsOpen}" title="${app.lyricsOpen ? "Hide lyrics (L)" : "Lyrics (L)"}">${icon("lyrics", "", 20)}</button><button type="button" class="icon-btn" data-action="player:queue" aria-label="Open queue" title="Queue">${icon("queue", "", 20)}</button></div></div>`;
  }
  if (viz) viz.innerHTML = vizControlsHtml(app, "Stage overlay");
  if (queue) {
    queue.hidden = app.lyricsOpen;
    const up = pb?.queue.upcoming ?? [];
    queue.innerHTML = `<div class="stage-queue-head"><span>Up next</span><button type="button" class="link-subtle" data-action="player:queue">Queue</button></div>${
      up.length
        ? up
            .slice(0, 3)
            .map(
              (entry) => `<div class="stage-q-row"><button type="button" class="stage-q-cover" data-action="play:track" data-uri="${esc(entry.track.uri)}" aria-label="Play ${esc(entry.track.title)}">${cover(entry.track.cover_url, entry.track.title, "cover-36")}</button><div class="stage-q-meta"><button type="button" class="stage-q-title" data-action="play:track" data-uri="${esc(entry.track.uri)}">${esc(entry.track.title)}</button><span>${esc(artistLine(entry.track))}</span></div></div>`,
            )
            .join("")
        : `<p class="stage-q-empty">The queue is empty.</p>`
    }`;
  }
  updateLyricsUi(app);
}

// ---------------------------------------------------------------- queue drawer

export function renderQueueDrawer(app: App): string {
  const pb = app.playback;
  const track = pb?.track ?? null;
  const up = pb?.queue.upcoming ?? [];
  const prev = pb?.queue.previous ?? [];
  const qRow = (entry: (typeof up)[number], index: number) => `<div class="queue-row">
    <span class="queue-num">${index + 1}</span>
    <button type="button" class="queue-cover" data-action="play:track" data-uri="${esc(entry.track.uri)}" aria-label="Play ${esc(entry.track.title)}">${cover(entry.track.cover_url, entry.track.title, "cover-42")}</button>
    <div class="queue-meta"><button type="button" class="queue-title" data-action="play:track" data-uri="${esc(entry.track.uri)}">${esc(entry.track.title)}</button><span>${esc(artistLine(entry.track))}${entry.source === "queue" ? ' <em class="queue-tag">Play next</em>' : ""}</span></div>
    <button type="button" class="icon-btn" data-action="play:track" data-uri="${esc(entry.track.uri)}" aria-label="Play ${esc(entry.track.title)} now">${icon("play", "", 17)}</button>
  </div>`;
  return `<div class="queue-layer">
    <div class="scrim queue-scrim" data-action="close:queue"></div>
    <aside class="queue-drawer" role="dialog" aria-modal="true" aria-label="Queue">
      <header class="drawer-head">
        <div><span class="detail-kind">Playback</span><h2>Queue</h2></div>
        ${iconButton("x", "Close queue", { "data-action": "close:queue" })}
      </header>
      <div class="queue-scroll">
        ${
          track
            ? `<section class="queue-section">
                <h3>Now playing</h3>
                <div class="queue-row is-now">
                  <button type="button" class="queue-cover" data-action="open:album" data-id="${esc(track.album.id)}" aria-label="Open album ${esc(track.album.name)}">${cover(track.cover_url, track.title, "cover-52")}</button>
                  <div class="queue-meta"><button type="button" class="queue-title" data-action="open:album" data-id="${esc(track.album.id)}">${esc(track.title)}</button><span>${esc(artistLine(track))}</span></div>
                  ${pb?.status === "playing" ? '<span class="eq" aria-label="Playing"><i></i><i></i><i></i></span>' : ""}
                </div>
              </section>
              <section class="queue-section">
                <h3>Up next <span class="queue-count">${up.length}</span></h3>
                ${up.length ? up.map((e, i) => qRow(e, i)).join("") : `<p class="queue-empty">The queue is empty. Add a track and it will play next.</p>`}
              </section>
              ${
                prev.length
                  ? `<details class="queue-prev"><summary>Played earlier <span class="queue-count">${prev.length}</span></summary>${prev.slice(0, 10).map((e, i) => qRow(e, i)).join("")}</details>`
                  : ""
              }`
            : `<div class="queue-empty-state"><div class="state-icon state-icon-soft">${icon("queue", "", 24)}</div><h3>Nothing is playing yet.</h3><p>Choose something from your library, or play from your phone.</p></div>`
        }
      </div>
    </aside>
  </div>`;
}

// ---------------------------------------------------------------- settings

const SETTINGS_TABS: { id: SettingsTab; label: string; icon: string }[] = [
  { id: "playback", label: "Playback", icon: "play" },
  { id: "visualizer", label: "Visualiser", icon: "visualizer" },
  { id: "appearance", label: "Appearance", icon: "sliders" },
  { id: "soloist", label: "Soloist", icon: "disc" },
  { id: "account", label: "Account", icon: "user" },
];

function toggleRow(id: string, label: string, desc: string, checked: boolean, setting: string): string {
  return `<label class="setting-toggle" for="${id}">
    <span><strong>${esc(label)}</strong><small>${esc(desc)}</small></span>
    <span class="switch"><input id="${id}" type="checkbox" data-setting="${setting}" ${checked ? "checked" : ""} /><i></i></span>
  </label>`;
}

function selectRow(id: string, label: string, desc: string, setting: string, value: string, options: { value: string; label: string }[]): string {
  return `<label class="setting-field" for="${id}">
    <span><strong>${esc(label)}</strong><small>${esc(desc)}</small></span>
    <select id="${id}" data-setting="${setting}">${options.map((o) => `<option value="${esc(o.value)}" ${o.value === value ? "selected" : ""}>${esc(o.label)}</option>`).join("")}</select>
  </label>`;
}

function settingsPlayback(app: App): string {
  const p = app.settings.playback;
  const connectId = p.default_connect_device_id ?? "";
  const devices = app.connectDevices;
  const options = [{ value: "", label: "Ask every time" }, ...devices.map((d) => ({ value: d.id, label: d.name }))];
  if (connectId && !devices.some((d) => d.id === connectId)) options.push({ value: connectId, label: "Saved device" });
  return `<h3 class="panel-title">Playback</h3><p class="panel-sub">How Harmonia starts your player and steps through music.</p>
    ${toggleRow("set-launch", "Start Soloist with Harmonia", "Launch your Soloist executable when the desktop app opens.", p.launch_soloist_on_start, "launch_soloist")}
    ${selectRow("set-seek", "Seek step", "Used by the arrow shortcuts and the seek buttons.", "seek_step", String(p.seek_step_ms / 1000), [{ value: "5", label: "5 seconds" }, { value: "10", label: "10 seconds" }, { value: "15", label: "15 seconds" }, { value: "30", label: "30 seconds" }, { value: "60", label: "60 seconds" }])}
    ${selectRow("set-volstep", "Volume step", "How much each volume key press moves the level.", "volume_step", String(p.volume_step), [{ value: "2", label: "2 percent" }, { value: "5", label: "5 percent" }, { value: "10", label: "10 percent" }])}
    ${selectRow("set-connect", "Preferred handoff target", "Suggested first when you move playback from this PC.", "default_connect_device", connectId, options)}
    <div class="panel-note">${icon("info", "", 15)} Playback on this PC needs Spotify Premium and your own Spotify Soloist build. Visuals follow what your speakers play.</div>`;
}

function settingsVisualizer(app: App): string {
  const v = app.settings.visualizer;
  return `<h3 class="panel-title">Visualiser</h3><p class="panel-sub">Five ways to see sound. These settings mirror in the Resonance stage and on stage view.</p>
    <div class="viz-mode-cards" role="group" aria-label="Visualiser mode">
      ${VISUALIZER_MODES.map((m) => `<button type="button" class="viz-mode-card ${v.mode === m.id ? "is-active" : ""}" data-action="visualizer:mode" data-mode="${m.id}" aria-pressed="${v.mode === m.id}"><strong>${esc(m.label)}</strong><small>${esc(m.hint)}</small></button>`).join("")}
    </div>
    <div class="setting-block"><span class="setting-label">Palette</span><div class="palette-cards" role="group" aria-label="Visualiser palette">${VISUALIZER_PALETTES.map((p) => `<button type="button" class="palette-card ${v.palette === p.id ? "is-active" : ""}" data-action="visualizer:palette" data-palette="${p.id}" aria-pressed="${v.palette === p.id}"><span class="palette-swatch" style="--p1:${p.colors[0]};--p2:${p.colors[1]};--p3:${p.colors[2]}"></span><span>${esc(p.label)}</span></button>`).join("")}</div></div>
    <label class="slider-field"><span><strong>Sensitivity</strong><small>How strongly bands push the picture.</small></span><div class="slider-field-row"><input class="range" data-slider="sensitivity" type="range" min="0.5" max="2" step="0.05" value="${v.sensitivity}" style="--fill:${(((v.sensitivity - 0.5) / 1.5) * 100).toFixed(1)}%" aria-label="Sensitivity" /><output data-el="sensitivity-out">${v.sensitivity.toFixed(2)}×</output></div></label>
    <label class="slider-field"><span><strong>Smoothing</strong><small>Higher values move more slowly and calmly.</small></span><div class="slider-field-row"><input class="range" data-slider="smoothing" type="range" min="0" max="0.95" step="0.01" value="${v.smoothing}" style="--fill:${((v.smoothing / 0.95) * 100).toFixed(1)}%" aria-label="Smoothing" /><output data-el="smoothing-out">${v.smoothing.toFixed(2)}</output></div></label>
    ${toggleRow("set-mirror", "Mirror the field", "Reflect bars and ridges around the centre so the stage feels symmetrical.", v.mirror, "mirror")}
    <div class="panel-note">${icon("info", "", 15)} On Windows, visuals capture only Soloist's audio with WASAPI process loopback, so other apps do not change them. Harmonia does not record or save audio.</div>`;
}

function settingsAppearance(app: App): string {
  const a = app.settings.appearance;
  return `<h3 class="panel-title">Appearance</h3><p class="panel-sub">Small adjustments to how the room feels.</p>
    ${toggleRow("set-motion", "Reduce motion", "Calmer transitions and slower, quieter visual movements. Your system's reduce-motion setting is respected too.", a.reduce_motion, "reduce_motion")}
    ${toggleRow("set-rail", "Collapse sidebar", "Keep navigation to icons and covers so cover art gets more room.", a.rail_collapsed, "rail_collapsed")}
    <div class="palette-preview"><span style="background:#06141B"></span><span style="background:#0B2029"></span><span style="background:#12313C"></span><span style="background:#F4EDDF"></span><span style="background:#F3C969"></span><span style="background:#62E0CF"></span><span style="background:#FF7E6B"></span></div>
    <p class="palette-preview-copy">Tide-line instrument palette: Abyss, Harbour, Shoal, Shell, Lantern, Tidal and Coral. Type is set in Syne and Manrope.</p>`;
}

function settingsSoloist(app: App): string {
  const s = app.soloist;
  const stateLabel: Record<string, string> = {
    not_configured: "Not set up",
    stopped: "Stopped",
    starting: "Starting",
    running: "Running",
    expired: "Build expired",
    error: "Needs attention",
  };
  const tone = s.state === "running" ? "ok" : s.state === "starting" ? "wait" : s.state === "expired" || s.state === "error" ? "bad" : "idle";
  const running = s.state === "running" || s.state === "starting";
  return `<h3 class="panel-title">Spotify Soloist</h3><p class="panel-sub">Soloist is Spotify's headless player. Harmonia controls it over a local-only socket and never bundles or shares it.</p>
    <div class="soloist-status tone-${tone}">
      <div class="soloist-status-head"><span class="status-pill"><i></i>${esc(stateLabel[s.state] ?? s.state)}</span>${s.ws_port ? `<span class="soloist-meta">Local socket ${s.ws_port}</span>` : ""}</div>
      <div class="soloist-grid">
        <div><small>Device name</small><strong>${esc(s.device_name || "Not set")}</strong></div>
        <div><small>Version</small><strong>${esc(s.version ?? "Unknown")}</strong></div>
        <div><small>Build expires</small><strong>${esc(s.expires_at ?? "Unknown")}</strong></div>
        <div><small>API key</small><strong>${s.api_key_set ? "Saved in Credential Manager" : "Not saved"}</strong></div>
      </div>
      ${s.message ? `<p class="soloist-message">${esc(s.message)}</p>` : ""}
      ${s.state === "expired" ? `<p class="soloist-message is-bad">This Soloist build has expired. Download a new build from Spotify, replace the executable and start Soloist again.</p>` : ""}
    </div>
    <form class="form-grid" id="soloist-form" data-form="soloist" novalidate>
      <label class="form-field"><span>Soloist executable</span><div class="input-with-btn"><input id="soloist-path" type="text" autocomplete="off" spellcheck="false" placeholder="C:\\Users\\you\\Downloads\\soloist\\soloist.exe" value="${esc(s.binary_path ?? "")}" /><button type="button" class="btn btn-secondary btn-sm" data-action="soloist:pick">Choose file</button></div></label>
      <label class="form-field"><span>Spotify Soloist API key</span><input id="soloist-key" type="password" autocomplete="new-password" placeholder="${s.api_key_set ? "Saved. Type a new key only to replace it." : "Paste the key from your Spotify developer dashboard"}" /><small>Stored in Windows Credential Manager. It is never shown again or added to synced settings.</small></label>
      <label class="form-field"><span>Device name in Spotify Connect</span><input id="soloist-name" type="text" maxlength="48" autocomplete="off" value="${esc(s.device_name || app.localDeviceName)}" /></label>
      <div class="form-actions">
        <button type="submit" class="btn btn-primary" ${app.soloistSaving ? "disabled" : ""}>${app.soloistSaving ? "Saving…" : "Save setup"}</button>
        ${
          running
            ? `<button type="button" class="btn btn-ghost" data-action="soloist:stop">${icon("pause", "", 15)} Stop Soloist</button>`
            : `<button type="button" class="btn btn-secondary" data-action="soloist:start">${icon("play", "", 15)} Start Soloist</button>`
        }
        <button type="button" class="btn btn-ghost" data-action="soloist:docs">${icon("external", "", 15)} Get Soloist and an API key</button>
      </div>
    </form>
    <div class="panel-note">${icon("key", "", 15)} An API key comes from your own Spotify for Developers account (Premium required). Soloist builds expire 90 days after their build date.</div>`;
}

function settingsAccount(app: App): string {
  const spotify = app.auth.spotify;
  const devices = app.devices.length ? app.devices : app.auth.device ? [app.auth.device] : [];
  return `<h3 class="panel-title">Account</h3><p class="panel-sub">This device, your Spotify link and the backend that keeps everything in sync.</p>
    <div class="account-panel">
      <span class="avatar avatar-lg">${esc((app.auth.account?.display_name ?? "H").slice(0, 1).toUpperCase())}</span>
      <div><strong>${esc(app.auth.account?.display_name ?? "Listener")}</strong><small>${spotify ? `Spotify: ${esc(spotify.display_name)}` : "Spotify is not linked. Sign in again to connect it."}</small></div>
    </div>
    <dl class="info-list">
      <div><dt>Backend</dt><dd>${esc(app.auth.backend_url || "Not set")} <span class="status-inline ${app.online ? "ok" : "off"}">${app.online ? "Connected" : "Offline"}</span></dd></div>
      <div><dt>This device</dt><dd>${esc(app.localDeviceName)} <span class="status-inline">Windows</span></dd></div>
      <div><dt>Linked devices</dt><dd>${devices.length} ${devices.length === 1 ? "device" : "devices"} <button type="button" class="link-subtle" data-action="nav:devices">Manage devices</button></dd></div>
      <div><dt>App version</dt><dd>Harmonia ${esc(app.version)} <span class="status-inline">protocol v1</span></dd></div>
      ${
        app.updateInfo?.available
          ? `<div><dt>Update available</dt><dd>Harmonia ${esc(app.updateInfo.version ?? "")} <button type="button" class="link-subtle" data-action="update:install" ${app.updateInstalling ? "disabled" : ""}>${app.updateInstalling ? "Installing…" : "Install and restart"}</button></dd></div>`
          : ""
      }
    </dl>
    <div class="form-actions">
      <button type="button" class="btn btn-secondary" data-action="nav:devices">${icon("devices", "", 16)} Devices and pairing</button>
      <button type="button" class="btn btn-secondary" data-action="update:check" ${app.updateChecking || app.updateInstalling ? "disabled" : ""}>${icon("refresh", "", 16)} ${app.updateChecking ? "Checking for updates…" : "Check for updates"}</button>
      <button type="button" class="btn btn-ghost is-danger" data-action="auth:logout">${icon("logout", "", 16)} Sign out</button>
    </div>
    <div class="panel-note">${icon("refresh", "", 15)} Harmonia checks for updates automatically at start-up and installs verified releases.</div>
    <div class="panel-note">${icon("info", "", 15)} Your backend URL is ${
      /^https:\/\//i.test(app.auth.backend_url) ? "using HTTPS." : "not using HTTPS. Use an HTTPS address outside local development."
    } Session tokens live in Windows Credential Manager.</div>`;
}

export function renderSettingsModal(app: App): string {
  if (!app.settingsOpen) return "";
  const tab = app.settingsTab;
  const content =
    tab === "visualizer"
      ? settingsVisualizer(app)
      : tab === "appearance"
        ? settingsAppearance(app)
        : tab === "soloist"
          ? settingsSoloist(app)
          : tab === "account"
            ? settingsAccount(app)
            : settingsPlayback(app);
  return `<div class="modal-layer">
    <div class="modal-scrim" data-action="close:settings"></div>
    <section class="modal settings-modal" role="dialog" aria-modal="true" aria-label="Settings">
      <header class="modal-head">
        <div><span class="detail-kind">Settings</span><h2>Tune Harmonia</h2></div>
        ${iconButton("x", "Close settings", { "data-action": "close:settings" })}
      </header>
      <div class="settings-layout">
        <nav class="settings-nav" aria-label="Settings sections">
          ${SETTINGS_TABS.map((t) => `<button type="button" class="settings-tab ${tab === t.id ? "is-active" : ""}" data-action="settings:tab" data-tab="${t.id}" aria-current="${tab === t.id ? "page" : "false"}">${icon(t.icon, "", 18)}<span>${t.label}</span></button>`).join("")}
        </nav>
        <div class="settings-panel" id="settings-panel">${content}</div>
      </div>
    </section>
  </div>`;
}

// ---------------------------------------------------------------- devices

function deviceRow(app: App, d: DeviceSummary): string {
  const current = d.is_current || d.id === app.localDeviceId;
  const busy = app.unlinkBusyId === d.id;
  return `<div class="device-row">
    <span class="device-icon">${icon(platformIcon(d.platform), "", 20)}</span>
    <div class="device-meta"><strong>${esc(d.name)} ${current ? '<span class="badge-soft">This PC</span>' : ""}</strong><small><i class="online-dot ${d.online ? "is-on" : ""}"></i>${d.online ? "Online" : "Offline"} / ${esc(d.platform === "ios" ? "iPhone" : d.platform === "macos" ? "Mac" : d.platform)}</small></div>
    ${
      current
        ? `<button type="button" class="btn btn-ghost btn-sm" data-action="device:unlink" data-id="${esc(d.id)}" aria-label="Sign out this PC" title="Sign out this PC" ${busy ? "disabled" : ""}>${icon("logout", "", 14)} ${busy ? "Signing out…" : "Sign out this PC"}</button>`
        : ""
    }
  </div>`;
}

function playbackDeviceRow(app: App, d: DeviceSummary): string {
  const current = d.is_current || d.id === app.localDeviceId;
  const selected = app.effectivePlaybackDeviceId() === d.id;
  const label = d.platform === "ios" ? "iPhone" : current ? "This PC" : d.platform === "macos" ? "Mac" : esc(d.platform);
  return `<button type="button" class="choose-row playback-device-row ${selected ? "is-active" : ""}" data-action="sync:device" data-id="${esc(d.id)}" aria-pressed="${selected}" ${app.syncBusy ? "disabled" : ""}>
    <span class="device-icon">${icon(platformIcon(d.platform), "", 20)}</span>
    <span class="choose-meta"><strong>${esc(d.name)}${current ? ' <span class="badge-soft">This PC</span>' : ""}</strong><small><i class="online-dot ${d.online ? "is-on" : ""}"></i>${d.online ? "Online" : "Offline"} / ${esc(label)}</small></span>
    ${selected ? '<span class="badge-live">Playing from</span>' : `<span class="playback-device-pick-label">${app.syncBusy ? "…" : "Play from here"}</span>`}
  </button>`;
}

function pairingPanel(app: App): string {
  if (app.pairingClaimed && !app.pairing) {
    return `<div class="pairing-success">
      <span class="success-ring">${icon("check", "", 30)}</span>
      <h3>${esc(app.pairingClaimed.name)} linked.</h3>
      <p>It is signed in with its own session and can control this PC and hand playback over. Signing out on one device never signs out the other.</p>
      <button type="button" class="btn btn-secondary" data-action="pairing:create">${icon("qr", "", 16)} Link another phone</button>
    </div>`;
  }
  if (app.pairing) {
    const remaining = Math.max(0, Math.ceil((app.pairing.expires_at - Date.now()) / 1000));
    return `<div class="pairing-live">
      <div class="qr-frame" aria-label="Pairing QR code"><div class="qr-code">${app.pairing.qr_svg}</div><span class="qr-corner c1"></span><span class="qr-corner c2"></span><span class="qr-corner c3"></span><span class="qr-corner c4"></span></div>
      <p class="pairing-instruction">Open Harmonia on your iPhone, tap <strong>Scan desktop QR</strong>, and point the camera here.</p>
      <p class="pairing-expiry">${icon("clock", "", 14)} This code works once and expires in <strong data-el="pairing-countdown">${fmtCountdown(remaining)}</strong>.</p>
      <div class="pairing-actions">
        <button type="button" class="btn btn-secondary btn-sm" data-action="pairing:copy">${icon("copy", "", 15)} Copy link</button>
        <button type="button" class="btn btn-ghost btn-sm" data-action="pairing:cancel">Cancel</button>
      </div>
      <p class="pairing-url">${esc(app.auth.backend_url)}</p>
    </div>`;
  }
  return `<div class="pairing-empty">
    <div class="pairing-art" aria-hidden="true">${icon("qr", "", 40)}<span></span></div>
    <h3>Link your phone</h3>
    <p>Scan with Harmonia on your iPhone. Open Harmonia, tap Scan desktop QR, and point the camera here.</p>
    <button type="button" class="btn btn-primary" data-action="pairing:create" ${app.pairingBusy ? "disabled" : ""}>${icon("qr", "", 17)} ${app.pairingBusy ? "Creating code…" : "Show pairing code"}</button>
    ${app.pairingError ? `<p class="form-error" role="alert">${esc(app.pairingError)}</p>` : ""}
  </div>`;
}

export function renderDevicesModal(app: App): string {
  if (!app.devicesOpen) return "";
  const devices = app.devices.length ? app.devices : app.auth.device ? [app.auth.device] : [];
  const connect = app.connectDevices;
  return `<div class="modal-layer">
    <div class="modal-scrim" data-action="close:devices"></div>
    <section class="modal devices-modal" role="dialog" aria-modal="true" aria-label="Devices">
      <header class="modal-head">
        <div><span class="detail-kind">Devices</span><h2>Listen together</h2></div>
        ${iconButton("x", "Close devices", { "data-action": "close:devices" })}
      </header>
      <div class="devices-layout">
        <section class="pairing-panel">
          <div class="panel-heading"><span class="detail-kind">Pair a phone</span><h3>Scan to sign in</h3></div>
          ${pairingPanel(app)}
        </section>
        <div class="devices-side">
          <section class="devices-section sync-section">
            <div class="section-head"><h3>Sync</h3><button type="button" class="btn ${app.syncEnabled ? "btn-secondary" : "btn-primary"} btn-sm" data-action="sync:toggle" aria-pressed="${app.syncEnabled}" ${app.syncBusy ? "disabled" : ""}>${icon(app.syncEnabled ? "wifiOff" : "cast", "", 14)} ${app.syncBusy ? "Saving…" : app.syncEnabled ? "Unsync devices" : "Sync devices"}</button></div>
            <p class="devices-hint">${app.syncEnabled ? "Devices share one playback session. Choose which device plays it; the other device controls it." : "Devices are unsynced. This PC and your iPhone can play different songs at the same time."}</p>
            ${app.syncEnabled ? `<div class="playback-device-list" role="group" aria-label="Playback device">${devices.length ? devices.map((d) => playbackDeviceRow(app, d)).join("") : `<p class="queue-empty">No linked devices yet.</p>`}</div>` : ""}
          </section>
          <section class="devices-section">
            <div class="section-head"><h3>Your devices</h3><span class="section-count">${devices.length}</span></div>
            <p class="devices-hint">Every device signs in separately. Signing out on one device never signs out the others, and it pauses playback.</p>
            <div class="device-list">${devices.length ? devices.map((d) => deviceRow(app, d)).join("") : `<p class="queue-empty">No linked devices yet.</p>`}</div>
          </section>
          <section class="devices-section">
            <div class="section-head"><h3>Spotify Connect</h3><button type="button" class="link-subtle" data-action="connect:refresh" aria-label="Refresh Spotify Connect devices">${icon("refresh", "", 14)} Refresh</button></div>
            <p class="devices-hint">Move the music without losing your place. Handoff uses Spotify Connect and needs Premium.</p>
            ${
              app.connectLoading
                ? `<div class="connect-skeleton"><i></i><i></i><i></i></div>`
                : app.connectError
                  ? `<p class="form-error">${esc(app.connectError)}</p>`
                  : connect.length
                    ? `<div class="connect-list">${connect
                        .map((d) => {
                          const active = d.is_active;
                          const busy = app.handoffBusyId === d.id;
                          return `<div class="connect-row ${active ? "is-active" : ""}">
                            <span class="device-icon">${icon(deviceTypeIcon(d.device_type), "", 20)}</span>
                            <div class="device-meta"><strong>${esc(d.name)}</strong><small>${active ? "Playing now" : "Available"}${d.volume_percent != null ? ` / Volume ${d.volume_percent}%` : ""}</small></div>
                            ${active ? '<span class="badge-live">Active</span>' : `<button type="button" class="btn btn-secondary btn-sm" data-action="handoff" data-id="${esc(d.id)}" ${busy ? "disabled" : ""}>${busy ? "Moving…" : "Move playback here"}</button>`}
                          </div>`;
                        })
                        .join("")}</div>`
                    : `<p class="queue-empty">No Spotify Connect devices are available. Open Spotify on a phone or speaker, then refresh.</p>`
            }
          </section>
        </div>
      </div>
    </section>
  </div>`;
}

// ------------------------------------------------------------- small modals

export function renderCreatePlaylistModal(app: App): string {
  if (!app.createPlaylistOpen) return "";
  return `<div class="modal-layer">
    <div class="modal-scrim" data-action="close:create-playlist"></div>
    <section class="modal small-modal" role="dialog" aria-modal="true" aria-label="Create playlist">
      <header class="modal-head"><div><span class="detail-kind">New playlist</span><h2>Start a collection</h2></div>${iconButton("x", "Close", { "data-action": "close:create-playlist" })}</header>
      <form id="create-playlist-form" data-form="create-playlist" class="form-grid" novalidate>
        <label class="form-field"><span>Name</span><input id="cp-name" type="text" maxlength="100" placeholder="Late night, early train" autocomplete="off" required /></label>
        <label class="form-field"><span>Description <em>optional</em></span><textarea id="cp-desc" rows="3" maxlength="300" placeholder="What is this playlist for?"></textarea></label>
        <label class="check-row"><input id="cp-public" type="checkbox" /><span><strong>Public</strong><small>Anyone with the link can see it on Spotify.</small></span></label>
        ${app.createPlaylistForTrack ? `<p class="form-hint">${icon("info", "", 14)} This song will be added as soon as the playlist is created.</p>` : ""}
        ${app.createPlaylistError ? `<p class="form-error" role="alert">${esc(app.createPlaylistError)}</p>` : ""}
        <div class="form-actions form-actions-end"><button type="button" class="btn btn-ghost" data-action="close:create-playlist">Cancel</button><button type="submit" class="btn btn-primary" ${app.createPlaylistBusy ? "disabled" : ""}>${app.createPlaylistBusy ? "Creating…" : "Create playlist"}</button></div>
      </form>
    </section>
  </div>`;
}

export function renderAddToPlaylistModal(app: App): string {
  if (!app.addToPlaylistTrack) return "";
  const track = app.addToPlaylistTrack;
  const owned = (app.library?.playlists ?? app.home?.playlists ?? []).filter((p) => p.owned);
  return `<div class="modal-layer">
    <div class="modal-scrim" data-action="close:add-playlist"></div>
    <section class="modal small-modal" role="dialog" aria-modal="true" aria-label="Add to playlist">
      <header class="modal-head"><div><span class="detail-kind">Add to playlist</span><h2>${esc(track.title)}</h2></div>${iconButton("x", "Close", { "data-action": "close:add-playlist" })}</header>
      <div class="choose-list">
        ${
          app.libraryState.loading && !app.library
            ? `<p class="queue-empty">Loading your playlists…</p>`
            : owned.length
              ? owned.map((p) => `<button type="button" class="choose-row" data-action="playlist:add-existing" data-playlist="${esc(p.id)}" data-uri="${esc(track.uri)}" ${app.addToPlaylistBusy === p.id ? "disabled" : ""}>${cover(p.cover_url, p.name, "cover-42")}<span class="choose-meta"><strong>${esc(p.name)}</strong><small>${p.track_count} ${p.track_count === 1 ? "song" : "songs"}</small></span>${icon(app.addToPlaylistBusy === p.id ? "refresh" : "plus", "", 18)}</button>`).join("")
              : `<p class="queue-empty">You do not own any playlists yet. Create one to add this song.</p>`
        }
      </div>
      <button type="button" class="btn btn-secondary choose-new" data-action="playlist:new-for-track">${icon("plus", "", 16)} New playlist with this song</button>
    </section>
  </div>`;
}

export function renderAddTracksModal(app: App): string {
  if (!app.addTracksPlaylistId) return "";
  const detail = app.playlistDetails[app.addTracksPlaylistId];
  const playlistName = detail?.playlist.name ?? "playlist";
  const filter = app.addTrackFilter.trim().toLowerCase();
  const existing = new Set((detail?.tracks ?? []).map((t) => t.uri));
  const candidates = app.candidateTracks().filter(
    (t) =>
      !filter ||
      t.title.toLowerCase().includes(filter) ||
      artistLine(t).toLowerCase().includes(filter) ||
      t.album.name.toLowerCase().includes(filter),
  );
  return `<div class="modal-layer">
    <div class="modal-scrim" data-action="close:add-tracks"></div>
    <section class="modal add-tracks-modal" role="dialog" aria-modal="true" aria-label="Add tracks">
      <header class="modal-head"><div><span class="detail-kind">Add tracks</span><h2>${esc(playlistName)}</h2></div>${iconButton("x", "Close", { "data-action": "close:add-tracks" })}</header>
      <div class="add-tracks-search">${icon("search", "", 17)}<input id="add-tracks-filter" data-input="add-tracks-filter" type="search" placeholder="Filter your library" value="${esc(app.addTrackFilter)}" autocomplete="off" aria-label="Filter tracks" /></div>
      <div class="choose-list add-tracks-list">
        ${
          candidates.length
            ? candidates
                .map((t) => {
                  const added = existing.has(t.uri);
                  return `<div class="choose-row is-static">${cover(t.cover_url, t.title, "cover-42")}<span class="choose-meta"><strong>${esc(t.title)}</strong><small>${esc(artistLine(t))} / ${esc(t.album.name)}</small></span><button type="button" class="btn btn-secondary btn-sm" data-action="playlist:add-track" data-playlist="${esc(app.addTracksPlaylistId ?? "")}" data-uri="${esc(t.uri)}" ${added || app.addTrackBusyUri === t.uri ? "disabled" : ""}>${added ? "Added" : app.addTrackBusyUri === t.uri ? "Adding…" : "Add"}</button></div>`;
                })
                .join("")
            : `<p class="queue-empty">No songs match that filter.</p>`
        }
      </div>
      <p class="form-hint">${icon("info", "", 14)} Suggestions come from your liked songs, recent plays and top tracks.</p>
    </section>
  </div>`;
}

export function renderConfirmModal(app: App): string {
  const c = app.confirmState;
  if (!c) return "";
  return `<div class="modal-layer modal-layer-top">
    <div class="modal-scrim" data-action="confirm:cancel"></div>
    <section class="modal small-modal confirm-modal" role="alertdialog" aria-modal="true" aria-label="${esc(c.title)}">
      <div class="confirm-icon">${icon(c.danger === false ? "info" : "alert", "", 24)}</div>
      <h2>${esc(c.title)}</h2>
      <p>${esc(c.message)}</p>
      <div class="form-actions form-actions-end"><button type="button" class="btn btn-ghost" data-action="confirm:cancel">${esc(c.cancelLabel ?? "Keep it")}</button><button type="button" class="btn ${c.danger === false ? "btn-primary" : "btn-danger"}" data-action="confirm:accept">${esc(c.confirmLabel)}</button></div>
    </section>
  </div>`;
}

export function renderToasts(app: App): string {
  return app.toasts
    .map((t) => {
      const iconName = t.level === "success" ? "check" : t.level === "error" ? "alert" : t.level === "warn" ? "info" : "info";
      return `<div class="toast toast-${t.level}" role="${t.level === "error" ? "alert" : "status"}">
        <span class="toast-icon">${icon(iconName, "", 17)}</span>
        <span class="toast-msg">${esc(t.message)}</span>
        ${t.actionLabel ? `<button type="button" class="toast-action" data-action="toast:action" data-toast-id="${esc(t.id)}">${esc(t.actionLabel)}</button>` : ""}
        <button type="button" class="icon-btn toast-x" data-action="toast:dismiss" data-toast-id="${esc(t.id)}" aria-label="Dismiss notification">${icon("x", "", 15)}</button>
      </div>`;
    })
    .join("");
}

export function timeLabel(seconds: number): string {
  return fmtCountdown(seconds);
}

export { fmtDuration };
