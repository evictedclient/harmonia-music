// Content pages. Pure render functions driven by App state.

import type { App } from "../app";
import type {
  AlbumSummary,
  Artist,
  PlaylistSummary,
  SearchTab,
  Track,
} from "../types";
import { icon } from "../icons";
import {
  artistLine,
  cover,
  esc,
  fmtDate,
  fmtTime,
  greeting,
  trackRow,
  yearOf,
} from "../utils";

export function loadingBlock(kind: "home" | "grid" | "list" | "detail" = "list"): string {
  if (kind === "home") {
    return `<div class="page page-loading" aria-busy="true" aria-label="Loading">
      <div class="sk sk-title"></div><div class="sk sk-sub"></div>
      <div class="sk-shelf">${Array.from({ length: 5 }, () => `<div class="sk-card"><div class="sk sk-cover"></div><div class="sk sk-line"></div><div class="sk sk-line short"></div></div>`).join("")}</div>
      <div class="sk-shelf">${Array.from({ length: 5 }, () => `<div class="sk-card"><div class="sk sk-cover"></div><div class="sk sk-line"></div></div>`).join("")}</div>
    </div>`;
  }
  if (kind === "grid") {
    return `<div class="page page-loading" aria-busy="true" aria-label="Loading">
      <div class="sk sk-title"></div><div class="sk sk-sub"></div>
      <div class="sk-grid">${Array.from({ length: 6 }, () => `<div class="sk-card"><div class="sk sk-cover"></div><div class="sk sk-line"></div><div class="sk sk-line short"></div></div>`).join("")}</div>
    </div>`;
  }
  if (kind === "detail") {
    return `<div class="page page-loading" aria-busy="true" aria-label="Loading">
      <div class="sk-detail"><div class="sk sk-hero-cover"></div><div class="sk-detail-text"><div class="sk sk-line short"></div><div class="sk sk-title"></div><div class="sk sk-sub"></div><div class="sk sk-line"></div></div></div>
      ${Array.from({ length: 6 }, () => `<div class="sk-row"><div class="sk sk-row-cover"></div><div class="sk-row-text"><div class="sk sk-line"></div><div class="sk sk-line short"></div></div></div>`).join("")}
    </div>`;
  }
  return `<div class="page page-loading" aria-busy="true" aria-label="Loading">
    ${Array.from({ length: 8 }, () => `<div class="sk-row"><div class="sk sk-row-cover"></div><div class="sk-row-text"><div class="sk sk-line"></div><div class="sk sk-line short"></div></div></div>`).join("")}
  </div>`;
}

export function errorBlock(message: string, retryAction = "retry:page"): string {
  return `<div class="state-block state-error" role="alert">
    <div class="state-icon">${icon("alert", "", 26)}</div>
    <h2>We could not load this page.</h2>
    <p>${esc(message)}</p>
    <button type="button" class="btn btn-secondary" data-action="${retryAction}">${icon("refresh", "", 16)} Try again</button>
  </div>`;
}

export function emptyBlock(title: string, text: string, actions = ""): string {
  return `<div class="state-block">
    <div class="state-icon state-icon-soft">${icon("waveform", "", 26)}</div>
    <h2>${esc(title)}</h2>
    <p>${esc(text)}</p>
    ${actions}
  </div>`;
}

// ---------------------------------------------------------------- shared cards

function deckCard(app: App, track: Track): string {
  void app;
  return `<article class="sleeve-card deck-card">
    <div class="sleeve-wrap">
      <button type="button" class="sleeve-open" data-action="open:album" data-id="${esc(track.album.id)}" aria-label="Open album ${esc(track.album.name)}">${cover(track.cover_url, track.title, "cover-art")}</button>
      <button type="button" class="sleeve-play" data-action="play:track" data-uri="${esc(track.uri)}" aria-label="Play ${esc(track.title)}">${icon("play", "", 20)}</button>
    </div>
    <div class="sleeve-meta">
      <button type="button" class="sleeve-title" data-action="play:track" data-uri="${esc(track.uri)}" title="${esc(track.title)}">${esc(track.title)}</button>
      <button type="button" class="sleeve-sub" data-action="open:artist" data-id="${esc(track.artists[0]?.id ?? "")}" title="${esc(artistLine(track))}">${esc(artistLine(track))}</button>
    </div>
  </article>`;
}

