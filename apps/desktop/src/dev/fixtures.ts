// Dev-only fixture data for the browser preview bridge. Fictional artists,
// albums, tracks and locally generated cover art. Never imported by the
// production (Tauri) bundle.

import type {
  AccountSummary,
  AlbumSummary,
  Artist,
  ArtistRef,
  ConnectDevice,
  DeviceSummary,
  HarmoniaSettings,
  HistoryEntry,
  PlaylistDetail,
  PlaylistSummary,
  SoloistStatus,
  SpotifyProfile,
  Track,
} from "../types";

const now = Date.now();
const MIN = 60_000;

const cover = (name: string) => `/covers/${name}.svg`;

const artistData: Artist[] = [
  { id: "mara-vell", uri: "spotify:artist:mara-vell", name: "Mara Vell", image_url: cover("artist-mara"), genres: ["Electronic soul", "Dream pop"] },
  { id: "lowlight-club", uri: "spotify:artist:lowlight-club", name: "Lowlight Club", image_url: cover("artist-lowlight"), genres: ["Indie electronic", "Synthwave"] },
  { id: "inez-tides", uri: "spotify:artist:inez-tides", name: "Inez & the Tides", image_url: cover("artist-inez"), genres: ["Dream pop", "Shoegaze"] },
  { id: "kaito-ren", uri: "spotify:artist:kaito-ren", name: "Kaito Ren", image_url: cover("artist-kaito"), genres: ["Ambient", "Modern classical"] },
  { id: "solene-marchand", uri: "spotify:artist:solene-marchand", name: "Solene Marchand", image_url: cover("artist-solene"), genres: ["Neo-classical", "Jazz"] },
  { id: "north-arcade", uri: "spotify:artist:north-arcade", name: "North Arcade", image_url: cover("artist-north"), genres: ["Alt pop", "Electronic"] },
];

const artistRef = (id: string): ArtistRef => {
  const a = artistData.find((x) => x.id === id)!;
  return { id: a.id, name: a.name };
};

interface AlbumSeed {
  id: string;
  name: string;
  artistId: string;
  cover: string;
  release_date: string;
}

const albumSeeds: AlbumSeed[] = [
  { id: "al-velvet-static", name: "Velvet Static", artistId: "mara-vell", cover: cover("velvet-static"), release_date: "2026-03-06" },
  { id: "al-harbour-lights", name: "Harbour Lights", artistId: "lowlight-club", cover: cover("harbour-lights"), release_date: "2025-10-17" },
  { id: "al-blue-hour", name: "Blue Hour Radio", artistId: "inez-tides", cover: cover("blue-hour"), release_date: "2026-01-23" },
  { id: "al-tide-tables", name: "Tide Tables", artistId: "kaito-ren", cover: cover("tide-tables"), release_date: "2024-08-30" },
  { id: "al-last-train", name: "After the Last Train", artistId: "solene-marchand", cover: cover("last-train"), release_date: "2025-05-09" },
  { id: "al-neon-orchard", name: "Neon Orchard", artistId: "north-arcade", cover: cover("neon-orchard"), release_date: "2026-04-10" },
];

interface TrackSeed {
  id: string;
  title: string;
  artistId: string;
  albumId: string;
  duration_ms: number;
  explicit?: boolean;
}

