// Page illustrations, rendered at build time: isometric scenes of the replayed harness (Parity page) and the chunk
// column to explore (Protocol page). The scripts of docs/js/ only add interaction; without them, everything stays
// readable. Texts come from the dictionaries (i18n/<lang>.mjs, `illustrations`).

import { isoParts, isoScene } from './iso.mjs';

const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

// ── Harnais blocs/casse-terre-main-nue ─────────────────────────────────────────────────────────────────

/** La plateforme de pierre de la suite `blocs` autour de (2, 200, 0), vue de près : x de -2 à 4, z de -2 à 2. */
function platform() {
  const cubes = [];
  for (let x = -2; x <= 4; x++) for (let z = -2; z <= 2; z++) cubes.push({ block: 'stone', x, y: 0, z });
  return cubes;
}

const SCENES = {
  'parity-setup': {
    cubes: [...platform(), { block: 'dirt', x: 2, y: 1, z: 0 }],
  },
  'parity-break': {
    cubes: [...platform(), { block: 'dirt-cracked', x: 2, y: 1, z: 0 }],
  },
  'parity-after': {
    cubes: [...platform(), { block: 'dirt', x: 2.35, y: 1, z: 0.35, s: 0.3 }],
  },
};

/** A scene of the replayed harness, by name: <!-- iso: parity-setup -->. Its label is illustrations.scenes.<name>. */
export function isoFigure(tr, name) {
  const scene = SCENES[name];
  if (!scene) throw new Error(`illustrations.mjs: unknown scene "${name}"`);
  const label = esc(tr.t(`illustrations.scenes.${name}`));
  return isoScene({ id: `iso-${name}`, cubes: scene.cubes, size: 26, label, className: 'iso replay__scene' });
}

// ── Colonne de chunk ───────────────────────────────────────────────────────────────────────────────────

/**
 * Une colonne d'exemple, simplifiée : surface à y = 64, air au-dessus. Chaque entrée est un sous-chunk de 16 blocs de
 * haut, numéroté comme dans le jeu (de -4, y = -64, à 19, y = 304) ; `block` donne la texture du cube, `palette` les
 * états qu'il contient.
 */
const COLUMN = [
  { block: 'bedrock', palette: ['minecraft:bedrock', 'minecraft:deepslate', 'minecraft:tuff', 'minecraft:air'] },
  { block: 'deepslate', palette: ['minecraft:deepslate', 'minecraft:tuff', 'minecraft:air', 'minecraft:deepslate_iron_ore', 'minecraft:lava'] },
  { block: 'deepslate', palette: ['minecraft:deepslate', 'minecraft:air', 'minecraft:deepslate_copper_ore'] },
  { block: 'deepslate', palette: ['minecraft:deepslate', 'minecraft:stone', 'minecraft:air'] },
  { block: 'stone', palette: ['minecraft:stone', 'minecraft:deepslate', 'minecraft:granite', 'minecraft:air', 'minecraft:coal_ore', 'minecraft:iron_ore'] },
  { block: 'stone', palette: ['minecraft:stone', 'minecraft:andesite', 'minecraft:air', 'minecraft:coal_ore', 'minecraft:water'] },
  { block: 'stone', palette: ['minecraft:stone', 'minecraft:gravel', 'minecraft:air'] },
  { block: 'stone', palette: ['minecraft:stone', 'minecraft:dirt', 'minecraft:gravel'] },
  { block: 'grass', palette: ['minecraft:grass_block', 'minecraft:dirt', 'minecraft:stone', 'minecraft:short_grass', 'minecraft:air'] },
];
const TOP = 19;
/** Sous-chunks non vides de la colonne d'exemple : la limite de demande qu'enverrait BDS. */
const TOP_USEFUL = COLUMN.length;
const BOTTOM = -4;

/** Bits par bloc d'une palette, comme chunk_serializer.rs : 0 pour un seul état, sinon 1, 2, 3, 4, 5, 6, 8 ou 16. */
const bitsFor = (n) => (n <= 1 ? 0 : [1, 2, 3, 4, 5, 6, 8, 16].find((b) => 2 ** b >= n));

function subChunks() {
  const list = [];
  for (let index = BOTTOM; index <= TOP; index++) {
    const known = COLUMN[index - BOTTOM];
    const palette = known ? known.palette : ['minecraft:air'];
    const bits = bitsFor(palette.length);
    const words = bits ? Math.ceil(4096 / Math.floor(32 / bits)) : 0;
    list.push({ index, block: known?.block ?? null, palette, bits, bytes: words * 4, air: !known });
  }
  return list;
}