function playlistCard(app: App, p: PlaylistSummary): string {
  void app;
  return `<article class="sleeve-card">
    <div class="sleeve-wrap">
      <button type="button" class="sleeve-open" data-action="open:playlist" data-id="${esc(p.id)}" aria-label="Open playlist ${esc(p.name)}">${cover(p.cover_url, p.name, "cover-art")}</button>
      <button type="button" class="sleeve-play" data-action="play:context" data-uri="${esc(p.uri)}" data-kind="playlist" aria-label="Play ${esc(p.name)}">${icon("play", "", 20)}</button>
    </div>
    <div class="sleeve-meta">
      <button type="button" class="sleeve-title" data-action="open:playlist" data-id="${esc(p.id)}" title="${esc(p.name)}">${esc(p.name)}</button>
      <span class="sleeve-sub static">${p.description ? esc(p.description) : p.owned ? "Made by you" : `By ${esc(p.owner_name)}`}</span>
    </div>
  </article>`;
}

function albumCard(app: App, album: AlbumSummary): string {
  void app;
  return `<article class="sleeve-card">
    <div class="sleeve-wrap">
      <button type="button" class="sleeve-open" data-action="open:album" data-id="${esc(album.id)}" aria-label="Open album ${esc(album.name)}">${cover(album.cover_url, album.name, "cover-art")}</button>
      <button type="button" class="sleeve-play" data-action="play:context" data-uri="${esc(album.uri)}" data-kind="album" aria-label="Play ${esc(album.name)}">${icon("play", "", 20)}</button>
    </div>
    <div class="sleeve-meta">
      <button type="button" class="sleeve-title" data-action="open:album" data-id="${esc(album.id)}" title="${esc(album.name)}">${esc(album.name)}</button>
      <span class="sleeve-sub static">${esc(album.artists.map((a) => a.name).join(", "))}${album.release_date ? `, ${esc(yearOf(album.release_date))}` : ""}</span>
    </div>
  </article>`;
}

function artistCard(artist: Artist): string {
  return `<article class="artist-card">
    <button type="button" class="artist-open" data-action="open:artist" data-id="${esc(artist.id)}" aria-label="Open ${esc(artist.name)}">
      <span class="cover artist-cover ${artist.image_url ? "" : "is-missing"}"><span class="cover-mono">${esc(artist.name.slice(0, 1))}</span>${artist.image_url ? `<img class="cover-img" src="${esc(artist.image_url)}" alt="" loading="lazy" />` : ""}</span>
    </button>
    <button type="button" class="sleeve-title artist-name" data-action="open:artist" data-id="${esc(artist.id)}">${esc(artist.name)}</button>
    <span class="sleeve-sub static">${esc(artist.genres.slice(0, 2).join(", ") || "Artist")}</span>
  </article>`;
}

function sectionHead(title: string, action = ""): string {
  return `<div class="section-head"><h2>${esc(title)}</h2>${action}</div>`;
}

// ------------------------------------------------------------------- Home

