import type { BridgeErrorShape, PositionAnchor, Track } from "./types";
import { icon } from "./icons";

export function esc(value: unknown): string {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#039;");
}

export function fmtTime(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "0:00";
  const total = Math.floor(ms / 1000);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function fmtDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "";
  const total = Math.round(ms / 60000);
  if (total < 60) return `${total} min`;
  const h = Math.floor(total / 60);
  const m = total % 60;
  return m ? `${h} hr ${m} min` : `${h} hr`;
}

export function fmtDate(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const sameDay = d.toDateString() === now.toDateString();
  if (sameDay) {
    return `Today, ${d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}`;
  }
  return d.toLocaleDateString([], { month: "short", day: "numeric" });
}

export function fmtCountdown(seconds: number): string {
  const s = Math.max(0, Math.ceil(seconds));
  const m = Math.floor(s / 60);
  return `${m}:${String(s % 60).padStart(2, "0")}`;
}

export function greeting(): string {
  const h = new Date().getHours();
  if (h < 12) return "Good morning.";
  if (h < 18) return "Good afternoon.";
  return "Good evening.";
}

export function yearOf(releaseDate: string): string {
  return (releaseDate || "").slice(0, 4);
}

export function artistLine(track: { artists: { name: string }[] }): string {
  return track.artists.map((a) => a.name).join(", ");
}

export function trackSubtitle(track: Track): string {
  return `${artistLine(track)} · ${track.album.name}`;
}

export function cssEscape(value: string): string {
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") return CSS.escape(value);
  return value.replace(/["\\]/g, "\\$&");
}

export function cover(url: string | null | undefined, title: string, cls = "", opts: { eager?: boolean } = {}): string {
  const monogram = esc((title || "?").trim().slice(0, 1).toUpperCase());
  const loading = opts.eager ? "eager" : "lazy";
  const img = url
    ? `<img class="cover-img" src="${esc(url)}" alt="" loading="${loading}" draggable="false" />`
    : "";
  return `<span class="cover ${cls}" data-cover><span class="cover-mono" aria-hidden="true">${monogram}</span>${img}</span>`;
}

/**
 * Keep the large stage sleeve DOM stable for the current track. Re-rendering
 * unrelated UI (heart, visualiser mode, queue) must not replace the loaded
 * cover image, otherwise the big sleeve flashes/changes artwork. Only rebuild
 * the sleeve when the track changes (or there was no sleeve yet), and fill in
 * a missing image without swapping an image that is already on screen.
 */
export function syncSleeveArt(
  host: HTMLElement,
  track: Track | null,
  idleHtml: string,
  build: (track: Track) => string,
  update?: (root: HTMLElement, track: Track) => void,
): void {
  const key = track ? track.uri : "__idle__";
  if (host.dataset.sleeveKey !== key || !host.firstElementChild) {
    host.dataset.sleeveKey = key;
    host.dataset.sleeveUrl = track?.cover_url ?? "";
    host.innerHTML = track ? build(track) : idleHtml;
    return;
  }
  if (!track) return;
  update?.(host, track);
  const coverEl = host.querySelector<HTMLElement>("[data-cover]");
  if (!coverEl) return;
  const url = track.cover_url ?? "";
  if (!url || url === host.dataset.sleeveUrl) return;
  host.dataset.sleeveUrl = url;
  // A sleeve image is already showing for this track (possibly the cover art
  // the user expects): never swap its src while interacting with the UI. Only
  // add artwork when the snapshot first arrived without any image.
  if (coverEl.querySelector("img.cover-img")) return;
  const img = document.createElement("img");
  img.className = "cover-img";
  img.src = url;
  img.alt = "";
  img.draggable = false;
  img.loading = "eager";
  coverEl.classList.remove("is-missing");
  coverEl.appendChild(img);
}

/** Index of the last synced lyric line at or before `positionMs`, or -1. */
export function activeLyricIndex(lines: { time_ms: number }[], positionMs: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].time_ms <= positionMs) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

export function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

// Position interpolation (same maths as harmonia-core::estimate_position_ms).
export function estimatePosition(anchor: PositionAnchor, nowMs: number, durationMs?: number | null): number {
  const elapsed = Math.max(0, nowMs - anchor.timestamp_ms);
  const speed = Number.isFinite(anchor.speed) ? clamp(anchor.speed, 0, 4) : 0;
  let value = Math.round(anchor.position_ms + elapsed * speed);
  if (!Number.isFinite(value) || value < 0) value = 0;
  if (durationMs != null && durationMs > 0) value = Math.min(value, durationMs);
  return value;
}

export function normalizeError(error: unknown): BridgeErrorShape {
  if (error && typeof error === "object") {
    const e = error as Partial<BridgeErrorShape> & { message?: unknown };
    if (typeof e.code === "string" && typeof e.message === "string") {
      return { code: e.code, message: e.message };
    }
    if (typeof e.message === "string") {
      return { code: "internal_error", message: e.message };
    }
  }
  if (typeof error === "string") return { code: "internal_error", message: error };
  return { code: "internal_error", message: "Something went wrong. Try again." };
}

export function errorMessage(error: unknown): string {
  return normalizeError(error).message;
}

export function debounce<A extends unknown[]>(fn: (...args: A) => void, wait: number): (...args: A) => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (...args: A) => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => fn(...args), wait);
  };
}

