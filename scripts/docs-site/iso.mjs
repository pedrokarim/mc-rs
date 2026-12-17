// Blocs en vue isométrique, faits des textures 8 × 8 de blocks.mjs : chaque face est la texture du bloc posée par
// une matrice, puis assombrie selon son côté. Rien n'est repris des textures de Mojang.
//
// Repère du jeu : X vers la droite et le bas de l'écran, Z vers la gauche et le bas, Y vers le haut. On voit le
// dessus, la face +Z (à gauche) et la face +X (à droite) ; les cubes se dessinent du plus loin au plus proche.

import { BLOCKS } from './blocks.mjs';

const COS30 = Math.cos(Math.PI / 6);
const round = (n) => Math.round(n * 100) / 100;

/** Pixels d'un bloc en rectangles d'une ligne, comme dans blocks.mjs. */
function texture(name) {
  const block = BLOCKS[name];
  if (!block) throw new Error(`iso.mjs : bloc « ${name} » absent de blocks.mjs`);
  // Fond un peu plus grand que la face : il bouche le joint d'un demi-pixel entre deux cubes voisins.
  let out = `<rect x="-0.08" y="-0.08" width="8.16" height="8.16" fill="${block.palette[block.rows[0][0]]}"/>`;
  block.rows.forEach((row, y) => {
    for (let x = 0; x < row.length; ) {
      let end = x + 1;
      while (end < row.length && row[end] === row[x]) end++;
      out += `<rect x="${x}" y="${y}" width="${end - x}" height="1" fill="${block.palette[row[x]]}"/>`;
      x = end;
    }
  });
  return out;
}

/** Ombre de chaque face : le dessus garde sa couleur, la gauche et la droite s'assombrissent. */
const SHADE = { top: 0, left: 0.22, right: 0.42 };

/** Définitions à mettre une fois par SVG : une texture par bloc et par face. */
function defs(prefix, names) {
  return names
    .map((name) =>
      Object.entries(SHADE)
        .map(
          ([face, shade]) =>
            `<g id="${prefix}-${name}-${face}">${texture(name)}${shade ? `<rect x="-0.08" y="-0.08" width="8.16" height="8.16" fill="#000" opacity="${shade}"/>` : ''}</g>`,
        )
        .join(''),
    )
    .join('');
}

/**
 * Les morceaux d'un SVG isométrique : définitions, faces et bornes. `cubes` : { block, x, y, z, s, attrs } (s, taille
 * relative, 1 par défaut ; un objet au sol est un petit cube ; attrs, attributs du groupe du cube). `size` : arête
 * d'un cube en pixels. `id` préfixe les définitions, unique dans la page.
 */
export function isoParts({ id, cubes, size = 32 }) {
  const cx = size * COS30;
  const cy = size / 2;
  const screen = (x, y, z) => [(x - z) * cx, (x + z) * cy - y * size];
  const sorted = [...cubes].sort((a, b) => a.x + a.y + a.z - (b.x + b.y + b.z));
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  const faces = sorted
    .map((c) => {
      const s = c.s ?? 1;
      const k = s / 8;
      const [tx, ty] = screen(c.x, c.y + s, c.z);
      const [lx, ly] = screen(c.x, c.y + s, c.z + s);
      const [rx, ry] = screen(c.x + s, c.y + s, c.z + s);
      for (const dx of [0, s]) {
        for (const dy of [0, s]) {
          for (const dz of [0, s]) {
            const [px, py] = screen(c.x + dx, c.y + dy, c.z + dz);
            minX = Math.min(minX, px);
            maxX = Math.max(maxX, px);
            minY = Math.min(minY, py);
            maxY = Math.max(maxY, py);
          }
        }
      }
      const ref = (face) => `#${id}-${c.block}-${face}`;
      const m = (a, b, cc, d, e, f) => `matrix(${round(a)} ${round(b)} ${round(cc)} ${round(d)} ${round(e)} ${round(f)})`;
      const attrs = c.attrs ? ` ${c.attrs}` : '';
      return `<g${attrs}><use href="${ref('top')}" transform="${m(cx * k, cy * k, -cx * k, cy * k, tx, ty)}"/><use href="${ref('left')}" transform="${m(cx * k, cy * k, 0, size * k, lx, ly)}"/><use href="${ref('right')}" transform="${m(cx * k, -cy * k, 0, size * k, rx, ry)}"/></g>`;
    })
    .join('');
  const names = [...new Set(cubes.map((c) => c.block))];
  return { defs: defs(id, names), faces, bounds: { minX, minY, maxX, maxY }, screen };
}

/** Un SVG isométrique complet, cadré sur ses cubes. */
export function isoScene({ id, cubes, size = 32, pad = 4, label, className = 'iso' }) {
  const { defs: d, faces, bounds } = isoParts({ id, cubes, size });
  const { minX, minY, maxX, maxY } = bounds;
  const vb = [round(minX - pad), round(minY - pad), round(maxX - minX + 2 * pad), round(maxY - minY + 2 * pad)];
  const a11y = label ? `role="img" aria-label="${label}"` : 'aria-hidden="true"';
  return `<svg class="${className}" viewBox="${vb.join(' ')}" width="${vb[2]}" height="${vb[3]}" shape-rendering="crispEdges" ${a11y}><defs>${d}</defs>${faces}</svg>`;
}