export function renderHome(app: App): string {
  if (!app.home && app.homeState.loading) {
    return `<div class="page page-home"><div class="home-hero"><h1 class="page-title">${greeting()}</h1><p class="page-sub">Pick up where you left off.</p></div>${loadingBlock("home")}</div>`;
  }
  if (!app.home && app.homeState.error) {
    return `<div class="page page-home"><div class="home-hero"><h1 class="page-title">${greeting()}</h1></div>${errorBlock(app.homeState.error, "retry:home")}</div>`;
  }
  const home = app.home;
  if (!home) return loadingBlock("home");
  const nothing = !home.recently_played.length && !home.playlists.length && !home.saved_albums.length && !home.top_tracks.length;
  const firstName = home.display_name ? `, ${esc(home.display_name.split(" ")[0])}` : "";
  return `<div class="page page-home">
    <header class="home-hero">
      <div>
        <h1 class="page-title">${greeting().replace(".", "")}${firstName}.</h1>
        <p class="page-sub">Pick up where you left off.</p>
      </div>
      <div class="hero-actions">
        <button type="button" class="btn btn-ghost" data-action="nav:search">${icon("search", "", 17)} Search</button>
        <button type="button" class="btn btn-ghost" data-action="nav:history">${icon("clockHistory", "", 17)} History</button>
      </div>
    </header>
    ${
      nothing
        ? emptyBlock("Nothing here yet.", "Sign in to Spotify or save something to your library, then come back.", `<button type="button" class="btn btn-primary" data-action="nav:library">Open library</button>`)
        : `
      ${
        home.recently_played.length
          ? `<section class="shelf-section">
              ${sectionHead("On deck")}
              <div class="deck-scroll">${home.recently_played.slice(0, 6).map((t) => deckCard(app, t)).join("")}</div>
            </section>`
          : ""
      }
      ${
        home.playlists.length
          ? `<section class="shelf-section">
              ${sectionHead("Your playlists", `<button type="button" class="text-link" data-action="nav:library" data-tab="playlists">See library ${icon("arrowRight", "", 14)}</button>`)}
              <div class="shelf">${home.playlists.slice(0, 5).map((p) => playlistCard(app, p)).join("")}</div>
            </section>`
          : ""
      }
      ${
        home.top_tracks.length
          ? `<section class="shelf-section two-col-section">
              <div class="list-panel">
                ${sectionHead("Top tracks")}
                <div class="track-list panel-track-list">${home.top_tracks.slice(0, 5).map((t, i) => trackRow(t, { index: i, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri })).join("")}</div>
              </div>
              ${
                home.top_artists.length
                  ? `<div class="list-panel">
                      ${sectionHead("Top artists")}
                      <div class="artist-mini-grid">${home.top_artists.slice(0, 4).map((a) => artistCard(a)).join("")}</div>
                    </div>`
                  : ""
              }
            </section>`
          : ""
      }
      ${
        home.saved_albums.length
          ? `<section class="shelf-section">
              ${sectionHead("Saved albums", `<button type="button" class="text-link" data-action="nav:library" data-tab="albums">See library ${icon("arrowRight", "", 14)}</button>`)}
              <div class="shelf">${home.saved_albums.slice(0, 5).map((a) => albumCard(app, a)).join("")}</div>
            </section>`
          : ""
      }
      ${
        home.unavailable.length
          ? `<p class="inline-note">${icon("info", "", 15)} Spotify did not share these sections for this app: ${esc(home.unavailable.join(", "))}.</p>`
          : ""
      }`
    }
  </div>`;
}

// ------------------------------------------------------------------- Search

