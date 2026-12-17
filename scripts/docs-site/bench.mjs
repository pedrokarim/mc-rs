// Résultats du banc de parité, lus dans les rapports versionnés du dépôt : rien n'est recopié à la main.
//
// Sources, dans l'ordre où elles sont lues :
//   - le bloc écrit par `bds-capture parity` dans dev-docs/38-PARITE-BDS.md (les suites du lancement complet) ;
//   - le tableau « Résultats » de la partie de survie, dans le même document ;
//   - les rapports dev-docs/inventaire/banc-*.md, écrits par `bds-capture parity -report` pour une passe ciblée ;
//   - les relevés par élément de dev-docs/inventaire/ : blocs-masse.json, butin.json, echanges.json.
//
// Une suite peut apparaître dans plusieurs rapports. Seul compte un lancement complet (autant de harnais que le
// fichier de la suite dans scripts/dev/bds_capture/harnesses/), et parmi eux le plus récent. La date d'un résultat
// est celle du dernier commit qui a touché ses lignes (git blame) : le bloc du document 38 garde ainsi la date de
// chaque suite, même quand le reste du document change tous les jours.

import { readFileSync, readdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
const PARITY_DOC = 'dev-docs/38-PARITE-BDS.md';
const INVENTORY_DIR = 'dev-docs/inventaire';
const HARNESS_DIR = 'scripts/dev/bds_capture/harnesses';

const read = (rel) => readFileSync(join(repo, rel), 'utf8');
const readJson = (rel) => JSON.parse(read(rel));

// ── Harnais de chaque suite ────────────────────────────────────────────────────────────────────────────

/** Nombre de harnais, description et fichier de chaque suite, d'après les fichiers du banc. */
export const SUITES = Object.fromEntries(
  readdirSync(join(repo, HARNESS_DIR))
    .filter((f) => f.endsWith('.json'))
    .map((file) => {
      const data = readJson(`${HARNESS_DIR}/${file}`);
      return [data.suite, { file, count: data.harnesses.length, description: data.description ?? '' }];
    }),
);

// ── Dates par git blame ────────────────────────────────────────────────────────────────────────────────

/** Date (AAAA-MM-JJ) du commit le plus récent parmi les lignes first..last du fichier, ou null sans git. */
function blameDate(rel, first, last) {
  try {
    const out = execFileSync('git', ['blame', '--line-porcelain', '-L', `${first},${last}`, '--', rel], {
      cwd: repo,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    });
    const times = [...out.matchAll(/^committer-time (\d+)$/gm)].map((m) => Number(m[1]));
    if (!times.length) return null;
    return new Date(Math.max(...times) * 1000).toISOString().slice(0, 10);
  } catch {
    return null;
  }
}

const lineOf = (text, index) => text.slice(0, index).split('\n').length;

// ── Lecture des rapports ───────────────────────────────────────────────────────────────────────────────

/** Résultats par suite dans un bloc écrit par `bds-capture parity`, avec la liste des harnais et leurs écarts. */
function parseReport(rel) {
  const text = read(rel);
  const start = text.indexOf('<!-- parity:début');
  if (start < 0) return [];
  const results = [];
  const re = /### Suite `([^`]+)`([\s\S]*?)(?=### Suite|<!-- parity:fin|$)/g;
  re.lastIndex = start;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    const harnesses = [...m[2].matchAll(/^\| `([^`]+)` \| [^|]+ \| ([^|]+) \|(.*)\|\s*$/gm)].map((r) => ({
      name: r[1],
      ok: r[2].includes('réussi'),
      gap: r[3].trim(),
    }));
    const first = lineOf(text, m.index);
    const last = lineOf(text, m.index + m[0].length) - 1;
    results.push({
      suite: m[1],
      ok: harnesses.filter((h) => h.ok).length,
      total: harnesses.length,
      harnesses,
      source: rel,
      date: blameDate(rel, first, Math.max(first, last)),
    });
  }
  return results;
}

/** Tableau « Résultats » de la partie de survie : une ligne par suite, datée par sa propre ligne. */
function parseSurvivalTable() {
  const text = read(PARITY_DOC);
  const from = text.indexOf('### Résultats');
  const to = text.indexOf('## État', from);
  if (from < 0 || to < 0) throw new Error(`${PARITY_DOC} : tableau des résultats de survie introuvable`);
  const results = [];
  const re = /^\| `([\w-]+)` \| (\d+) \/ (\d+) \|/gm;
  re.lastIndex = from;
  for (let m = re.exec(text); m && m.index < to; m = re.exec(text)) {
    const line = lineOf(text, m.index);
    results.push({ suite: m[1], ok: Number(m[2]), total: Number(m[3]), harnesses: null, source: PARITY_DOC, date: blameDate(PARITY_DOC, line, line) });
  }
  return results;
}

const reportFiles = [
  PARITY_DOC,
  ...readdirSync(join(repo, INVENTORY_DIR))
    .filter((f) => /^banc-.*\.md$/.test(f))
    .sort()
    .map((f) => `${INVENTORY_DIR}/${f}`),
];

const allResults = [...reportFiles.flatMap(parseReport), ...parseSurvivalTable()];

/** Le dernier lancement complet de chaque suite. Une suite sans lancement complet versionné n'a pas d'entrée. */
export const RESULTS = (() => {
  const best = {};
  for (const r of allResults) {
    const suite = SUITES[r.suite];
    if (!suite || r.total !== suite.count) continue;
    const prev = best[r.suite];
    if (!prev || (r.date ?? '') >= (prev.date ?? '')) best[r.suite] = r;
  }
  return best;
})();

/** Suites du banc sans lancement complet dans un rapport versionné. */
export const UNREPORTED = Object.keys(SUITES)
  .filter((s) => !RESULTS[s])
  .sort();

/** Somme des résultats de plusieurs suites ; les suites sans résultat sont ignorées et rendues à part. */
export function sumSuites(names) {
  const found = names.filter((n) => RESULTS[n]);
  const ok = found.reduce((a, n) => a + RESULTS[n].ok, 0);
  const total = found.reduce((a, n) => a + RESULTS[n].total, 0);
  const dates = found.map((n) => RESULTS[n].date).filter(Boolean).sort();
  return { ok, total, suites: found, missing: names.filter((n) => !RESULTS[n]), from: dates[0] ?? null, to: dates.at(-1) ?? null };
}

/** Tous les lancements complets retenus. */
export const BENCH_TOTAL = sumSuites(Object.keys(RESULTS));

// ── Relevés par élément ────────────────────────────────────────────────────────────────────────────────

const countBy = (rel, pass) => {
  const data = readJson(rel);
  const values = Object.values(data);
  return { ok: values.filter(pass).length, total: values.length, source: rel };
};

/** Blocs sans comportement codé, posés puis cassés : toutes les comparaisons conformes. */
export const MASS_BLOCKS = countBy(`${INVENTORY_DIR}/blocs-masse.json`, (v) => v.status === 'conforme');
/** Tables de butin hors blocs, tirées 300 fois chacune par /loot. */
export const LOOT_TABLES = countBy(`${INVENTORY_DIR}/butin.json`, (v) => v.passed);
/** Métiers des villageois et marchand ambulant : offres de vingt marchands comparées. */
export const TRADE_TABLES = countBy(`${INVENTORY_DIR}/echanges.json`, (v) => v.passed);
