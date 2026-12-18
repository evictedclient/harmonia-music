// App shell regions: rail, top bar, transport dock, resonance stage panel.

import type { App } from "../app";
import type { Track } from "../types";
import { brandMark, icon } from "../icons";
import {
  artistLine,
  cover,
  esc,
  estimatePosition,
  fmtTime,
  iconButton,
  platformIcon,
  syncSleeveArt,
} from "../utils";
import { VISUALIZER_MODES, VISUALIZER_PALETTES } from "../visualizer";
import { updateLyricsUi } from "./lyrics";

export function renderRail(app: App): string {
  const collapsed = app.settings.appearance.rail_collapsed;
  const page = app.page;
  const playlists = app.library?.playlists ?? app.home?.playlists ?? [];
  const isActive = (name: string, id?: string) => {
    if (id) return page.name === name && "id" in page && page.id === id;
    return page.name === name;
  };
  const navItem = (name: string, label: string, action: string, iconName: string, extra = "") => `
    <button type="button" class="rail-item ${extra} ${isActive(name) ? "is-active" : ""}" data-action="${action}" title="${esc(label)}" ${extra ? 'aria-label="Search"' : ""}>
      ${icon(iconName, "", 20)}<span class="rail-label">${esc(label)}</span>
      ${action === "nav:search" ? '<kbd class="rail-kbd">/</kbd>' : ""}
    </button>`;

  const playlistItems = playlists
    .map((p) => {
      const active = page.name === "playlist" && page.id === p.id;
      return `<button type="button" class="rail-playlist ${active ? "is-active" : ""}" data-action="open:playlist" data-id="${esc(p.id)}" title="${esc(p.name)}">
        ${cover(p.cover_url, p.name, "cover-32")}<span class="rp-name">${esc(p.name)}</span>
      </button>`;
    })
    .join("");
  const playlistSkeleton = app.libraryState.loading
    ? `<div class="rail-skeleton"><i></i><i></i><i></i><i></i></div>`
    : "";

  return `
    <div class="rail-top">
      <button type="button" class="brand" data-action="nav:home" aria-label="Harmonia home">
        ${brandMark(32)}<span class="brand-name">Harmonia</span>
      </button>
      <button type="button" class="icon-btn rail-collapse" data-action="toggle:rail" aria-label="${collapsed ? "Expand sidebar" : "Collapse sidebar"}" title="${collapsed ? "Expand sidebar" : "Collapse sidebar"}">
        ${icon(collapsed ? "chevronRight" : "chevronLeft", "", 18)}
      </button>
    </div>
    <nav class="rail-nav" aria-label="Main">
      ${navItem("home", "Home", "nav:home", "home")}
      ${navItem("search", "Search", "nav:search", "search", "is-search")}
      ${navItem("library", "Library", "nav:library", "library")}
      <button type="button" class="rail-item ${page.name === "liked" ? "is-active" : ""}" data-action="nav:liked" title="Liked songs">
        ${icon("heart", "", 20)}<span class="rail-label">Liked songs</span>
      </button>
      <button type="button" class="rail-item" data-action="nav:devices" title="Devices">
        ${icon("devices", "", 20)}<span class="rail-label">Devices</span>
        <span class="rail-online-dot ${app.online ? "is-on" : ""}" aria-hidden="true"></span>
      </button>
    </nav>
    <div class="rail-library">
      <div class="rail-section-head">
        <span>Your playlists</span>
        ${iconButton("plus", "Create playlist", { "data-action": "playlist:create" }, "rail-add")}
      </div>
      <div class="rail-playlists">${playlistItems || (app.libraryState.loading ? "" : `<p class="rail-empty">Playlists you create or follow will live here.</p>`)}${playlistSkeleton}</div>
    </div>
    <div class="rail-foot">
      <button type="button" class="sync-chip sync-toggle ${app.syncEnabled ? "is-on" : "is-off"}" data-action="sync:toggle" aria-pressed="${app.syncEnabled}" title="${app.syncEnabled ? "Devices are synced. Click to unsync them." : "Devices are unsynced. Click to sync them."}">
        ${icon(app.syncEnabled ? "cast" : "wifiOff", "", 16)}
        <span class="sync-label">${app.syncEnabled ? "Synced" : "Unsynced"}</span>
      </button>
      <span class="rail-online ${app.online ? "is-on" : "is-off"}"><i class="online-dot ${app.online ? "is-on" : ""}"></i>${app.online ? "Online" : "Offline"}</span>
      <div class="rail-account">
        <span class="avatar" aria-hidden="true">${esc((app.auth.account?.display_name ?? "H").slice(0, 1).toUpperCase())}</span>
        <span class="ra-text"><strong>${esc(app.auth.account?.display_name ?? app.localDeviceName)}</strong><small>${app.localDeviceName}</small></span>
      </div>
    </div>`;
}