export function renderSearch(app: App): string {
  const page = app.page;
  if (page.name !== "search") return "";
  const q = page.query.trim();
  const tab = page.tab;
  const tabs: { id: SearchTab; label: string }[] = [
    { id: "all", label: "All" },
    { id: "songs", label: "Songs" },
    { id: "albums", label: "Albums" },
    { id: "artists", label: "Artists" },
    { id: "playlists", label: "Playlists" },
  ];
  const results = app.searchResults;
  const header = `<div class="tab-row" role="tablist" aria-label="Search categories">${tabs
    .map(
      (t) =>
        `<button type="button" role="tab" class="tab-btn ${tab === t.id ? "is-active" : ""}" data-action="search:tab" data-tab="${t.id}" aria-selected="${tab === t.id}">${esc(t.label)}</button>`,
    )
    .join("")}</div>`;

  if (!q) {
    const shortcuts = (app.home?.top_artists ?? []).slice(0, 4);
    const playlists = (app.library?.playlists ?? app.home?.playlists ?? []).slice(0, 5);
    return `<div class="page page-search">
      <header class="page-head"><h1 class="page-title">Search</h1><p class="page-sub">Search your Spotify library and the full catalogue.</p></header>
      ${
        shortcuts.length
          ? `<section class="shelf-section">${sectionHead("Start with an artist")}<div class="artist-mini-grid search-artists">${shortcuts.map((a) => artistCard(a)).join("")}</div></section>`
          : ""
      }
      ${
        playlists.length
          ? `<section class="shelf-section">${sectionHead("From your library")}<div class="shelf">${playlists.map((p) => playlistCard(app, p)).join("")}</div></section>`
          : `<p class="inline-note">Type a song, album, artist or playlist in the search field above.</p>`
      }
    </div>`;
  }
  if (app.searchLoading && !results) {
    return `<div class="page page-search"><header class="page-head"><h1 class="page-title small-title">Searching for “${esc(q)}”</h1></header>${header}${loadingBlock("list")}</div>`;
  }
  if (app.searchError && !results) {
    return `<div class="page page-search"><header class="page-head"><h1 class="page-title small-title">Search</h1></header>${header}${errorBlock(app.searchError, "retry:search")}</div>`;
  }
  const r = results;
  if (!r) {
    return `<div class="page page-search"><header class="page-head"><h1 class="page-title small-title">Search</h1></header>${header}${loadingBlock("list")}</div>`;
  }
  const total = r.tracks.length + r.albums.length + r.artists.length + r.playlists.length;
  const emptyAll = total === 0 && !app.searchLoading;
  const showTracks = tab === "all" || tab === "songs";
  const showAlbums = tab === "all" || tab === "albums";
  const showArtists = tab === "all" || tab === "artists";
  const showPlaylists = tab === "all" || tab === "playlists";
  const count = (key: SearchTab) => (key === "all" ? ` data-count="${total}"` : "");
  void count;

  const tracksBlock = r.tracks.length
    ? `<section class="shelf-section"><div class="section-head"><h2>${tab === "all" ? "Songs" : "Songs"}</h2><span class="section-count">${r.tracks.length}</span></div><div class="track-list">${r.tracks.map((t, i) => trackRow(t, { index: i, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri })).join("")}</div></section>`
    : tab === "songs"
      ? emptyBlock(`No songs match “${q}”.`, "Try a different spelling or another artist, album or playlist name.")
      : "";
  const albumsBlock = r.albums.length
    ? `<section class="shelf-section">${sectionHead(tab === "all" ? "Albums" : "Albums")}<div class="shelf">${r.albums.map((a) => albumCard(app, a)).join("")}</div></section>`
    : tab === "albums"
      ? emptyBlock(`No albums match “${q}”.`, "Try a different spelling or another artist, album or playlist name.")
      : "";
  const artistsBlock = r.artists.length
    ? `<section class="shelf-section">${sectionHead("Artists")}<div class="artist-mini-grid">${r.artists.map((a) => artistCard(a)).join("")}</div></section>`
    : tab === "artists"
      ? emptyBlock(`No artists match “${q}”.`, "Try a different spelling or another artist, album or playlist name.")
      : "";
  const playlistsBlock = r.playlists.length
    ? `<section class="shelf-section">${sectionHead("Playlists")}<div class="shelf">${r.playlists.map((p) => playlistCard(app, p)).join("")}</div></section>`
    : tab === "playlists"
      ? emptyBlock(`No playlists match “${q}”.`, "Try a different spelling or another artist, album or playlist name.")
      : "";

  return `<div class="page page-search">
    <header class="page-head"><h1 class="page-title small-title">Results for “${esc(q)}”</h1><p class="page-sub">${total ? `${total} ${total === 1 ? "match" : "matches"} on this page` : app.searchLoading ? "Searching Spotify…" : "No matches"}</p></header>
    ${header}
    ${
      emptyAll
        ? emptyBlock(`No matches for “${q}”.`, "Try a song, artist, album or playlist name, or check the spelling.", `<button type="button" class="btn btn-secondary" data-action="nav:search">Clear search</button>`)
        : `${showTracks ? tracksBlock : ""}${showAlbums ? albumsBlock : ""}${showArtists ? artistsBlock : ""}${showPlaylists ? playlistsBlock : ""}`
    }
    <div class="load-more-row">
      ${
        r.next_offset != null
          ? `<button type="button" class="btn btn-secondary" data-action="search:more" ${app.searchLoading ? "disabled" : ""}>${app.searchLoading ? "Loading…" : "Load more results"}</button>`
          : total > 0
            ? `<span class="list-end">End of results shown for “${esc(q)}”.</span>`
            : ""
      }
    </div>
  </div>`;
}

