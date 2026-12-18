// Custom line icon set for Harmonia. No external icon font or package.
// All icons are 24x24, 1.7px rounded strokes, currentColor, optically balanced.

const P: Record<string, string> = {
  home: '<path d="M3.5 10.8 12 3.8l8.5 7v8.4a1.3 1.3 0 0 1-1.3 1.3H4.8a1.3 1.3 0 0 1-1.3-1.3z"/><path d="M9.3 20.5v-6.2h5.4v6.2"/>',
  search: '<circle cx="10.8" cy="10.8" r="6.7"/><path d="m15.8 15.8 4.7 4.7"/>',
  library: '<path d="M4 4.8h3.2v14.4H4zM10 4.8h3.2v14.4H10z"/><path d="m16.1 6.2 3.2-.9 3.2 13.6-3.1.8z" transform="translate(-1.2 -1.1)"/>',
  heart: '<path d="M12 20.2S3.6 15.4 3.6 9.1A4.6 4.6 0 0 1 12 6.5a4.6 4.6 0 0 1 8.4 2.6c0 6.3-8.4 11.1-8.4 11.1Z"/>',
  heartFilled: '<path d="M12 20.2S3.6 15.4 3.6 9.1A4.6 4.6 0 0 1 12 6.5a4.6 4.6 0 0 1 8.4 2.6c0 6.3-8.4 11.1-8.4 11.1Z" fill="currentColor"/>',
  devices: '<rect x="3" y="4.5" width="13" height="9.5" rx="1.6"/><path d="M7.5 18.2h4M9.5 14v4.2"/><rect x="16.5" y="9" width="4.6" height="10.5" rx="1.4" fill="var(--icon-bg, #0B2029)"/>',
  settings: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9M4 12h2M10 12h10"/><circle cx="15" cy="7" r="2.1"/><circle cx="9" cy="17" r="2.1"/><circle cx="8" cy="12" r="2.1"/>',
  chevronLeft: '<path d="m14.5 5.5-6.5 6.5 6.5 6.5"/>',
  chevronRight: '<path d="m9.5 5.5 6.5 6.5-6.5 6.5"/>',
  chevronDown: '<path d="m5.5 9.5 6.5 6.5 6.5-6.5"/>',
  chevronUp: '<path d="m5.5 14.5 6.5-6.5 6.5 6.5"/>',
  menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
  play: '<path d="M7.6 4.9v14.2L19.6 12z" fill="currentColor" stroke="none"/>',
  pause: '<rect x="6.4" y="4.8" width="3.8" height="14.4" rx="1" fill="currentColor" stroke="none"/><rect x="13.8" y="4.8" width="3.8" height="14.4" rx="1" fill="currentColor" stroke="none"/>',
  next: '<path d="M5 5.4v13.2L15.6 12z" fill="currentColor" stroke="none"/><rect x="17.3" y="5.2" width="2.2" height="13.6" rx="1" fill="currentColor" stroke="none"/>',
  prev: '<path d="M19 5.4v13.2L8.4 12z" fill="currentColor" stroke="none"/><rect x="4.5" y="5.2" width="2.2" height="13.6" rx="1" fill="currentColor" stroke="none"/>',
  shuffle: '<path d="M3.5 7h3.2c4.5 0 6.1 10 10.6 10h3.2M3.5 17h3.2c1.7 0 3-1.5 4.2-3.4M14 9.5c1-1.5 2-2.5 3.3-2.5h3.2"/><path d="m17.8 4.2 3 2.8-3 2.8M17.8 14.2l3 2.8-3 2.8"/>',
  repeat: '<path d="M4.5 11.2V9.4A3 3 0 0 1 7.5 6.4h11M15.7 3.5l3 2.9-3 2.9M19.5 12.8v1.8a3 3 0 0 1-3 3h-11M8.3 20.5l-3-2.9 3-2.9"/>',
  repeatOne: '<path d="M4.5 11.2V9.4A3 3 0 0 1 7.5 6.4h11M15.7 3.5l3 2.9-3 2.9M19.5 12.8v1.8a3 3 0 0 1-3 3h-11M8.3 20.5l-3-2.9 3-2.9"/><path d="M11.4 9.7 13 8.4v7.2"/>',
  volume: '<path d="M4 9.6v4.8h3.3l4.5 3.8V5.8L7.3 9.6z"/><path d="M15 9.2a4 4 0 0 1 0 5.6M17.6 6.7a7.6 7.6 0 0 1 0 10.6"/>',
  volumeMute: '<path d="M4 9.6v4.8h3.3l4.5 3.8V5.8L7.3 9.6z"/><path d="m15.5 9.5 4.8 5M20.3 9.5l-4.8 5"/>',
  queue: '<path d="M4 6.5h11M4 11h11M4 15.5h7"/><path d="M17 11.5v7.2"/><path d="m15 13.2 2-1.7 2 1.7" /><circle cx="16.8" cy="19" r="1.7" fill="currentColor" stroke="none"/><path d="M18.8 18.8v-7.3"/>',
  visualizer: '<path d="M4 14V10M7.2 17.5V6.5M10.4 14.8V9.2M13.6 19V5M16.8 15V9M20 12.6V11.4"/>',
  lyrics: '<path d="M4.5 5.5h15A1.5 1.5 0 0 1 21 7v8.5a1.5 1.5 0 0 1-1.5 1.5H11l-4.6 3.3V17H4.5A1.5 1.5 0 0 1 3 15.5V7a1.5 1.5 0 0 1 1.5-1.5Z"/><path d="M7.2 9.2h9.6M7.2 12.6h6.4"/>',
  expand: '<path d="M9 4.5H4.5V9M15 4.5h4.5V9M9 19.5H4.5V15M15 19.5h4.5V15"/>',
  collapse: '<path d="M4.5 9H9V4.5M19.5 9H15V4.5M4.5 15H9v4.5M19.5 15H15v4.5"/>',
  more: '<circle cx="5.5" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.3" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.3" fill="currentColor" stroke="none"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  x: '<path d="m6 6 12 12M18 6 6 18"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 6.8"/>',
  link: '<path d="M10.2 13.8a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1.4 1.4"/><path d="M13.8 10.2a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1.4-1.4"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  monitor: '<rect x="3.2" y="4.6" width="17.6" height="11.8" rx="2"/><path d="M8.5 20h7M12 16.4V20"/>',
  phone: '<rect x="7" y="2.8" width="10" height="18.4" rx="2.4"/><path d="M10.8 5.4h2.4M11 18h2"/>',
  speaker: '<rect x="6" y="2.8" width="12" height="18.4" rx="2.4"/><circle cx="12" cy="14.4" r="3.2"/><circle cx="12" cy="7.3" r="1" fill="currentColor" stroke="none"/>',
  tablet: '<rect x="4" y="2.8" width="16" height="18.4" rx="2.2"/><path d="M10.5 18h3"/>',
  wifi: '<path d="M3.5 9.4a12.6 12.6 0 0 1 17 0M6.6 12.7a8.2 8.2 0 0 1 10.8 0M9.6 15.9a3.7 3.7 0 0 1 4.8 0"/><circle cx="12" cy="19" r="1.1" fill="currentColor" stroke="none"/>',
  wifiOff: '<path d="M4 4l16 16M8.2 9.6a12 12 0 0 1 11.7-.3M7 12.8a8 8 0 0 1 3.1-1.7M14 12a8 8 0 0 1 3.4 1.1M10 16.1a3.7 3.7 0 0 1 4 0"/><circle cx="12" cy="19" r="1.1" fill="currentColor" stroke="none"/>',
  refresh: '<path d="M19.5 8.5A8.2 8.2 0 1 0 20 14"/><path d="M19.8 4.2v4.6h-4.6"/>',
  trash: '<path d="M4.5 7h15M9.5 7V4.6h5V7M6.5 7l.9 12.2a1.5 1.5 0 0 0 1.5 1.3h6.2a1.5 1.5 0 0 0 1.5-1.3L17.5 7M10 10.6v6M14 10.6v6"/>',
  edit: '<path d="m14.2 5.2 4.6 4.6M5 19l1.2-5.2L16.8 3.2a1.6 1.6 0 0 1 2.3 0l1.7 1.7a1.6 1.6 0 0 1 0 2.3L10.2 17.8z"/>',
  external: '<path d="M13.5 5H19v5.5M19 5l-8.4 8.4M9 6.5H6.2A1.7 1.7 0 0 0 4.5 8.2v9.6a1.7 1.7 0 0 0 1.7 1.7h9.6a1.7 1.7 0 0 0 1.7-1.7V15"/>',
  info: '<circle cx="12" cy="12" r="8.6"/><path d="M12 11v5M12 7.8v.4"/>',
  alert: '<path d="M12 3.8 21.2 19.4H2.8z"/><path d="M12 9.4v4.5M12 16.7v.3"/>',
  music: '<path d="M9 17.5V6l10-2.2v11.4"/><circle cx="6.6" cy="17.8" r="2.6"/><circle cx="16.6" cy="15.5" r="2.6"/>',
  clock: '<circle cx="12" cy="12" r="8.6"/><path d="M12 7.2V12l3.2 2"/>',
  user: '<circle cx="12" cy="8.2" r="3.8"/><path d="M4.6 20.2c.8-3.5 3.6-5.6 7.4-5.6s6.6 2.1 7.4 5.6"/>',
  logout: '<path d="M10 4.5H6.2A1.7 1.7 0 0 0 4.5 6.2v11.6a1.7 1.7 0 0 0 1.7 1.7H10M9.5 12h10M16 8.6l3.4 3.4-3.4 3.4"/>',
  qr: '<rect x="3.5" y="3.5" width="6.5" height="6.5" rx="1"/><rect x="14" y="3.5" width="6.5" height="6.5" rx="1"/><rect x="3.5" y="14" width="6.5" height="6.5" rx="1"/><path d="M14 14h2.5v2.5H14zM18 14h2.5M14 18v2.5h3M20.5 18v2.5h-1.5M6.5 6.5h.5M17 6.5h.5M6.5 17h.5"/>',
  cast: '<path d="M3.5 18.5h.2M3.5 12.8a7.7 7.7 0 0 1 7.7 7.7M3.5 8.2A12.3 12.3 0 0 1 15.8 20.5"/><path d="M3.5 5.2h17v9.5"/>',
  arrowUp: '<path d="M12 19V5M6.5 10.5 12 5l5.5 5.5"/>',
  arrowDown: '<path d="M12 5v14M6.5 13.5 12 19l5.5-5.5"/>',
  arrowRight: '<path d="M5 12h14M13.5 6.5 19 12l-5.5 5.5"/>',
  folderPlus: '<path d="M3.5 7.2A1.7 1.7 0 0 1 5.2 5.5h4l2 2.3h7.6a1.7 1.7 0 0 1 1.7 1.7v8.8a1.7 1.7 0 0 1-1.7 1.7H5.2a1.7 1.7 0 0 1-1.7-1.7z"/><path d="M12 11v5M9.5 13.5h5"/>',
  listPlus: '<path d="M4 6.5h10M4 11.5h8M4 16.5h6M17 9.5v8M13 13.5h8"/>',
  grip: '<circle cx="9" cy="6" r="1.1" fill="currentColor" stroke="none"/><circle cx="15" cy="6" r="1.1" fill="currentColor" stroke="none"/><circle cx="9" cy="12" r="1.1" fill="currentColor" stroke="none"/><circle cx="15" cy="12" r="1.1" fill="currentColor" stroke="none"/><circle cx="9" cy="18" r="1.1" fill="currentColor" stroke="none"/><circle cx="15" cy="18" r="1.1" fill="currentColor" stroke="none"/>',
  sliders: '<path d="M4 7h8M16 7h4M4 17h4M12 17h8"/><circle cx="14" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>',
  sparkles: '<path d="M12 3.5c.6 4.2 2.3 6 6.5 6.5-4.2.6-5.9 2.3-6.5 6.5-.6-4.2-2.3-5.9-6.5-6.5 4.2-.5 5.9-2.3 6.5-6.5ZM18.5 15.5c.3 2 1.1 2.8 3 3-1.9.3-2.7 1.1-3 3-.3-1.9-1.1-2.7-3-3 1.9-.2 2.7-1 3-3Z"/>',
  radio: '<circle cx="12" cy="12" r="2.2"/><path d="M7.4 7.4a6.5 6.5 0 0 0 0 9.2M16.6 7.4a6.5 6.5 0 0 1 0 9.2M4.5 4.5a10.6 10.6 0 0 0 0 15M19.5 4.5a10.6 10.6 0 0 1 0 15"/>',
  waveform: '<path d="M3 12h2M7 8v8M11 4.5v15M15 7v10M19 10v4M21 12h0"/>',
  disc: '<circle cx="12" cy="12" r="8.6"/><circle cx="12" cy="12" r="2.2"/><path d="M12 3.4v3M12 17.6v3"/>',
  clockHistory: '<path d="M4.4 7.5V3.6M4.4 3.6h3.9"/><path d="M4.8 6.6A8.6 8.6 0 1 1 3.5 13"/><path d="M12 7.6V12l3 1.8"/>',
  key: '<circle cx="8" cy="15" r="4"/><path d="m11 12 8-8M16 7l2.2 2.2M18.6 4.4 21 6.8"/>',
  eye: '<path d="M2.8 12S6.3 5.8 12 5.8 21.2 12 21.2 12 17.7 18.2 12 18.2 2.8 12 2.8 12Z"/><circle cx="12" cy="12" r="2.7"/>',
  eyeOff: '<path d="M4 4l16 16M9.5 9.7A2.9 2.9 0 0 0 12 14.9c.6 0 1.2-.2 1.7-.5M6.2 6.8C4 8.3 2.8 12 2.8 12s3.5 6.2 9.2 6.2c1.6 0 3-.5 4.2-1.1M10.2 5.9c.6-.1 1.2-.2 1.8-.2 5.7 0 9.2 6.3 9.2 6.3s-.9 1.7-2.6 3.3"/>',
};

