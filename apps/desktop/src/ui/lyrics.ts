// Lyrics card for the Resonance stage sidebar and the full-window stage
// overlay. The DOM is keyed by track + state so unrelated UI re-renders (heart
// button, visualiser controls, queue updates) never reset the scroll position
// or the highlighted line.

import type { App } from "../app";
import { icon } from "../icons";
import { activeLyricIndex, esc } from "../utils";

export type LyricsVariant = "stage" | "overlay";

function renderKey(app: App): string {
  const track = app.playback?.track ?? null;
  const result = app.lyricsResult;
  return [
    track?.uri ?? "",
    track?.title ?? "",
    app.lyricsLoading ? "loading" : "",
    app.lyricsError ?? "",
    result
      ? `${result.status}:${result.synced_lines.length}:${result.plain_lyrics?.length ?? 0}:${result.matched_track ?? ""}`
      : "",
  ].join("|");
}

function emptyState(iconName: string, title: string, copy: string, extra = "", cls = ""): string {
  return `<div class="lyrics-empty ${cls}">${icon(iconName, "", 26)}<strong>${esc(title)}</strong><p>${esc(copy)}</p>${extra}</div>`;
}

function lyricsBody(app: App): string {
  const track = app.playback?.track ?? null;
  if (!track) {
    return emptyState("lyrics", "Nothing is playing yet.", "Play a song and its lyrics will appear here.");
  }
  if (app.lyricsLoading) {
    return `<div class="lyrics-loading" role="status" aria-live="polite">
      <div class="lyrics-skeleton" aria-hidden="true"><i></i><i></i><i></i><i></i><i></i></div>
      <span>Finding lyrics for “${esc(track.title)}”…</span>
    </div>`;
  }
  if (app.lyricsError) {
    return emptyState(
      "alert",
      "Lyrics are not available right now.",
      app.lyricsError,
      `<button type="button" class="btn btn-secondary btn-sm" data-action="lyrics:retry">${icon("refresh", "", 14)} Try again</button>`,
      "is-error",
    );
  }
  const result = app.lyricsResult;
  if (!result) return "";
  if (result.status === "instrumental") {
    return emptyState("disc", "This track is instrumental.", "There are no words to show for this song.");
  }
  if (result.status === "synced" && result.synced_lines.length) {
    return `<div class="lyrics-lines" data-active-index="-2">${result.synced_lines
      .map(
        (line) =>
          `<button type="button" class="lyrics-line" data-action="lyrics:seek" data-time="${line.time_ms}" data-lyrics-line title="Seek to this line">${esc(line.text)}</button>`,
      )
      .join("")}</div>`;
  }
  const plain = result.plain_lyrics?.trim();
  if (result.status === "plain" && plain) {
    return `<div class="lyrics-plain">${plain
      .split(/\n+/)
      .map((line) => line.trim())
      .filter(Boolean)
      .map((line) => `<p>${esc(line)}</p>`)
      .join("")}</div>`;
  }
  return emptyState(
    "lyrics",
    "No lyrics found for this song.",
    "LRCLIB may not have this track yet. Try again later.",
    `<button type="button" class="btn btn-secondary btn-sm" data-action="lyrics:retry">${icon("refresh", "", 14)} Try again</button>`,
  );
}

export function lyricsCardHtml(app: App, variant: LyricsVariant): string {
  const track = app.playback?.track ?? null;
  const result = app.lyricsResult;
  const modeLabel =
    result?.status === "synced" && result.synced_lines.length
      ? "Synced"
      : result?.status === "plain"
        ? "Plain text"
        : "";
  return `<section class="lyrics-card lyrics-card-${variant}" aria-label="Lyrics">
    <header class="lyrics-head">
      <div class="lyrics-heading">${icon("lyrics", "", 15)}<span>Lyrics</span>${modeLabel ? `<em class="lyrics-mode">${modeLabel}</em>` : ""}<small class="lyrics-source" title="Lyrics from LRCLIB.net">LRCLIB</small></div>
      <button type="button" class="icon-btn lyrics-close" data-action="lyrics:close" aria-label="Hide lyrics" title="Hide lyrics">${icon("x", "", 15)}</button>
    </header>
    <div class="lyrics-scroll" data-el="lyrics-scroll" tabindex="0" aria-label="${track ? `Lyrics for ${esc(track.title)}` : "Lyrics"}">${lyricsBody(app)}</div>
  </section>`;
}

function syncLyricsToggles(app: App): void {
  document.querySelectorAll<HTMLButtonElement>('[data-action="toggle:lyrics"]').forEach((btn) => {
    btn.classList.toggle("is-active", app.lyricsOpen);
    btn.setAttribute("aria-pressed", String(app.lyricsOpen));
    btn.setAttribute("aria-label", app.lyricsOpen ? "Hide lyrics" : "Show lyrics");
    btn.setAttribute("title", app.lyricsOpen ? "Hide lyrics (L)" : "Lyrics (L)");
  });
}

/** Render or keep the lyrics cards and point every lyrics button at the state. */
export function updateLyricsUi(app: App): void {
  const hosts: [string, LyricsVariant][] = [
    ["stage-lyrics", "stage"],
    ["so-lyrics", "overlay"],
  ];
  for (const [id, variant] of hosts) {
    const host = document.getElementById(id);
    if (!host) continue;
    host.hidden = !app.lyricsOpen;
    if (!app.lyricsOpen) {
      if (host.dataset.renderKey) {
        host.dataset.renderKey = "";
        host.innerHTML = "";
      }
      continue;
    }
    const key = renderKey(app);
    if (host.dataset.renderKey !== key || !host.firstElementChild) {
      host.dataset.renderKey = key;
      host.innerHTML = lyricsCardHtml(app, variant);
    }
  }
  syncLyricsToggles(app);
  updateLyricsHighlight(app);
}

/** Highlight the active synced line and keep it centred in each scroller. */
export function updateLyricsHighlight(app: App): void {
  if (!app.lyricsOpen) return;
  const result = app.lyricsResult;
  if (!result || result.status !== "synced" || !result.synced_lines.length) return;
  const index = activeLyricIndex(result.synced_lines, app.currentPosition());
  document.querySelectorAll<HTMLElement>(".lyrics-lines").forEach((list) => {
    const previous = Number(list.dataset.activeIndex ?? "-2");
    if (previous === index) return;
    list.dataset.activeIndex = String(index);
    const nodes = list.querySelectorAll<HTMLElement>("[data-lyrics-line]");
    nodes.forEach((node, i) => {
      node.classList.toggle("is-active", i === index);
      node.classList.toggle("is-past", i < index);
      if (i === index) node.setAttribute("aria-current", "true");
      else node.removeAttribute("aria-current");
    });
    const active = nodes[index];
    const scroller = list.closest<HTMLElement>("[data-el='lyrics-scroll']");
    if (active && scroller) {
      const reduce =
        Boolean(app.settings?.appearance.reduce_motion) ||
        Boolean(window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
      const top = Math.max(0, active.offsetTop - scroller.clientHeight / 2 + active.offsetHeight / 2);
      if (Math.abs(scroller.scrollTop - top) > 8) {
        scroller.scrollTo({ top, behavior: reduce ? "auto" : "smooth" });
      }
    }
  });
}