// ------------------------------------------------------------------- Library

export function renderLibrary(app: App): string {
  const page = app.page;
  const tab = page.name === "library" ? page.tab : "playlists";
  if (!app.library && app.libraryState.loading) {
    return `<div class="page page-library"><header class="page-head"><h1 class="page-title">Your library.</h1></header>${loadingBlock("grid")}</div>`;
  }
  if (!app.library && app.libraryState.error) {
    return `<div class="page page-library"><header class="page-head"><h1 class="page-title">Your library.</h1></header>${errorBlock(app.libraryState.error, "retry:library")}</div>`;
  }
  const lib = app.library;
  if (!lib) return loadingBlock("grid");
  const ownedPlaylists = lib.playlists;
  const tabs: { id: "playlists" | "liked" | "albums" | "artists"; label: string; count: number }[] = [
    { id: "playlists", label: "Playlists", count: lib.playlists.length },
    { id: "liked", label: "Liked songs", count: lib.liked_tracks.length },
    { id: "albums", label: "Albums", count: lib.saved_albums.length },
    { id: "artists", label: "Artists", count: lib.followed_artists.length },
  ];
  return `<div class="page page-library">
    <header class="page-head page-head-row">
      <div><h1 class="page-title">Your library.</h1><p class="page-sub">Playlists, albums and artists you keep close.</p></div>
      <button type="button" class="btn btn-primary" data-action="playlist:create">${icon("plus", "", 17)} New playlist</button>
    </header>
    <div class="tab-row" role="tablist" aria-label="Library categories">
      ${tabs.map((t) => `<button type="button" role="tab" class="tab-btn ${tab === t.id ? "is-active" : ""}" data-action="library:tab" data-tab="${t.id}" aria-selected="${tab === t.id}">${esc(t.label)} <span class="tab-count">${t.count}</span></button>`).join("")}
    </div>
    ${
      tab === "playlists"
        ? ownedPlaylists.length
          ? `<div class="shelf library-shelf">${ownedPlaylists.map((p) => playlistCard(app, p)).join("")}</div>`
          : emptyBlock("No playlists yet.", "Create a playlist and add songs from your library or from search.", `<button type="button" class="btn btn-primary" data-action="playlist:create">${icon("plus", "", 16)} New playlist</button>`)
        : tab === "liked"
          ? lib.liked_tracks.length
            ? `<div class="track-list">${lib.liked_tracks.map((t, i) => trackRow(t, { index: i, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri })).join("")}</div>`
            : emptyBlock("No liked songs yet.", "Tap the heart on any song and it will wait for you here.", `<button type="button" class="btn btn-secondary" data-action="nav:search">Find music</button>`)
          : tab === "albums"
            ? lib.saved_albums.length
              ? `<div class="shelf library-shelf">${lib.saved_albums.map((a) => albumCard(app, a)).join("")}</div>`
              : emptyBlock("No saved albums yet.", "Save an album from its page and it will appear here.", `<button type="button" class="btn btn-secondary" data-action="nav:search">Find an album</button>`)
            : lib.followed_artists.length
              ? `<div class="artist-grid library-artists">${lib.followed_artists.map((a) => artistCard(a)).join("")}</div>`
              : emptyBlock("No followed artists yet.", "Open an artist and follow them to keep up with new releases.", `<button type="button" class="btn btn-secondary" data-action="nav:search">Find artists</button>`)
    }
    ${lib.unavailable.length ? `<p class="inline-note">${icon("info", "", 15)} Spotify did not share: ${esc(lib.unavailable.join(", "))}.</p>` : ""}
  </div>`;
}

// ------------------------------------------------------------------- Liked