const trackSeeds: TrackSeed[] = [
  { id: "t-velvet-static", title: "Velvet Static", artistId: "mara-vell", albumId: "al-velvet-static", duration_ms: 232000 },
  { id: "t-half-light", title: "Half-Light", artistId: "mara-vell", albumId: "al-velvet-static", duration_ms: 246000 },
  { id: "t-tidal", title: "Tidal", artistId: "mara-vell", albumId: "al-velvet-static", duration_ms: 208000 },
  { id: "t-midnight-postcard", title: "Midnight Postcard", artistId: "mara-vell", albumId: "al-velvet-static", duration_ms: 202000, explicit: true },
  { id: "t-harbour-lights", title: "Harbour Lights", artistId: "lowlight-club", albumId: "al-harbour-lights", duration_ms: 252000 },
  { id: "t-signal-fires", title: "Signal Fires", artistId: "lowlight-club", albumId: "al-harbour-lights", duration_ms: 224000 },
  { id: "t-night-bus-home", title: "Night Bus Home", artistId: "lowlight-club", albumId: "al-harbour-lights", duration_ms: 278000 },
  { id: "t-blue-hour-radio", title: "Blue Hour Radio", artistId: "inez-tides", albumId: "al-blue-hour", duration_ms: 238000 },
  { id: "t-salt-window", title: "Salt on the Window", artistId: "inez-tides", albumId: "al-blue-hour", duration_ms: 261000 },
  { id: "t-static-bloom", title: "Static Bloom", artistId: "inez-tides", albumId: "al-blue-hour", duration_ms: 229000 },
  { id: "t-low-tide", title: "Low Tide, Long Shadow", artistId: "kaito-ren", albumId: "al-tide-tables", duration_ms: 302000 },
  { id: "t-sea-glass", title: "Sea Glass", artistId: "kaito-ren", albumId: "al-tide-tables", duration_ms: 287000 },
  { id: "t-ferry-dawn", title: "Ferry at Dawn", artistId: "kaito-ren", albumId: "al-tide-tables", duration_ms: 263000 },
  { id: "t-after-last-train", title: "After the Last Train", artistId: "solene-marchand", albumId: "al-last-train", duration_ms: 242000 },
  { id: "t-paper-lanterns", title: "Paper Lanterns", artistId: "solene-marchand", albumId: "al-last-train", duration_ms: 216000 },
  { id: "t-neon-orchard", title: "Neon Orchard", artistId: "north-arcade", albumId: "al-neon-orchard", duration_ms: 211000 },
  { id: "t-slow-bloom", title: "Slow Bloom", artistId: "north-arcade", albumId: "al-neon-orchard", duration_ms: 255000 },
  { id: "t-glasshouse", title: "Glasshouse", artistId: "north-arcade", albumId: "al-neon-orchard", duration_ms: 234000, explicit: true },
];

export function makeTracks(): Track[] {
  return trackSeeds.map((seed) => {
    const album = albumSeeds.find((a) => a.id === seed.albumId)!;
    return {
      id: seed.id,
      uri: `spotify:track:${seed.id}`,
      title: seed.title,
      artists: [artistRef(seed.artistId)],
      album: { id: album.id, name: album.name, cover_url: album.cover },
      cover_url: album.cover,
      duration_ms: seed.duration_ms,
      explicit: Boolean(seed.explicit),
      preview_url: null,
      is_playable: true,
    };
  });
}

export function albumSummary(seed: AlbumSeed, tracks: Track[]): AlbumSummary {
  const artist = artistData.find((a) => a.id === seed.artistId)!;
  return {
    id: seed.id,
    uri: `spotify:album:${seed.id}`,
    name: seed.name,
    artists: [{ id: artist.id, name: artist.name }],
    cover_url: seed.cover,
    release_date: seed.release_date,
    total_tracks: tracks.filter((t) => t.album.id === seed.id).length,
  };
}

export interface Fixtures {
  artists: Artist[];
  albums: AlbumSummary[];
  tracks: Track[];
  playlists: PlaylistSummary[];
  playlistDetails: Map<string, PlaylistDetail>;
  likedTrackUris: string[];
  savedAlbumUris: string[];
  followedArtistUris: string[];
  devices: DeviceSummary[];
  connectDevices: ConnectDevice[];
  displayName: string;
  account: AccountSummary;
  spotify: SpotifyProfile;
  localDeviceId: string;
  localDeviceName: string;
  settings: HarmoniaSettings;
  soloist: SoloistStatus;
  history: HistoryEntry[];
  initialQueueUpcoming: string[];
  initialQueuePrevious: string[];
  initialTrackUri: string;
  pairingSvg: string;
}