export function uid(prefix = "id"): string {
  return `${prefix}-${Math.random().toString(36).slice(2, 10)}`;
}

export function normalizeBackendUrl(value: string): string {
  let v = value.trim();
  if (!v) return "";
  if (!/^https?:\/\//i.test(v)) v = `https://${v}`;
  return v.replace(/\/+$/, "");
}

export function iconButton(
  name: string,
  label: string,
  attrs: Record<string, string | number | boolean | undefined> = {},
  cls = "",
  size = 20,
): string {
  const parts = [`class="icon-btn ${cls}"`, `type="button"`, `aria-label="${esc(label)}"`, `title="${esc(label)}"`];
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === false) continue;
    parts.push(`${k}="${esc(v === true ? "true" : v)}"`);
  }
  return `<button ${parts.join(" ")}>${icon(name, "", size)}</button>`;
}

export function platformIcon(platform: string): string {
  switch (platform) {
    case "ios":
    case "android":
      return "phone";
    case "web":
      return "monitor";
    case "macos":
    case "linux":
    case "windows":
    default:
      return "monitor";
  }
}

export function deviceTypeIcon(type: string | null): string {
  const t = (type || "").toLowerCase();
  if (t.includes("phone") || t.includes("smartphone")) return "phone";
  if (t.includes("speaker")) return "speaker";
  if (t.includes("tablet")) return "tablet";
  return "monitor";
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

export function trackRow(
  track: Track,
  opts: {
    index?: number;
    contextUri?: string | null;
    showAlbum?: boolean;
    showCover?: boolean;
    saved?: boolean;
    active?: boolean;
    playing?: boolean;
    ordinal?: string;
    playlistId?: string | null;
    canRemove?: boolean;
    canMove?: boolean;
    rowIndex?: number;
    isFirst?: boolean;
    isLast?: boolean;
  } = {},
): string {
  const { index, showAlbum = true, showCover = true, saved = false, active = false, playing = false } = opts;
  const sub = artistLine(track);
  const albumSub = showAlbum ? ` <span class="row-sep">/</span> <button class="link-subtle" data-action="open:album" data-id="${esc(track.album.id)}">${esc(track.album.name)}</button>` : "";
  const num = opts.ordinal ?? (index != null ? String(index + 1) : "");
  return `<div class="track-row ${active ? "is-active" : ""}" data-uri="${esc(track.uri)}" role="row">
    <div class="tr-index">
      <span class="tr-num">${playing ? `<span class="eq" aria-label="Playing"><i></i><i></i><i></i></span>` : esc(num)}</span>
      <button type="button" class="tr-play icon-btn" data-action="play:track" data-uri="${esc(track.uri)}" aria-label="Play ${esc(track.title)}">${icon("play", "", 18)}</button>
    </div>
    ${showCover ? `<button type="button" class="tr-cover" data-action="open:album" data-id="${esc(track.album.id)}" aria-label="Open album ${esc(track.album.name)}">${cover(track.cover_url, track.title)}</button>` : ""}
    <div class="tr-main">
      <button type="button" class="tr-title" data-action="play:track" data-uri="${esc(track.uri)}" title="${esc(track.title)}">${esc(track.title)}${track.explicit ? `<span class="explicit" title="Explicit">E</span>` : ""}</button>
      <div class="tr-artist"><button type="button" class="link-subtle" data-action="open:artist" data-id="${esc(track.artists[0]?.id ?? "")}">${esc(sub)}</button>${albumSub}</div>
    </div>
    <div class="tr-actions">
      <button type="button" class="icon-btn tr-heart ${saved ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(track.uri)}" aria-label="${saved ? "Remove from Liked songs" : "Save to Liked songs"}" aria-pressed="${saved}">${icon(saved ? "heartFilled" : "heart", "", 18)}</button>
      <button type="button" class="icon-btn tr-more" data-action="menu:track" data-uri="${esc(track.uri)}" data-playlist="${esc(opts.playlistId ?? "")}" data-row-index="${opts.rowIndex ?? -1}" aria-label="More options for ${esc(track.title)}">${icon("more", "", 18)}</button>
    </div>
  </div>`;
}