export function renderLiked(app: App): string {
  if (!app.library && app.libraryState.loading) {
    return `<div class="page page-liked"><div class="detail-header"><div class="sk sk-hero-cover"></div><div class="sk-detail-text"><div class="sk sk-title"></div><div class="sk sk-sub"></div></div></div>${loadingBlock("list")}</div>`;
  }
  if (!app.library && app.libraryState.error) {
    return `<div class="page">${errorBlock(app.libraryState.error, "retry:library")}</div>`;
  }
  const tracks = app.likedTracks();
  const actions = tracks.length
    ? `<div class="hero-buttons">
        <button type="button" class="btn btn-primary btn-play" data-action="play:liked" data-shuffle="false">${icon("play", "", 18)} Play</button>
        <button type="button" class="btn btn-secondary" data-action="play:liked" data-shuffle="true">${icon("shuffle", "", 17)} Shuffle</button>
        <button type="button" class="btn btn-ghost" data-action="nav:search">Find more</button>
      </div>`
    : "";
  return `<div class="page page-liked">
    <header class="detail-header">
      <div class="detail-cover">${cover("/covers/liked.svg", "Liked songs", "cover-hero")}</div>
      <div class="detail-head-text">
        <span class="detail-kind">Liked songs</span>
        <h1 class="detail-title">The ones you keep.</h1>
        <p class="detail-sub">${tracks.length} ${tracks.length === 1 ? "song" : "songs"} saved to your library</p>
        ${actions}
      </div>
    </header>
    ${
      tracks.length
        ? `<div class="track-list">${tracks.map((t, i) => trackRow(t, { index: i, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri })).join("")}</div>`
        : emptyBlock("No liked songs yet.", "Tap the heart on any song and it will wait for you here.", `<button type="button" class="btn btn-primary" data-action="nav:search">Find music</button>`)
    }
  </div>`;
}

// ------------------------------------------------------------------- Playlist

export function renderPlaylist(app: App, id: string): string {
  const detail = app.playlistDetails[id];
  const st = app.playlistState[id] ?? { loading: false, error: null };
  if (!detail && (st.loading || !st.error)) {
    return `<div class="page">${loadingBlock("detail")}</div>`;
  }
  if (!detail) {
    return `<div class="page">${errorBlock(st.error ?? "That playlist could not be loaded.", "retry:page")}</div>`;
  }
  const p = detail.playlist;
  const tracks = detail.tracks;
  const canPlayContext = Boolean(p.uri);
  return `<div class="page page-playlist">
    <header class="detail-header">
      <div class="detail-cover">${cover(p.cover_url, p.name, "cover-hero")}</div>
      <div class="detail-head-text">
        <span class="detail-kind">Playlist${p.owned ? " · yours" : ""}</span>
        <h1 class="detail-title">${esc(p.name)}</h1>
        ${p.description ? `<p class="detail-desc">${esc(p.description)}</p>` : ""}
        <p class="detail-sub">By ${esc(p.owner_name)} <span class="slash">/</span> ${p.track_count} ${p.track_count === 1 ? "song" : "songs"} <span class="slash">/</span> ${p.public ? "Public" : "Private"}</p>
        <div class="hero-buttons">
          <button type="button" class="btn btn-primary btn-play" data-action="play:context" data-uri="${esc(p.uri)}" data-kind="playlist">${icon("play", "", 18)} Play</button>
          <button type="button" class="btn btn-secondary" data-action="play:shuffle-context" data-uri="${esc(p.uri)}" data-kind="playlist">${icon("shuffle", "", 17)} Shuffle</button>
          ${p.owned ? `<button type="button" class="btn btn-ghost" data-action="playlist:add-tracks" data-id="${esc(p.id)}">${icon("listPlus", "", 17)} Add tracks</button>` : ""}
        </div>
      </div>
    </header>
    ${
      !detail.items_available
        ? `<div class="notice-panel">${icon("info", "", 20)}<div><strong>Spotify keeps this track list private.</strong><p>Spotify does not share the tracks of playlists you do not own or collaborate on. You can still play or shuffle the whole playlist on your player.</p></div></div>`
        : tracks.length
          ? `<div class="track-list">${tracks.map((t, i) => trackRow(t, { index: i, showAlbum: p.owned, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri, playlistId: p.id, rowIndex: i })).join("")}</div>
             ${detail.next_offset != null ? `<div class="load-more-row"><button type="button" class="btn btn-secondary" data-action="playlist:more" data-id="${esc(p.id)}">Load more songs</button></div>` : ""}`
          : `<div class="state-block">
              <div class="state-icon state-icon-soft">${icon("listPlus", "", 26)}</div>
              <h2>This playlist is empty.</h2>
              <p>Add songs from your library or from search and they will show up here.</p>
              ${p.owned ? `<button type="button" class="btn btn-primary" data-action="playlist:add-tracks" data-id="${esc(p.id)}">${icon("listPlus", "", 16)} Add tracks</button>` : ""}
            </div>`
    }
    ${canPlayContext ? "" : ""}
  </div>`;
}