export function makePseudoQrSvg(seedText: string): string {
  // Dev fixture only: draws a QR-like placeholder so the pairing panel can be
  // reviewed offline. Production pairing always shows the backend's real QR.
  const cells = 25;
  let h = 2166136261;
  for (const ch of seedText) {
    h ^= ch.charCodeAt(0);
    h = Math.imul(h, 16777619);
  }
  const rnd = () => {
    h ^= h << 13;
    h ^= h >>> 17;
    h ^= h << 5;
    return Math.abs(h) / 2147483648;
  };
  const rects: string[] = [];
  const isFinder = (x: number, y: number) =>
    (x < 8 && y < 8) || (x >= cells - 8 && y < 8) || (x < 8 && y >= cells - 8);
  for (let y = 0; y < cells; y++) {
    for (let x = 0; x < cells; x++) {
      if (isFinder(x, y)) continue;
      const reserved = (x >= 7 && x <= 8) || (y >= 7 && y <= 8);
      if (!reserved && rnd() > 0.52) rects.push(`<rect x="${x}" y="${y}" width="1" height="1"/>`);
    }
  }
  const finder = (x: number, y: number) =>
    `<rect x="${x}" y="${y}" width="7" height="7" rx=".9"/><rect x="${x + 1}" y="${y + 1}" width="5" height="5" fill="#F4EDDF"/><rect x="${x + 2}" y="${y + 2}" width="3" height="3" fill="#0B2029"/>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2 -2 29 29" shape-rendering="crispEdges" role="img" aria-label="Pairing QR code"><rect x="-2" y="-2" width="29" height="29" rx="3" fill="#0B2029"/><g fill="#F4EDDF">${rects.join("")}${finder(0, 0)}${finder(cells - 7, 0)}${finder(0, cells - 7)}</g></svg>`;
}

