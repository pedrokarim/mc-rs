// Repository numbers, counted at build time: workspace crates and the Rust lines of each, recipes and block drops
// captured on BDS. Third-party code copied into crates/vendor/ is not counted.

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
/** Numbers for the page text ({{n.key}}), written in the language of `tr` (i18n.mjs). */
export const repoNumbers = (tr) => ({
  'recipes.total': tr.count(recipeTotal),
  'recipes.cooking': tr.count(cooking),
  'recipes.smithing': tr.count(smithing),
  'recipes.mixes': tr.count(mixes),
  'recipes.bds': recipes.source.bds_version,
  'drops.observed': tr.count(drops.states.filter((t) => t !== -1).length),
  'drops.states': tr.count(drops.states.length),
  'drops.bds': drops.source.bds,
  'crates.count': String(CRATES.length),
  'crates.lines': tr.count(Math.round(CRATES.reduce((a, c) => a + c.lines, 0) / 1000) * 1000),
  // Rounded to the hundred.
  ...Object.fromEntries(CRATES.map((c) => [`crate.${c.name}`, tr.count(Math.round(c.lines / 100) * 100)])),
});
