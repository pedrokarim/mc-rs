// Chiffres du dépôt, comptés à la construction : crates du workspace et lignes de Rust de chacune.
// Le code tiers recopié dans crates/vendor/ n'est pas compté.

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

export const REPO_NUMBERS = {
  'crates.count': String(CRATES.length),
  'crates.lines': `${(Math.round(CRATES.reduce((a, c) => a + c.lines, 0) / 1000) * 1000).toLocaleString('fr-FR')}`,
  ...Object.fromEntries(CRATES.map((c) => [`crate.${c.name}`, hundreds(c.lines)])),
};