export function renderTopbarRight(app: App): string {
  const page = app.page;
  const devices = app.devices.length ? app.devices : app.auth.device ? [app.auth.device] : [];
  const selectedDevice = app.effectivePlaybackDeviceId();
  const devicePicker =
    app.syncEnabled && devices.length
      ? `<label class="sync-device-pick" title="Device that plays the synced session"><span class="sr-only">Playback device</span><select data-select="playback-device" aria-label="Playback device" ${app.syncBusy ? "disabled" : ""}>${devices
          .map(
            (d) =>
              `<option value="${esc(d.id)}" ${d.id === selectedDevice ? "selected" : ""}>${esc(d.name)}${d.id === app.localDeviceId ? " (this PC)" : ""}${d.online ? "" : " · offline"}</option>`,
          )
          .join("")}</select></label>`
      : "";
  return `
    ${devicePicker}
    <button type="button" class="top-chip sync-chip sync-toggle ${app.syncEnabled ? "is-on" : "is-off"}" data-action="sync:toggle" aria-pressed="${app.syncEnabled}" title="${app.syncEnabled ? "Devices are synced. Click to unsync them." : "Devices are unsynced. Click to sync them."}">
      ${icon(app.syncEnabled ? "cast" : "wifiOff", "", 16)}<span class="chip-text">${app.syncEnabled ? "Synced" : "Unsynced"}</span>
    </button>
    <span class="top-chip online-chip ${app.online ? "is-on" : "is-off"}" title="${app.online ? "Connected to your Harmonia backend" : "Offline from your backend"}">
      ${icon(app.online ? "wifi" : "wifiOff", "", 16)}<span class="chip-text">${app.online ? "Online" : "Offline"}</span>
    </span>
    <button type="button" class="top-chip stage-chip ${app.stageVisible ? "is-active" : ""}" data-action="toggle:stage" aria-pressed="${app.stageVisible}" title="Toggle the Resonance stage">
      ${icon("visualizer", "", 17)}<span class="chip-text">Stage</span>
    </button>
    <button type="button" class="account-btn" data-action="account:menu" aria-label="Account menu" aria-haspopup="menu" aria-expanded="${app.accountMenuOpen}">
      <span class="avatar">${esc((app.auth.account?.display_name ?? "H").slice(0, 1).toUpperCase())}</span>
      ${icon("chevronDown", "", 15)}
    </button>
    <span class="sr-only" data-topbar-page="${esc(page.name)}"></span>`;
}