export function icon(name: string, className = "", size = 20): string {
  const path = P[name] ?? P.music;
  return `<svg class="icon ${className}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">${path}</svg>`;
}

export const brandMark = (size = 28): string => `<svg class="brand-mark" width="${size}" height="${size}" viewBox="0 0 64 64" aria-hidden="true" focusable="false">
  <defs>
    <radialGradient id="bm-g" cx="50%" cy="58%" r="65%">
      <stop offset="0" stop-color="#18404C"/><stop offset=".6" stop-color="#0B2029"/><stop offset="1" stop-color="#06141B"/>
    </radialGradient>
    <clipPath id="bm-c"><circle cx="32" cy="32" r="17"/></clipPath>
  </defs>
  <rect width="64" height="64" rx="15" fill="url(#bm-g)"/>
  <circle cx="32" cy="32" r="21" fill="none" stroke="#F3C969" stroke-width="2.6"/>
  <circle cx="32" cy="32" r="17" fill="none" stroke="#F4EDDF" stroke-opacity=".22" stroke-width=".8"/>
  <g clip-path="url(#bm-c)" fill="none" stroke-linecap="round" stroke-width="2.4">
    <path d="M14 27.5 C19 22.5 24 32.5 29 27.5 S39 22.5 44 27.5 S49 30 50 28.5" stroke="#62E0CF"/>
    <path d="M14 33 C19 28 24 38 29 33 S39 28 44 33 S49 36 50 34.5" stroke="#F4EDDF"/>
    <path d="M14 38.5 C19 33.5 24 43.5 29 38.5 S39 33.5 44 38.5 S49 42 50 40" stroke="#FF7E6B"/>
  </g>
</svg>`;