// ------------------------------------------------------------------- Album

export function renderAlbum(app: App, id: string): string {
  const detail = app.albumDetails[id];
  const st = app.albumState[id] ?? { loading: false, error: null };
  if (!detail && (st.loading || !st.error)) return `<div class="page">${loadingBlock("detail")}</div>`;
  if (!detail) return `<div class="page">${errorBlock(st.error ?? "That album could not be loaded.", "retry:page")}</div>`;
  const a = detail.album;
  const saved = app.isSaved(a.uri);
  return `<div class="page page-album">
    <header class="detail-header">
      <div class="detail-cover">${cover(a.cover_url, a.name, "cover-hero")}</div>
      <div class="detail-head-text">
        <span class="detail-kind">Album</span>
        <h1 class="detail-title">${esc(a.name)}</h1>
        <p class="detail-sub">${a.artists.map((x) => `<button type="button" class="link-subtle strong" data-action="open:artist" data-id="${esc(x.id)}">${esc(x.name)}</button>`).join(", ")} <span class="slash">/</span> ${esc(yearOf(a.release_date))} <span class="slash">/</span> ${a.total_tracks} ${a.total_tracks === 1 ? "song" : "songs"}</p>
        <div class="hero-buttons">
          <button type="button" class="btn btn-primary btn-play" data-action="play:context" data-uri="${esc(a.uri)}" data-kind="album">${icon("play", "", 18)} Play</button>
          <button type="button" class="btn btn-secondary" data-action="play:shuffle-context" data-uri="${esc(a.uri)}" data-kind="album">${icon("shuffle", "", 17)} Shuffle</button>
          <button type="button" class="btn btn-ghost ${saved ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(a.uri)}" aria-pressed="${saved}">${icon(saved ? "heartFilled" : "heart", "", 17)} ${saved ? "Saved" : "Save album"}</button>
        </div>
      </div>
    </header>
    <div class="track-list">${detail.tracks.map((t, i) => trackRow(t, { index: i, showAlbum: false, saved: app.isSaved(t.uri), active: app.playback?.track?.uri === t.uri, playing: app.playback?.status === "playing" && app.playback?.track?.uri === t.uri })).join("")}</div>
    ${detail.tracks.length === 0 ? emptyBlock("This album has no playable tracks in your region.", "Try another release from this artist.") : ""}
  </div>`;
}

// ------------------------------------------------------------------- Artist

export function renderArtist(app: App, id: string): string {
  const detail = app.artistDetails[id];
  const st = app.artistState[id] ?? { loading: false, error: null };
  if (!detail && (st.loading || !st.error)) return `<div class="page">${loadingBlock("detail")}</div>`;
  if (!detail) return `<div class="page">${errorBlock(st.error ?? "That artist could not be loaded.", "retry:page")}</div>`;
  const artist = detail.artist;
  const firstAlbumUri = detail.albums[0]?.uri ?? null;
  const followed = app.isSaved(artist.uri);
  return `<div class="page page-artist">
    <header class="artist-hero" ${artist.image_url ? `style="--artist-image:url('${esc(artist.image_url)}')"` : ""}>
      <div class="artist-hero-wash"></div>
      <div class="artist-hero-body">
        <div class="artist-portrait">${cover(artist.image_url, artist.name, "cover-portrait")}</div>
        <div>
          <span class="detail-kind">Artist</span>
          <h1 class="detail-title">${esc(artist.name)}</h1>
          <p class="detail-sub">${esc(artist.genres.slice(0, 3).join(", ") || "Artist")}</p>
          <div class="hero-buttons">
            <button type="button" class="btn btn-primary btn-play" data-action="play:context" data-uri="${esc(firstAlbumUri ?? "")}" data-kind="album" ${firstAlbumUri ? "" : "disabled"}>${icon("play", "", 18)} Play</button>
            <button type="button" class="btn btn-secondary" data-action="play:shuffle-context" data-uri="${esc(firstAlbumUri ?? "")}" data-kind="album" ${firstAlbumUri ? "" : "disabled"}>${icon("shuffle", "", 17)} Shuffle</button>
            <button type="button" class="btn btn-ghost ${followed ? "is-liked" : ""}" data-action="toggle:saved" data-uri="${esc(artist.uri)}" aria-pressed="${followed}">${icon(followed ? "heartFilled" : "heart", "", 17)} ${followed ? "Following" : "Follow"}</button>
          </div>
        </div>
      </div>
    </header>
    <section class="shelf-section">
      ${sectionHead(detail.albums.length === 1 ? "Album" : "Albums")}
      ${detail.albums.length ? `<div class="shelf">${detail.albums.map((a) => albumCard(app, a)).join("")}</div>` : emptyBlock("No albums to show.", "Spotify did not return any albums for this artist.")}
    </section>
    <p class="inline-note">${icon("info", "", 15)} Artist top tracks are not available to new Spotify developer apps, so albums are the fastest way to start listening.</p>
  </div>`;
}