export function renderDock(app: App): string {
  const pb = app.playback;
  const track = pb?.track ?? null;
  const playing = pb?.status === "playing";
  const now = app.now();
  const pos = pb ? estimatePosition(pb.position, now, track?.duration_ms) : 0;
  const dur = track?.duration_ms ?? 0;
  const pct = dur > 0 ? Math.max(0, Math.min(100, (pos / dur) * 100)) : 0;
  const vol = pb?.volume ?? 0;
  const saved = track ? app.isSaved(track.uri) : false;
  const repeat = pb?.repeat ?? "off";
  const repeatLabel = repeat === "off" ? "Repeat off" : repeat === "context" ? "Repeat playlist" : "Repeat track";
  const ownerRemote = Boolean(pb && app.localDeviceId && pb.owner_device_id && pb.owner_device_id !== app.localDeviceId);
  const ownerLabel = app.localDeviceId && pb?.owner_device_id === app.localDeviceId ? app.localDeviceName : (pb?.owner_device_name ?? "No player");
  const controlsDisabled = !track;

  return `
    <div class="dock-progress-mobile" aria-hidden="true"><span data-el="mini-progress" style="width:${pct.toFixed(2)}%"></span></div>
    <div class="dock-track">
      ${
        track
          ? `<button type="button" class="dock-cover" data-action="open:album" data-id="${esc(track.album.id)}" aria-label="Open album ${esc(track.album.name)}">${cover(track.cover_url, track.title, "cover-52")}</button>
             <div class="dock-meta">
               <button type="button" class="dock-title" data-action="open:album" data-id="${esc(track.album.id)}" title="${esc(track.title)}">${esc(track.title)}${playing ? '<span class="eq dock-eq" aria-hidden="true"><i></i><i></i><i></i></span>' : ""}</button>
               <button type="button" class="dock-artist" data-action="open:artist" data-id="${esc(track.artists[0]?.id ?? "")}" title="${esc(artistLine(track))}">${esc(artistLine(track))}</button>
             </div>
             <button type="button" class="icon-btn dock-heart ${saved ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(track.uri)}" aria-label="${saved ? "Remove from Liked songs" : "Save to Liked songs"}" aria-pressed="${saved}">${icon(saved ? "heartFilled" : "heart", "", 19)}</button>`
          : `<div class="dock-idle-mark">${icon("waveform", "", 22)}</div><div class="dock-meta"><span class="dock-title is-idle">Nothing is playing yet.</span><span class="dock-artist">Choose something from your library.</span></div>`
      }
    </div>
    <div class="dock-center">
      <div class="transport">
        <button type="button" class="icon-btn t-btn ${pb?.shuffle ? "is-active" : ""}" data-action="player:shuffle" ${controlsDisabled ? "disabled" : ""} aria-label="Shuffle" aria-pressed="${Boolean(pb?.shuffle)}" title="Shuffle (S)">${icon("shuffle", "", 19)}</button>
        <button type="button" class="icon-btn t-btn" data-action="player:prev" ${controlsDisabled ? "disabled" : ""} aria-label="Previous track" title="Previous">${icon("prev", "", 22)}</button>
        <button type="button" class="play-btn" data-action="play:pause" aria-label="${playing ? "Pause" : "Play"}" title="${playing ? "Pause (Space)" : "Play (Space)"}">${icon(playing ? "pause" : "play", "", 24)}</button>
        <button type="button" class="icon-btn t-btn" data-action="player:next" ${controlsDisabled ? "disabled" : ""} aria-label="Next track" title="Next">${icon("next", "", 22)}</button>
        <button type="button" class="icon-btn t-btn ${repeat !== "off" ? "is-active" : ""}" data-action="player:repeat" ${controlsDisabled ? "disabled" : ""} aria-label="${repeatLabel}" title="${repeatLabel} (R)">${icon(repeat === "track" ? "repeatOne" : "repeat", "", 19)}</button>
      </div>
      <div class="progress-row">
        <span class="time" data-el="elapsed">${fmtTime(pos)}</span>
        <input class="range seek-range" data-slider="seek" type="range" min="0" max="${Math.max(1, dur)}" step="250" value="${Math.max(0, Math.min(pos, Math.max(1, dur)))}" style="--fill:${pct.toFixed(2)}%" aria-label="Seek" aria-valuetext="${fmtTime(pos)} of ${fmtTime(dur)}" ${controlsDisabled ? "disabled" : ""} />
        <span class="time" data-el="duration">${fmtTime(dur)}</span>
      </div>
    </div>
    <div class="dock-right">
      <button type="button" class="icon-btn dock-viz ${app.stageVisible ? "is-active" : ""}" data-action="toggle:stage" aria-label="Toggle visualiser" aria-pressed="${app.stageVisible}" title="Stage (V)">${icon("visualizer", "", 20)}</button>
      <button type="button" class="icon-btn dock-lyrics ${app.lyricsOpen ? "is-active" : ""}" data-action="toggle:lyrics" aria-label="${app.lyricsOpen ? "Hide lyrics" : "Show lyrics"}" aria-pressed="${app.lyricsOpen}" title="${app.lyricsOpen ? "Hide lyrics (L)" : "Lyrics (L)"}">${icon("lyrics", "", 20)}</button>
      <button type="button" class="icon-btn" data-action="player:queue" aria-label="Open queue" title="Queue (Q)">${icon("queue", "", 20)}</button>
      <div class="dock-volume">
        <button type="button" class="icon-btn" data-action="player:mute" aria-label="${vol === 0 ? "Unmute" : "Mute"}" title="Mute (M)">${icon(vol === 0 ? "volumeMute" : "volume", "", 20)}</button>
        <input class="range volume-range" data-slider="volume" type="range" min="0" max="100" step="1" value="${vol}" style="--fill:${vol}%" aria-label="Volume" aria-valuetext="${vol} percent" ${pb?.volume == null ? "disabled" : ""} />
      </div>
      <button type="button" class="dock-owner ${ownerRemote ? "is-remote" : ""}" data-action="nav:devices" title="Playback device">
        ${icon(ownerRemote ? "cast" : "monitor", "", 16)}<span data-el="owner-label">${esc(ownerLabel)}</span>
      </button>
      <button type="button" class="icon-btn dock-expand" data-action="player:expand" aria-label="Open full player" title="Open full player">${icon("expand", "", 19)}</button>
    </div>`;
}

