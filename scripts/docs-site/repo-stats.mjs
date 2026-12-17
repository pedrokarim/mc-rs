// Chiffres du dépôt, comptés à la construction : crates du workspace et lignes de Rust de chacune, recettes et
// objets lâchés relevés sur BDS. Le code tiers recopié dans crates/vendor/ n'est pas compté.

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');

/** Membres du workspace qui sont dans crates/, d'après le Cargo.toml racine. */
const members = [...readFileSync(join(repo, 'Cargo.toml'), 'utf8').matchAll(/"crates\/([\w-]+)"/g)].map((m) => m[1]);

function rustLines(dir) {
  let lines = 0;
  for (const entry of readdirSync(dir)) {
    if (entry === 'target') continue;
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) lines += rustLines(path);
    else if (entry.endsWith('.rs')) lines += readFileSync(path, 'utf8').split('\n').length - 1;
  }
  return lines;
}

/** Lignes de Rust par crate, de la plus grosse à la plus petite. */
export const CRATES = members.map((name) => ({ name, lines: rustLines(join(repo, 'crates', name)) })).sort((a, b) => b.lines - a.lines);

/** Arrondi à la centaine, écrit à la française. */
const hundreds = (n) => (Math.round(n / 100) * 100).toLocaleString('fr-FR');

const data = (rel) => JSON.parse(readFileSync(join(repo, 'crates', 'mc-rs-server', 'data', rel), 'utf8'));

/** Recettes envoyées par BDS, rangées par scripts/import_bds_recipes.py. */
const recipes = data('recipes/bds.json');
const COOKING = new Set(['furnace', 'blast_furnace', 'smoker', 'campfire', 'soul_campfire']);
const recipeTotal = ['shaped', 'shapeless', 'user_data_shapeless', 'multi', 'smithing_transform', 'smithing_trim'].reduce((a, k) => a + recipes[k].length, 0);
const cooking = recipes.shapeless.filter((r) => COOKING.has(r.block)).length;
const smithing = recipes.smithing_transform.length + recipes.smithing_trim.length;
const mixes = recipes.potion_mixes.length + recipes.container_mixes.length;

/** Objets lâchés : un rang de table par état de la palette, -1 pour un état que BDS n'a pas donné. */
const drops = data('block_drops_bds.json');
const fr = (n) => n.toLocaleString('fr-FR');

export const REPO_NUMBERS = {
  'recipes.total': fr(recipeTotal),
  'recipes.cooking': fr(cooking),
  'recipes.smithing': fr(smithing),
  'recipes.mixes': fr(mixes),
  'recipes.bds': recipes.source.bds_version,
  'drops.observed': fr(drops.states.filter((t) => t !== -1).length),
  'drops.states': fr(drops.states.length),
  'drops.bds': drops.source.bds,
  'crates.count': String(CRATES.length),
  'crates.lines': `${(Math.round(CRATES.reduce((a, c) => a + c.lines, 0) / 1000) * 1000).toLocaleString('fr-FR')}`,
  ...Object.fromEntries(CRATES.map((c) => [`crate.${c.name}`, hundreds(c.lines)])),
};
