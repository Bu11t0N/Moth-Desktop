// Geometry adapted from Bu11t0N/Moth, NewDesign.kt, drawMoth (GPL-3.0).
const wings = `<g class="hind-wing">
  <path d="M52 48C64 50 78 54 82 63C84 72 74 80 64 76C58 72 54 63 51 55Z"/>
  <path class="vein" d="M54 53L72 68"/>
</g><g class="fore-wing">
  <path d="M52 37C62 27 80 21 96 23C97 32 91 42 82 48C72 53 62 53 53 49Z"/>
  <path class="vein" d="M55 42L88 28"/>
</g>`;
export const moth = `<svg class="moth" viewBox="0 0 100 100" fill="currentColor" aria-hidden="true" stroke-linecap="round">
  ${wings}<g transform="translate(100 0) scale(-1 1)">${wings}</g>
  <g class="body-outline"><ellipse cx="50" cy="58" rx="4.6" ry="14"/><circle cx="50" cy="41" r="6"/></g>
  <circle cx="50" cy="33" r="3.6"/>
  <path d="M51.5 30.5Q55 21 65 17M48.5 30.5Q45 21 35 17" stroke="currentColor" stroke-width="2.2" fill="none"/>
</svg>`;

const paths = {
  home: '<path d="M3 11 12 3 21 11M5 10v10h5v-6h4v6h5V10"/>',
  servers:
    '<path d="M9 5h12M9 12h12M9 19h12"/><g fill="currentColor" stroke="none"><circle cx="4" cy="5" r="1.7"/><circle cx="4" cy="12" r="1.7"/><circle cx="4" cy="19" r="1.7"/></g>',
  activity: '<path d="M4 20v-6M10 20V4m6 16V9m5 11v-4" stroke-width="2.4"/>',
  settings:
    '<path d="m9.5 2-.7 2.4-2.2 1.3L4 5.2 1.8 9l1.8 1.9v2.2L1.8 15 4 18.8l2.6-.5 2.2 1.3.7 2.4h5l.7-2.4 2.2-1.3 2.6.5 2.2-3.8-1.8-1.9v-2.2L22.2 9 20 5.2l-2.6.5-2.2-1.3-.7-2.4Z"/><circle cx="12" cy="12" r="3.5"/>',
  diagnostics: '<path d="M2 12h5l3-9 4 18 3-9h5"/>',
  updates: '<path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"/>',
  about:
    '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7h.01" stroke-width="2"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  arrow: '<path d="m9 5 7 7-7 7"/>',
  shield:
    '<path d="m12 3 8 3v6c0 5-8 9-8 9s-8-4-8-9V6z"/><path d="m8 12 3 3 5-6"/>',
  quit: '<path d="M9 4H4v16h5m5-13 5 5-5 5m5-5H8"/>',
  speed: '<path d="M7 17V4M3 8l4-4 4 4m6-1v13m-4-4 4 4 4-4"/>',
  total: '<path d="M10 3a9 9 0 1 0 10.9 11H10ZM14 3v7h7a9 9 0 0 0-7-7Z"/>',
  time: '<circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2"/>',
  subscription:
    '<rect x="3" y="4" width="18" height="14" rx="2"/><path d="M3 9h18M7 14h5"/>',
  node: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c5.5 5 5.5 13 0 18-5.5-5-5.5-13 0-18Z"/>',
  power: '<path d="M12 2v10M6.5 5.5a9 9 0 1 0 11 0" stroke-width="2"/>',
  route:
    '<circle cx="5" cy="5" r="2"/><circle cx="19" cy="19" r="2"/><path d="M5 7v9a3.5 3.5 0 1 0 7 0V8a3.5 3.5 0 1 1 7 0v9"/>',
  backup:
    '<path d="M7 17H5.5a4 4 0 1 1 0-8A6.5 6.5 0 0 1 18 8a4.5 4.5 0 1 1 .5 9H17M12 12v9m-3-3 3 3 3-3"/>',
  appearance:
    '<path d="M12 3a9 9 0 1 0 0 18c4 0-.8-5.6 3.5-5.6 3.5 0 6-1.5 6-4.2C21.5 6.7 17 3 12 3Z"/><path stroke-width="2.8" d="M7 13h.001M8 9h.001M12 7h.001M16 9h.001"/>',
  startup:
    '<rect x="2" y="4" width="20" height="14" rx="2"/><path d="M8 21h8M10 8l5 3-5 3Z"/>',
  search: '<circle cx="10.5" cy="10.5" r="6.8"/><path d="m16 16 5 5"/>',
  filter: '<path d="M3 6h18M6 12h12m-9 6h6"/>',
  up: '<path d="M12 20V4M5 11l7-7 7 7"/>',
};
export type Icon = keyof typeof paths;
export const icon = (name: Icon) =>
  `<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name]}</svg>`;