export function updateStage(app: App): void {
  const info = document.getElementById("stage-info");
  if (!info) return;
  const art = document.getElementById("stage-art");
  const badge = document.getElementById("stage-badge");
  const controls = document.getElementById("stage-controls");
  const queue = document.getElementById("stage-queue");
  const cfg = app.settings.visualizer;
  const pb = app.playback;
  const track = pb?.track ?? null;
  const live = app.engine.isLive();
  const playing = pb?.status === "playing";
  const saved = track ? app.isSaved(track.uri) : false;
  const now = app.now();
  const pos = pb ? estimatePosition(pb.position, now, track?.duration_ms) : 0;
  const dur = track?.duration_ms ?? 0;
  const pct = dur > 0 ? Math.min(100, (pos / dur) * 100) : 0;
  const remote = Boolean(pb && app.localDeviceId && pb.owner_device_id && pb.owner_device_id !== app.localDeviceId);

  if (art) {
    const buildStageSleeve = (t: Track) =>
      `<button type="button" class="stage-sleeve" data-action="open:album" data-id="${esc(t.album.id)}" aria-label="Open album ${esc(t.album.name)}">${cover(t.cover_url, t.title, "cover-art", { eager: true })}</button><div class="stage-sleeve-glow" aria-hidden="true"></div>`;
    syncSleeveArt(art, track, `<div class="stage-idle-glyph" aria-hidden="true">${brandMark(88)}</div>`, buildStageSleeve, (root, t) => {
      const sleeve = root.querySelector<HTMLButtonElement>(".stage-sleeve");
      if (sleeve) {
        sleeve.dataset.id = t.album.id;
        sleeve.setAttribute("aria-label", `Open album ${t.album.name}`);
      }
    });
  }
  if (badge) {
    const note =
      app.audio.active && !app.audio.capturing && app.audio.message
        ? `<span class="visual-note" title="${esc(app.audio.message)}">${icon("info", "", 13)} Visuals paused</span>`
        : "";
    badge.innerHTML = `<span class="source-badge ${live ? "is-live" : ""}" data-el="source-badge"><i></i>${live ? "Live from the song" : "Ambient"}</span>${note}`;
  }
  if (info) {
    if (track) {
      info.innerHTML = `
        <div class="stage-context">${pb?.context?.title ? `Playing from <button type="button" class="link-subtle" data-action="open:context" data-uri="${esc(pb.context.uri)}" data-kind="${esc(pb.context.kind)}">${esc(pb.context.title)}</button>` : remote ? `Playing on ${esc(pb?.owner_device_name ?? "another device")}` : app.syncEnabled ? "On this PC" : "Unsynced · On this PC"}</div>
        <div class="stage-title-row">
          <h1 class="stage-title" title="${esc(track.title)}">${esc(track.title)}</h1>
          <button type="button" class="icon-btn stage-heart ${saved ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(track.uri)}" aria-label="${saved ? "Remove from Liked songs" : "Save to Liked songs"}" aria-pressed="${saved}">${icon(saved ? "heartFilled" : "heart", "", 21)}</button>
        </div>
        <div class="stage-artists">${track.artists
          .map((a) => `<button type="button" class="link-subtle" data-action="open:artist" data-id="${esc(a.id)}">${esc(a.name)}</button>`)
          .join('<span class="slash">/</span>')}<span class="slash">/</span><button type="button" class="link-subtle" data-action="open:album" data-id="${esc(track.album.id)}">${esc(track.album.name)}</button></div>
        <div class="stage-progress">
          <input class="range seek-range" data-slider="seek" type="range" min="0" max="${Math.max(1, dur)}" step="250" value="${Math.max(0, Math.min(pos, Math.max(1, dur)))}" style="--fill:${pct.toFixed(2)}%" aria-label="Seek" aria-valuetext="${fmtTime(pos)} of ${fmtTime(dur)}" />
          <div class="stage-time-row"><span data-el="elapsed">${fmtTime(pos)}</span><span>${fmtTime(dur)}</span></div>
        </div>`;
    } else {
      info.innerHTML = `<div class="stage-context">${app.syncEnabled ? "On this PC" : "Unsynced · On this PC"}</div><h1 class="stage-title is-idle">Nothing is playing yet.</h1><p class="stage-empty-copy">${app.syncEnabled ? "Choose something from your library, or play from your phone." : "Devices are unsynced. Play something here, or sync devices to share one session."}</p>`;
    }
  }
  if (controls) {
    controls.innerHTML = `
      <div class="viz-row">
        <span class="viz-label">Mode</span>
        <div class="segmented" role="group" aria-label="Visualiser mode">
          ${VISUALIZER_MODES.map((m) => `<button type="button" class="seg-btn ${cfg.mode === m.id ? "is-active" : ""}" data-action="visualizer:mode" data-mode="${m.id}" aria-pressed="${cfg.mode === m.id}" title="${esc(m.hint)}">${esc(m.label)}</button>`).join("")}
        </div>
      </div>
      <div class="viz-row">
        <span class="viz-label">Palette</span>
        <div class="palette-row" role="group" aria-label="Visualiser palette">
          ${VISUALIZER_PALETTES.map((p) => `<button type="button" class="palette-dot ${cfg.palette === p.id ? "is-active" : ""}" data-action="visualizer:palette" data-palette="${p.id}" aria-label="${esc(p.label)} palette" aria-pressed="${cfg.palette === p.id}" title="${esc(p.label)}" style="--p1:${p.colors[0]};--p2:${p.colors[1]};--p3:${p.colors[2]}"><i></i></button>`).join("")}
          <span class="palette-name">${esc(VISUALIZER_PALETTES.find((p) => p.id === cfg.palette)?.label ?? "Lantern")}</span>
          <button type="button" class="mirror-toggle ${cfg.mirror ? "is-on" : ""}" data-action="visualizer:mirror" aria-pressed="${cfg.mirror}" title="Mirror the visual field">Mirror</button>
        </div>
      </div>`;
  }
  void playing;
  if (cfg) void cfg;
  if (queue) {
    const up = pb?.queue.upcoming ?? [];
    queue.innerHTML = `
      <div class="stage-queue-head"><span>Up next</span><button type="button" class="link-subtle" data-action="player:queue">Open queue</button></div>
      ${
        up.length
          ? up
              .slice(0, 3)
              .map(
                (entry) => `<div class="stage-q-row">
                  <button type="button" class="stage-q-cover" data-action="play:track" data-uri="${esc(entry.track.uri)}" aria-label="Play ${esc(entry.track.title)}">${cover(entry.track.cover_url, entry.track.title, "cover-36")}</button>
                  <div class="stage-q-meta"><button type="button" class="stage-q-title" data-action="play:track" data-uri="${esc(entry.track.uri)}">${esc(entry.track.title)}</button><span>${esc(entry.track.artists.map((a) => a.name).join(", "))}</span></div>
                  <button type="button" class="icon-btn" data-action="play:track" data-uri="${esc(entry.track.uri)}" aria-label="Play ${esc(entry.track.title)}">${icon("play", "", 15)}</button>
                </div>`,
              )
              .join("")
          : `<p class="stage-q-empty">The queue is empty. Add a track and it will play next.</p>`
      }`;
  }
  // Lyrics replace the visualiser controls and Up next in the stage sidebar so
  // the card has room to breathe without pushing the stage into a scrollbar.
  if (controls) controls.hidden = app.lyricsOpen;
  if (queue) queue.hidden = app.lyricsOpen;
  updateLyricsUi(app);
}

export function syncChip(online: boolean): string {
  return `${icon(online ? "wifi" : "wifiOff", "", 16)}<span class="chip-text">${online ? "Online" : "Offline"}</span>`;
}

export { platformIcon };
