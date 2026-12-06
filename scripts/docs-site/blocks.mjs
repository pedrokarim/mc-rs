// Blocs du jeu en 8 × 8 pixels, dessinés pour la documentation (pas les textures de Mojang) : chaque barre
// d'avancement se construit avec le bloc de son domaine, et la frise de la feuille de route avec des lampes.
// Une grille de 8 lignes de 8 caractères ; chaque caractère est une couleur de la palette du bloc.

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export const BLOCKS = {
  grass: {
    title: 'Bloc d\'herbe',
    palette: { G: '#5fa833', g: '#3f7d22', D: '#8a5a36', d: '#6b4226' },
    rows: ['GGGGGGGG', 'GgGGgGGg', 'gDgDDgDg', 'DDDdDDDD', 'DdDDDDdD', 'DDDDdDDD', 'DDdDDDDd', 'dDDDDdDD'],
  },
  log: {
    title: 'Bûche de chêne',
    palette: { B: '#7a5a35', b: '#4e3920', L: '#94703f' },
    rows: ['BbLBBbLB', 'BbLBBbBB', 'BbBBBbLB', 'BbLBbbLB', 'BbLBBbLB', 'BbBBBbLB', 'BbLBBbBB', 'BbLBBbLB'],
  },
  command: {
    title: 'Bloc de commande',
    palette: { O: '#b9773b', g: '#8a5a2c', S: '#a8a8a8', s: '#6f6f6f' },
    rows: ['OOOOOOOO', 'OggggggO', 'OgSSSSgO', 'OgSssSgO', 'OgSssSgO', 'OgSSSSgO', 'OggggggO', 'OOOOOOOO'],
  },
  bookshelf: {
    title: 'Bibliothèque',
    palette: { W: '#a7834e', w: '#7a5c33', R: '#9c2f2f', B: '#2f4f9c', G: '#3f7f3f', r: '#6b2020', Y: '#c9a64a' },
    rows: ['WWWWWWWW', 'wRBGrYBw', 'wRBGrYBw', 'WWWWWWWW', 'wGYrBRGw', 'wGYrBRGw', 'WWWWWWWW', 'wwwwwwww'],
  },
  furnace: {
    title: 'Four allumé',
    palette: { S: '#8f8f8f', s: '#6e6e6e', K: '#2e2e2e', k: '#3d3d3d', F: '#e8862a', f: '#ffcf4a' },
    rows: ['SSSSSSSS', 'SsSSsSSs', 'SKKKKKKS', 'SKkkkkKS', 'SKFfFfKS', 'SKKKKKKS', 'SsSSSsSS', 'SSSSSSSS'],
  },
  chest: {
    title: 'Coffre',
    palette: { C: '#6b4a22', c: '#a97a3a', K: '#4a3216', L: '#c9c9c9' },
    rows: ['CCCCCCCC', 'CccccccC', 'CccccccC', 'KKKLLKKK', 'CccLLccC', 'CccccccC', 'CccccccC', 'CCCCCCCC'],
  },
  redstone: {
    title: 'Bloc de redstone',
    palette: { R: '#b3200f', r: '#8a1508', h: '#e0452f' },
    rows: ['RRrRRRrR', 'RhRRRhRR', 'rRRrRRRr', 'RRhRRrRR', 'RrRRhRRh', 'hRRrRRrR', 'RRrRRhRR', 'RhRRrRRr'],
  },
  water: {
    title: 'Eau',
    palette: { w: '#3f66d6', W: '#6f93ee' },
    rows: ['wwwwwwww', 'wWWwwwww', 'wwwwwWWw', 'wwwwwwww', 'wwWWwwww', 'wwwwwwWW', 'Wwwwwwww', 'wwwwWWww'],
  },
  netherrack: {
    title: 'Netherrack',
    palette: { n: '#6e2626', N: '#8c3434', k: '#4f1a1a' },
    rows: ['nNnnknNn', 'knnNnnnk', 'nnkNnnNn', 'NnnnkNnn', 'nkNnnnkN', 'nnnNknnn', 'kNnnnNnk', 'nnkNnnNn'],
  },
  endstone: {
    title: 'Pierre de l\'End',
    palette: { e: '#dbdea0', E: '#c4c784', h: '#efeebb' },
    rows: ['eeEeeheE', 'heeeEeee', 'eEeheeEe', 'eeeeeEeh', 'EeheEeee', 'eeeeeeEe', 'eheEeheE', 'Eeeeeeee'],
  },
  stonebricks: {
    title: 'Pierres taillées',
    palette: { L: '#a2a2a2', S: '#8a8a8a', D: '#5e5e5e' },
    rows: ['LLLLLLLD', 'LSSSSSSD', 'LSSSSSSD', 'DDDDDDDD', 'LLLDLLLL', 'SSSDSSSS', 'SSSDSSSS', 'DDDDDDDD'],
  },
  'lamp-on': {
    title: 'Lampe de redstone allumée',
    palette: { F: '#7a4a1f', M: '#ffc95c', H: '#fff2c4', O: '#e08a2c' },
    rows: ['FFFFFFFF', 'FHMMHMMF', 'FMMMMMMF', 'FMMOMMOF', 'FHMMHMMF', 'FMMMMMMF', 'FMMOMMOF', 'FFFFFFFF'],
  },
  'lamp-off': {
    title: 'Lampe de redstone éteinte',
    palette: { F: '#2b1a10', M: '#5a3b2a', H: '#6e4b37', O: '#3e2819' },
    rows: ['FFFFFFFF', 'FHMMHMMF', 'FMMMMMMF', 'FMMOMMOF', 'FHMMHMMF', 'FMMMMMMF', 'FMMOMMOF', 'FFFFFFFF'],
  },
};

/** Les pixels du bloc, en rectangles : une suite de pixels de même couleur sur une ligne fait un seul rectangle. */
function pixels(name) {
  const { palette, rows } = BLOCKS[name];
  let out = '';
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; ) {
      let end = x + 1;
      while (end < row.length && row[end] === row[x]) end++;
      out += `<rect x="${x}" y="${y}" width="${end - x}" height="1" fill="${palette[row[x]]}"/>`;
      x = end;
    }
  });
  return out;
}

/** Le bloc en SVG à poser dans une page ; décoratif, le texte voisin dit ce qu'il montre. */
export function blockSvg(name, className = '') {
  return `<svg class="${className}" viewBox="0 0 8 8" shape-rendering="crispEdges" aria-hidden="true">${pixels(name)}</svg>`;
}

/** Écrit un fichier SVG par bloc dans `dir`, pour les barres qui les répètent en image de fond. */
export function writeBlockFiles(dir) {
  mkdirSync(dir, { recursive: true });
  for (const name of Object.keys(BLOCKS)) {
    writeFileSync(
      join(dir, `${name}.svg`),
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" width="8" height="8" shape-rendering="crispEdges">${pixels(name)}</svg>\n`,
    );
  }
}
