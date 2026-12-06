const shapes = {
  accounts: '<circle cx="12" cy="7" r="3.5"/><path d="M4 21v-1a6 6 0 0 1 6-6h4a6 6 0 0 1 6 6v1z"/>',
  play: '<circle cx="12" cy="12" r="9"/><path d="m10 8.5 5.5 3.5-5.5 3.5Z"/>',
  sessions: '<rect x="4.5" y="4" width="15" height="16" rx="3"/><path d="M8.5 9.5h7m-7 5h7"/>',
  live: '<rect x="3" y="3.5" width="18" height="13" rx="2.5"/><path d="M12 16.5v4m-4 0h8"/>',
  automation: '<path d="m13 2.5-8.5 11h6l-.5 8 9.5-11h-6z"/>',
  settings: '<path d="M3 7h7m4 0h7M10 4v6m-7 7h3m4 0h11M6 14v6"/>',
  search: '<circle cx="10.5" cy="10.5" r="6"/><path d="m15 15 5 5"/>',
  bell: '<path d="M18 8a6 6 0 0 0-12 0c0 7-2 8-2 8h16s-2-1-2-8m-8 11a2 2 0 0 0 4 0"/>',
  history: '<path d="M3 12a9 9 0 1 1 2 5.7M3 7v5h5m4-4v4l3 2"/>',
  catalog: '<rect x="4" y="4" width="6" height="6" rx="1.4"/><rect x="14" y="4" width="6" height="6" rx="1.4"/><rect x="4" y="14" width="6" height="6" rx="1.4"/><rect x="14" y="14" width="6" height="6" rx="1.4"/>',
  link: '<path d="m9 15 6-6m-7 3-2 2a3 3 0 0 0 4 4l3-3m-2-6 3-3a3 3 0 0 1 4 4l-2 2"/>',
  servers: '<rect x="4" y="4" width="16" height="6" rx="2"/><rect x="4" y="14" width="16" height="6" rx="2"/><path d="M8 7h.01M8 17h.01m4-10h4m-4 10h4"/>',
  friends: '<circle cx="9" cy="8" r="3"/><path d="M3 20v-2a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v2m3-6a4 4 0 0 1 3 4v2m-5-15a3 3 0 0 1 0 6"/>',
  palette: '<path d="M12 3a9 9 0 1 0 0 18h1a2 2 0 0 0 1.4-3.4 1.5 1.5 0 0 1 1.1-2.6H18a3 3 0 0 0 3-3 9 9 0 0 0-9-9Z"/><path d="M7.5 12h.01M10 8h.01m4.5 0h.01"/>',
  archive: '<rect x="4" y="4" width="16" height="5" rx="1.5"/><path d="M5 9v9a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9m-9 4h4"/>',
  bug: '<rect x="7.5" y="7" width="9" height="13" rx="4.5"/><path d="M9 7 6.5 4.5M15 7l2.5-2.5M4 9l3.5 2m9 0L20 9M4 14h3.5m9 0H20M4 19l3.5-2m9 0 3.5 2"/>',
  roblox: '<path fill="currentColor" stroke="none" fill-rule="evenodd" d="m5.5 1.5 17 4-4 17-17-4zM10 8.8l-1.2 5.3 5.3 1.2 1.2-5.3z"/>',
};

export type Icon = keyof typeof shapes;

export function icon(name: Icon) {
  return '<svg class="glyph" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">' +
    shapes[name] + '</svg>';
}