export function createFixtures(): Fixtures {
  const tracks = makeTracks();
  const trackByUri = new Map(tracks.map((t) => [t.uri, t]));
  const albums = albumSeeds.map((seed) => albumSummary(seed, tracks));
  const deviceId = "dev-studio-pc";
  const deviceName = "Studio PC";

  const playlistDefs: {
    id: string;
    name: string;
    description: string;
    owner: string;
    cover: string;
    owned: boolean;
    trackUris: string[];
    track_count?: number;
    public?: boolean;
    collaborative?: boolean;
  }[] = [
    {
      id: "pl-late-ferry",
      name: "Late Ferry",
      description: "Slow currents for the ride home. Built for the last crossing of the night.",
      owner: "Alex Mercer",
      cover: cover("mix-late-ferry"),
      owned: true,
      trackUris: ["t-blue-hour-radio", "t-velvet-static", "t-low-tide", "t-neon-orchard", "t-harbour-lights", "t-after-last-train"],
      public: false,
    },
    {
      id: "pl-deep-focus",
      name: "Deep Focus, Soft Edges",
      description: "Long tones and quiet detail for work that needs a long runway.",
      owner: "Alex Mercer",
      cover: cover("mix-deep-focus"),
      owned: true,
      trackUris: ["t-low-tide", "t-sea-glass", "t-after-last-train", "t-ferry-dawn", "t-half-light"],
      public: true,
    },
    {
      id: "pl-sunday-slow",
      name: "Sunday Slow",
      description: "Coffee, open windows, nowhere to be.",
      owner: "Alex Mercer",
      cover: cover("mix-sunday-slow"),
      owned: true,
      trackUris: ["t-after-last-train", "t-paper-lanterns", "t-signal-fires", "t-night-bus-home", "t-glasshouse"],
      public: false,
    },
    {
      id: "pl-fresh-currents",
      name: "Fresh Currents",
      description: "New arrivals, every Friday.",
      owner: "Alex Mercer",
      cover: cover("mix-currents"),
      owned: true,
      trackUris: ["t-neon-orchard", "t-blue-hour-radio", "t-midnight-postcard", "t-velvet-static", "t-slow-bloom"],
      public: true,
    },
    {
      id: "pl-harbour-radio",
      name: "Harbour Radio Picks",
      description: "Selections from the late show, chosen by the studio.",
      owner: "Harbour Radio",
      cover: cover("mix-harbour"),
      owned: false,
      trackUris: [],
      track_count: 38,
    },
    {
      id: "pl-after-hours",
      name: "After Hours at the Pier",
      description: "Sessions recorded live above the water.",
      owner: "Pier Sessions",
      cover: cover("mix-pier"),
      owned: false,
      trackUris: [],
      track_count: 24,
    },
  ];

  const playlists: PlaylistSummary[] = [];
  const playlistDetails = new Map<string, PlaylistDetail>();
  for (const def of playlistDefs) {
    const plTracks = def.trackUris
      .map((id) => trackByUri.get(`spotify:track:${id}`))
      .filter((t): t is Track => Boolean(t));
    const summary: PlaylistSummary = {
      id: def.id,
      uri: `spotify:playlist:${def.id}`,
      name: def.name,
      description: def.description,
      owner_name: def.owner,
      cover_url: def.cover,
      track_count: def.track_count ?? plTracks.length,
      public: Boolean(def.public),
      collaborative: Boolean(def.collaborative),
      owned: def.owned,
    };
    playlists.push(summary);
    playlistDetails.set(def.id, {
      playlist: summary,
      tracks: plTracks,
      items_available: def.owned,
      next_offset: null,
    });
  }

  const likedTrackUris = [
    "spotify:track:t-velvet-static",
    "spotify:track:t-harbour-lights",
    "spotify:track:t-blue-hour-radio",
    "spotify:track:t-after-last-train",
    "spotify:track:t-neon-orchard",
    "spotify:track:t-low-tide",
    "spotify:track:t-slow-bloom",
    "spotify:track:t-paper-lanterns",
  ];
  const savedAlbumUris = albums.slice(0, 5).map((a) => a.uri);
  const followedArtistUris = artistData.map((a) => a.uri);

  const devices: DeviceSummary[] = [
    { id: deviceId, name: deviceName, platform: "windows", online: true, is_current: true, created_at: now - 30 * 24 * 60 * MIN, last_seen_at: now },
    { id: "dev-iphone", name: "Alex's iPhone", platform: "ios", online: true, is_current: false, created_at: now - 12 * 24 * 60 * MIN, last_seen_at: now - 2 * MIN },
    { id: "dev-travel-laptop", name: "Travel Laptop", platform: "windows", online: false, is_current: false, created_at: now - 60 * 24 * 60 * MIN, last_seen_at: now - 6 * 24 * 60 * MIN },
  ];

  const connectDevices: ConnectDevice[] = [
    { id: "cn-soloist-pc", name: "Studio PC (Soloist)", device_type: "Computer", is_active: true, is_private_session: false, is_restricted: false, volume_percent: 72 },
    { id: "cn-iphone-spotify", name: "Alex's iPhone", device_type: "Smartphone", is_active: false, is_private_session: false, is_restricted: false, volume_percent: 62 },
    { id: "cn-kitchen-speaker", name: "Kitchen Speaker", device_type: "Speaker", is_active: false, is_private_session: false, is_restricted: false, volume_percent: 45 },
  ];

  const settings: HarmoniaSettings = {
    visualizer: { mode: "spectrum", palette: "lantern", sensitivity: 1.0, smoothing: 0.72, mirror: false },
    playback: { default_connect_device_id: "cn-iphone-spotify", launch_soloist_on_start: true, seek_step_ms: 15000, volume_step: 5 },
    appearance: { reduce_motion: false, rail_collapsed: false },
  };

  const soloist: SoloistStatus = {
    state: "running",
    device_name: deviceName,
    binary_path: "C:\\Users\\alex\\AppData\\Local\\Harmonia\\soloist.exe",
    api_key_set: true,
    ws_port: 51234,
    version: "1.8.0 · build 2026-11-28",
    expires_at: "2027-02-26",
    message: null,
  };

  const history: HistoryEntry[] = [
    ["t-velvet-static", 4],
    ["t-blue-hour-radio", 16],
    ["t-harbour-lights", 27],
    ["t-low-tide", 49],
    ["t-after-last-train", 66],
    ["t-neon-orchard", 95],
    ["t-sea-glass", 142],
    ["t-slow-bloom", 190],
  ].map(([id, mins], i) => {
    const t = tracks.find((x) => x.id === id)!;
    return {
      id: `hist-${i + 1}`,
      track: t,
      played_at: now - (mins as number) * MIN,
      owner_device_id: deviceId,
      owner_device_name: deviceName,
    };
  });

  return {
    artists: artistData,
    albums,
    tracks,
    playlists,
    playlistDetails,
    likedTrackUris,
    savedAlbumUris,
    followedArtistUris,
    devices,
    connectDevices,
    displayName: "Alex",
    account: { id: "acc-alex", display_name: "Alex Mercer", avatar_url: null, created_at: now - 90 * 24 * 60 * MIN },
    spotify: { id: "spotify-alex", display_name: "Alex Mercer", image_url: null, product: "premium" },
    localDeviceId: deviceId,
    localDeviceName: deviceName,
    settings,
    soloist,
    history,
    initialQueueUpcoming: ["spotify:track:t-blue-hour-radio", "spotify:track:t-harbour-lights", "spotify:track:t-neon-orchard", "spotify:track:t-low-tide"],
    initialQueuePrevious: ["spotify:track:t-after-last-train", "spotify:track:t-paper-lanterns"],
    initialTrackUri: "spotify:track:t-velvet-static",
    pairingSvg: makePseudoQrSvg("harmonia-preview"),
  };
}