/** Isometric column of 24 sub-chunks, with the detail of each and how the client receives them. */
export function chunkExplorer(tr) {
  const t = (key, vars) => tr.t(`illustrations.chunk.${key}`, vars);
  const size = 24;
  const subs = subChunks();
  // Un sous-chunk d'air est un cube vide : on dessine son contour, pas de texture.
  const cubes = subs
    .filter((s) => !s.air)
    .map((s) => ({ block: s.block, x: 0, y: s.index - BOTTOM, z: 0, attrs: `class="chunk__cube" data-index="${s.index}"` }));
  const { defs, faces, bounds, screen } = isoParts({ id: 'chunk', cubes, size });
  // Contours des sous-chunks d'air, du bas vers le haut, et repères d'altitude tous les quatre sous-chunks.
  const outline = subs
    .filter((s) => s.air)
    .map((s) => {
      const y = s.index - BOTTOM;
      const p = (dx, dy, dz) => screen(dx, y + dy, dz).map((n) => Math.round(n * 10) / 10).join(',');
      const top = [p(0, 1, 0), p(1, 1, 0), p(1, 1, 1), p(0, 1, 1)].join(' ');
      const front = [p(0, 1, 1), p(1, 1, 1), p(1, 0, 1), p(0, 0, 1)].join(' ');
      const side = [p(1, 1, 1), p(1, 1, 0), p(1, 0, 0), p(1, 0, 1)].join(' ');
      return `<g class="chunk__cube chunk__cube--air" data-index="${s.index}"><polygon points="${top}"/><polygon points="${front}"/><polygon points="${side}"/></g>`;
    })
    .join('');
  const topY = screen(0, TOP - BOTTOM + 1, 0)[1];
  const minY = Math.min(bounds.minY, topY);
  const ticks = [];
  for (let index = BOTTOM; index <= TOP + 1; index += 4) {
    const [, sy] = screen(0, index - BOTTOM, 1);
    ticks.push(`<text class="chunk__tick" x="${Math.round(bounds.minX - 8)}" y="${Math.round(sy + 4)}" text-anchor="end">y ${index * 16}</text>`);
  }
  const left = bounds.minX - 62;
  const width = bounds.maxX + 8 - left;
  const height = bounds.maxY + 8 - (minY - 8);
  const svg = `<svg class="chunk__svg" viewBox="${Math.round(left)} ${Math.round(minY - 8)} ${Math.round(width)} ${Math.round(height)}" width="${Math.round(width)}" height="${Math.round(height)}" shape-rendering="crispEdges" role="img" aria-label="${esc(t('svgLabel'))}">
<defs>${defs}</defs>${ticks.join('')}<g class="chunk__air">${outline}</g>${faces}</svg>`;
  const data = esc(JSON.stringify(subs));
  return `<figure class="chunk" data-chunk="${data}">
<div class="chunk__view">${svg}</div>
<div class="chunk__side">
  <label class="chunk__pick" for="chunk-pick">${t('pick')} <output data-chunk-index>0</output></label>
  <input class="chunk__range" id="chunk-pick" type="range" min="${BOTTOM}" max="${TOP}" step="1" value="0" data-chunk-range>
  <div class="chunk__detail" data-chunk-detail aria-live="polite">
    ${tr.t('client.chunk.head', { index: 0, from: 0, to: 15, blocks: tr.count(4096) })}
  </div>
  <div class="chunk__send">
    <p class="chunk__send-title">${t('sendTitle')}</p>
    <div class="seg" role="group" aria-label="${esc(t('replayLabel'))}" hidden data-chunk-buttons>
      <button class="btn btn-sm" type="button" data-chunk-send="mcrs" aria-pressed="false">${t('asMcrs')}</button>
      <button class="btn btn-sm" type="button" data-chunk-send="bds" aria-pressed="false">${t('asBds')}</button>
    </div>
    <div class="chunk__lists">
      <div data-chunk-list="mcrs">
        <p class="chunk__list-title">MC-RS</p>
        <ol class="chunk__packets">
          <li data-at="0">${t('mcrsLevelChunk')}</li>
        </ol>
      </div>
      <div data-chunk-list="bds">
        <p class="chunk__list-title">BDS</p>
        <ol class="chunk__packets">
          <li data-at="0">${t('bdsLevelChunk', { top: TOP_USEFUL })}</li>
          <li data-at="1">${t('bdsRequest')}</li>
          <li data-at="2">${t('bdsSubChunk')}</li>
        </ol>
      </div>
    </div>
    <p class="chunk__volume">${t('volume')}</p>
  </div>
</div>
<figcaption>${t('caption')}</figcaption>
</figure>`;
}