// ------------------------------------------------------------------- History

export function renderHistory(app: App): string {
  if (!app.historyPage && app.historyState.loading) {
    return `<div class="page page-history"><header class="page-head"><h1 class="page-title">Played recently.</h1></header>${loadingBlock("list")}</div>`;
  }
  if (!app.historyPage && app.historyState.error) {
    return `<div class="page page-history"><header class="page-head"><h1 class="page-title">Played recently.</h1></header>${errorBlock(app.historyState.error, "retry:history")}</div>`;
  }
  const history = app.historyPage;
  const entries = history?.entries ?? [];
  return `<div class="page page-history">
    <header class="page-head page-head-row">
      <div><h1 class="page-title">Played recently.</h1><p class="page-sub">A record across your Harmonia devices.</p></div>
      ${entries.length ? `<button type="button" class="btn btn-ghost" data-action="history:clear">${icon("trash", "", 16)} Clear history</button>` : ""}
    </header>
    ${
      entries.length
        ? `<div class="track-list history-list">${entries
            .map(
              (h, i) => `<div class="track-row history-row">
                <div class="tr-index"><span class="tr-num">${i + 1}</span><button type="button" class="tr-play icon-btn" data-action="play:track" data-uri="${esc(h.track.uri)}" aria-label="Play ${esc(h.track.title)}">${icon("play", "", 18)}</button></div>
                <button type="button" class="tr-cover" data-action="open:album" data-id="${esc(h.track.album.id)}" aria-label="Open album ${esc(h.track.album.name)}">${cover(h.track.cover_url, h.track.title)}</button>
                <div class="tr-main"><button type="button" class="tr-title" data-action="play:track" data-uri="${esc(h.track.uri)}">${esc(h.track.title)}</button><div class="tr-artist">${esc(artistLine(h.track))} <span class="row-sep">/</span> ${esc(h.track.album.name)}</div></div>
                <div class="history-when"><span>${esc(fmtDate(h.played_at))}</span>${h.owner_device_name ? `<small>${esc(h.owner_device_name)}</small>` : ""}</div>
              </div>`,
            )
            .join("")}</div>`
        : emptyBlock("No listening history yet.", "Play a song on any of your devices and it will show up here.")
    }
  </div>`;
}

export function renderPage(app: App): string {
  const page = app.page;
  switch (page.name) {
    case "home":
      return renderHome(app);
    case "search":
      return renderSearch(app);
    case "library":
      return renderLibrary(app);
    case "liked":
      return renderLiked(app);
    case "playlist":
      return renderPlaylist(app, page.id);
    case "album":
      return renderAlbum(app, page.id);
    case "artist":
      return renderArtist(app, page.id);
    case "history":
      return renderHistory(app);
    default:
      return renderHome(app);
  }
}

export function fmtTrackCount(n: number): string {
  return `${n} ${n === 1 ? "track" : "tracks"}`;
}

export { fmtTime };
