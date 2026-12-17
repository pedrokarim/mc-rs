// Progress board and roadmap timeline, rendered at build time.
//
// Bench numbers are never copied by hand: bench.mjs reads them from the versioned reports (document 38 and
// dev-docs/inventaire/banc-*.md) and from the per-element captures. The inventory comes from inventaire.json.
// Generation measurements come from the captures of the World page and document 14; they are written here, once.
// Every text comes from the dictionaries (i18n/<lang>.mjs, `progress`); each renderer takes `tr` (i18n.mjs).

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { blockSvg } from './blocks.mjs';
import { repoNumbers } from './repo-stats.mjs';
import { RESULTS, SUITES, UNREPORTED, sumSuites, BENCH_TOTAL, MASS_BLOCKS, LOOT_TABLES, TRADE_TABLES } from './bench.mjs';

const here = dirname(fileURLToPath(import.meta.url));
// Inventory of everything BDS contains, written by scripts/dev/inventory/build_inventory.py.
const inventory = JSON.parse(readFileSync(join(here, '..', '..', 'dev-docs', 'inventaire', 'inventaire.json'), 'utf8'));

// ── Bench suites, by domain ────────────────────────────────────────────────────────────────────────────

/**
 * Each bench suite in a domain; a suite missing from this list falls into "other". A domain with `note: true` also
 * has its bar on the Overview page, made of `block`, with its note (progress.groups.<id>.note) under the bar.
 */
export const SUITE_GROUPS = [
  {
    id: 'survival',
    block: 'log',
    href: 'gameplay.html',
    note: true,
    suites: ['survie-outils', 'survie-vie', 'survie-blocs', 'survie-combat', 'survie-nether', 'survie-sauvegarde', 'survie-deux-joueurs', 'survie-liquides', 'survie-redstone', 'survie-cultures', 'survie-regles'],
  },
  {
    id: 'connection',
    block: 'redstone',
    href: 'networking.html',
    note: true,
    suites: ['connexion', 'paquets-du-client', 'paquets-a-evaluer', 'refus-version', 'refus-plein', 'refus-hors-ligne', 'evenements'],
  },
  {
    id: 'admin',
    block: 'command',
    href: 'commands.html',
    note: true,
    suites: ['joueur', 'commandes', 'administration', 'liste-autorisation', 'sans-triche', 'membre-par-defaut', 'difficulte', 'graine-plate', 'graine-normale', 'redemarrage', 'dimensions'],
  },
  {
    id: 'inventory',
    block: 'chest',
    href: 'gameplay.html#objets',
    note: true,
    suites: ['inventaire', 'demandes-de-pile', 'postes', 'objets-au-sol', 'objets', 'juke-box', 'alambic', 'cartes'],
  },
  {
    id: 'blocks',
    block: 'stonebricks',
    href: 'gameplay.html#blocs',
    suites: ['blocs', 'blocs-masse', 'blocs-restes', 'blocs-tuiles', 'blocs-vus', 'casse-conteneurs', 'casse-tuiles', 'casse-vitesses', 'casse-duree', 'appui', 'echafaudage', 'panneaux', 'etageres', 'capteurs'],
  },
  {
    id: 'mobs',
    block: 'spawner',
    href: 'gameplay.html#mobs',
    note: true,
    suites: ['mobs', 'mobs-restes', 'entites', 'invocations', 'equipement-des-mobs', 'monstres', 'wither', 'wither-restes', 'volants', 'volants-restes', 'cavalier', 'armes', 'bouclier', 'effets', 'fleches', 'fleches-joueurs'],
  },
  {
    id: 'villages',
    block: 'emerald',
    href: 'gameplay.html#villages',
    note: true,
    suites: ['villages', 'villages-restes', 'rassemblement', 'zombification', 'echanges', 'patrouilles', 'patrouilles-apparition', 'raids', 'raids-facile', 'raids-difficile'],
  },
  {
    id: 'world',
    block: 'grass',
    href: 'world.html',
    suites: ['chunks', 'biomes', 'butin-1', 'butin-2', 'butin-3', 'butin-4', 'butin-5', 'butin-6', 'butin-7', 'butin-8'],
  },
];

{
  const listed = new Set(SUITE_GROUPS.flatMap((g) => g.suites));
  const others = Object.keys(SUITES).filter((s) => !listed.has(s));
  if (others.length) SUITE_GROUPS.push({ id: 'other', suites: others });
}

const groupName = (tr, id) => tr.t(`progress.groups.${id}.name`);

/** One bar for a bench domain: the sum of its suites that have a complete run. */
function benchRow(tr, group) {
  const r = sumSuites(group.suites);
  return { id: group.id, name: groupName(tr, group.id), block: group.block, href: group.href, ok: r.ok, total: r.total, note: tr.t(`progress.groups.${group.id}.note`) };
}

// ── Inventory ──────────────────────────────────────────────────────────────────────────────────────────

const INVENTORY_DOC = 'https://github.com/pedrokarim/mc-rs/blob/main/dev-docs/40-INVENTAIRE-BDS.md';

/** Inventory domains as inventaire.json names them, with their key in the dictionaries and the block of their bar. */
const INVENTORY_DOMAINS = {
  Paquets: { id: 'packets', block: 'redstone' },
  Commandes: { id: 'commands', block: 'command' },
  'Règles de jeu': { id: 'gameRules', block: 'bookshelf' },
  Entités: { id: 'entities', block: 'spawner' },
  Blocs: { id: 'blocks', block: 'stonebricks' },
  Objets: { id: 'items', block: 'diamond' },
  Recettes: { id: 'recipes', block: 'crafting' },
  'Tables de butin': { id: 'loot', block: 'chest' },
  Échanges: { id: 'trades', block: 'emerald' },
  "Règles d'apparition": { id: 'spawnRules', block: 'grass' },
  Biomes: { id: 'biomes', block: 'log' },
  Effets: { id: 'effects', block: 'water' },
  Enchantements: { id: 'enchantments', block: 'lapis' },
  'Mécaniques du moteur': { id: 'engine', block: 'piston' },
};

/** Inventory domains that have a page on the site; the others lead to document 40. */
const INVENTORY_PAGES = { commands: 'commands.html', gameRules: 'gameplay.html#manque' };

/** Inventory states as inventaire.json names them, in the order of each bar's note, with their key and CSS class. */
const INVENTORY_STATES = [
  ['vérifié', 'verified'],
  ['fait', 'done'],
  ['partiel', 'partial'],
  ['à évaluer', 'unsorted'],
  ['absent', 'missing'],
];

/** "Mécaniques : …" sub-domains of the inventory fit in a single bar. */
function inventoryDomains() {
  const merged = {};
  for (const [name, counts] of Object.entries(inventory.domains)) {
    const key = name.startsWith('Mécaniques') ? 'Mécaniques du moteur' : name;
    merged[key] ??= {};
    for (const [state, n] of Object.entries(counts)) merged[key][state] = (merged[key][state] ?? 0) + n;
  }
  return Object.entries(merged).map(([name, counts]) => {
    const domain = INVENTORY_DOMAINS[name];
    if (!domain) throw new Error(`inventaire.json: domain "${name}" has no entry in progress.mjs`);
    const total = INVENTORY_STATES.reduce((acc, [key]) => acc + (counts[key] ?? 0), 0);
    return { ...domain, counts, total, ok: counts['vérifié'] + counts['fait'] };
  });
}

const inventoryData = inventoryDomains().sort((a, b) => b.ok / b.total - a.ok / a.total || b.total - a.total);

function inventoryRows(tr) {
  return inventoryData.map((d) => {
    const note = INVENTORY_STATES.filter(([key]) => d.counts[key])
      .map(([key, id]) => tr.t(`progress.states.${id}.count`, { n: d.counts[key], count: tr.count(d.counts[key]) }))
      .join(', ');
    return { ...d, name: tr.t(`progress.inventory.domains.${d.id}`), href: INVENTORY_PAGES[d.id] ?? INVENTORY_DOC, note };
  });
}

const survival = sumSuites(SUITE_GROUPS.find((g) => g.id === 'survival').suites);

// ── Data ───────────────────────────────────────────────────────────────────────────────────────────────

/**
 * One row per domain. `ok`/`total` for a count, `percent` for a measured share; the dictionary gives its name and
 * note (progress.rows.<id>), `href` leads to the page about it, `block` is the block its bar is made of (blocks.mjs).
 */
const MEASURED_ROWS = [
  {
    group: 'bench',
    rows: [
      { id: 'mass', block: 'stonebricks', href: 'gameplay.html#blocs', ...MASS_BLOCKS },
      { id: 'loot', block: 'chest', href: 'gameplay.html#butin', ...LOOT_TABLES },
    ],
  },
  {
    group: 'world',
    rows: [
      { id: 'biomes', block: 'grass', href: 'world.html', percent: 99.4 },
      { id: 'locate', block: 'log', href: 'world.html#biomes', ...sumSuites(['biomes']) },
      { id: 'water', block: 'water', href: 'world.html', percent: 99.6 },
      { id: 'nether', block: 'netherrack', href: 'world.html#nether', percent: 99.7 },
      { id: 'end', block: 'endstone', href: 'world.html#end', percent: 100 },
      { id: 'structures', block: 'stonebricks', href: 'world.html#structures', ok: 8, total: 12 },
    ],
  },
];

/** The measured domains of the Overview page, in the language of `tr`. */
function domains(tr) {
  const named = (row) => ({ ...row, name: tr.t(`progress.rows.${row.id}.name`), note: tr.t(`progress.rows.${row.id}.note`) });
  return MEASURED_ROWS.map(({ group, rows }) => ({
    group: tr.t(`progress.domainGroups.${group}`),
    rows: [...(group === 'bench' ? SUITE_GROUPS.filter((g) => g.note).map((g) => benchRow(tr, g)).filter((r) => r.total) : []), ...rows.map(named)],
  }));
}

/** Share of the inventory done or verified, all domains together. */
const INVENTORY_TOTAL = (() => {
  const t = {};
  for (const counts of Object.values(inventory.domains)) for (const [k, n] of Object.entries(counts)) t[k] = (t[k] ?? 0) + n;
  const total = Object.values(t).reduce((a, n) => a + n, 0);
  return { ...t, total, ok: t['vérifié'] + t['fait'] };
})();

/** "passed / total" of one or more suites, for the page text: {{suite.postes}}, {{suite.survie}}. */
export const suiteCount = (names) => {
  const r = names === 'survie' ? survival : sumSuites(names.split('+'));
  if (!r.total) throw new Error(`{{suite.${names}}}: no complete run in the repository`);
  return `${r.ok} / ${r.total}`;
};

// ── Rendering ──────────────────────────────────────────────────────────────────────────────────────────

/** Share rounded to the tenth, never 100% while an element is missing. */
const roundShare = (ok, total) => Math.min(Math.round((1000 * ok) / total) / 10, ok < total ? 99.9 : 100);
const pct = (row) => row.percent ?? (100 * row.ok) / row.total;
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const link = (root, href) => (/^https?:/.test(href) ? href : `${root}${href}`);

function meter(tr, row, root, imgRoot) {
  const value = pct(row);
  const shown = row.percent !== undefined ? tr.percent(row.percent) : tr.t('progress.ofTotal', { ok: tr.count(row.ok), total: tr.count(row.total) });
  const done = value >= 100;
  const label = tr.t('progress.meterLabel', { name: row.name, value: shown, note: row.note });
  return `<li class="meter${done ? ' meter--done' : ''}" style="--v: ${value.toFixed(2)}">
  <div class="meter__head"><a class="meter__name" href="${link(root, row.href)}">${row.name}</a><span class="meter__value">${shown}</span></div>
  <div class="meter__bar" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${value.toFixed(1)}" aria-label="${esc(label)}"><span class="meter__fill" style="background-image: url(${imgRoot}img/blocks/${row.block}.svg)"></span></div>
  <p class="meter__note">${row.note}</p>
</li>`;
}

/** Inventory chart: one bar per domain, split by state, from "verified" to "missing". */
function inventoryChart(tr, root) {
  const t = (key, vars) => tr.t(`progress.inventory.${key}`, vars);
  const rows = inventoryRows(tr);
  const legend = INVENTORY_STATES.map(([, id]) => `<li><span class="inv__swatch inv__seg--${id}"></span>${tr.t(`progress.states.${id}.legend`)}</li>`).join('');
  const bars = rows
    .map((row) => {
      const segs = INVENTORY_STATES.filter(([key]) => row.counts[key])
        .map(([key, id]) => {
          const n = row.counts[key];
          const tip = t('segment', { name: row.name, state: tr.t(`progress.states.${id}.count`, { n, count: tr.count(n) }), total: tr.count(row.total) });
          return `<span class="inv__seg inv__seg--${id}" style="flex-grow: ${n}" title="${esc(tip)}"></span>`;
        })
        .join('');
      return `<li class="inv__row">
  <a class="inv__name" href="${link(root, row.href)}">${row.name}</a>
  <span class="inv__bar" role="img" aria-label="${esc(t('barLabel', { name: row.name, note: row.note, total: tr.count(row.total) }))}">${segs}</span>
  <span class="inv__value">${tr.percent(roundShare(row.ok, row.total))}</span>
</li>`;
    })
    .join('\n');
  const tableRows = rows
    .map((row) => `<tr><td>${row.name}</td>${INVENTORY_STATES.map(([key]) => `<td class="num">${tr.count(row.counts[key] ?? 0)}</td>`).join('')}<td class="num">${tr.count(row.total)}</td></tr>`)
    .join('');
  return `<figure class="inv" data-reveal>
<ul class="inv__legend" aria-label="${esc(t('states'))}">${legend}</ul>
<ul class="inv__rows">
${bars}
</ul>
<figcaption>${t('caption')}</figcaption>
<details class="inv__table">
<summary>${t('tableSummary')}</summary>
<div class="table-wrap">
<table class="table">
<thead><tr><th>${t('domain')}</th>${INVENTORY_STATES.map(([, id]) => `<th class="num">${tr.t(`progress.states.${id}.column`)}</th>`).join('')}<th class="num">${t('total')}</th></tr></thead>
<tbody>${tableRows}</tbody>
</table>
</div>
</details>
</figure>`;
}

/** Overview page board: measured domains as bars, then the inventory chart. */
export function progressBoard(tr, root = '', imgRoot = '../') {
  const meters = domains(tr)
    .map(
      (d) => `<section class="meters-group">
<h3>${d.group}</h3>
<ul class="meters" data-reveal>
${d.rows.map((r) => meter(tr, r, root, imgRoot)).join('\n')}
</ul>
</section>`,
    )
    .join('\n');
  return `${meters}
<section class="meters-group">
<h3>${tr.t('progress.inventory.title', { date: tr.longDate(inventory.date) })}</h3>
${inventoryChart(tr, root)}
</section>`;
}

/** Home page strip: four chosen domains, without their notes. */
export function progressStrip(tr, root = 'pages/', imgRoot = '') {
  const pick = ['survival', 'mobs', 'mass', 'biomes'];
  const rows = domains(tr).flatMap((d) => d.rows).filter((r) => pick.includes(r.id));
  if (rows.length !== pick.length) throw new Error('progressStrip: domain not found');
  return `<ul class="meters meters--strip" data-reveal>
${rows.map((r) => meter(tr, r, root, imgRoot)).join('\n')}
</ul>`;
}

// ── Suite table, Parity page ───────────────────────────────────────────────────────────────────────────

/** Gap of a harness as the report writes it (in French), cut to its first sentence and between two words. */
const gapSummary = (gap) => {
  const text = gap.replace(/\*\*/g, '').split(/(?<=\.) (?=[A-Z][\w ]+ :)/)[0].replace(/ → /g, ' à ');
  if (text.length <= 240) return text;
  return `${text.slice(0, 240).replace(/[\s,;:]+\S*$/, '')}…`;
};

/**
 * Every suite, by domain: result of the last complete run, date, failed harnesses and their gap. The gaps are
 * read from the French bench reports: on a page in another language their list is marked lang="fr".
 */
export function benchTable(tr) {
  const t = (key, vars) => tr.t(`progress.bench.${key}`, vars);
  const gapsLang = tr.lang === 'fr' ? '' : ' lang="fr"';
  return SUITE_GROUPS.map((g) => {
    const sum = sumSuites(g.suites);
    const rows = g.suites
      .map((name) => {
        const r = RESULTS[name];
        const suite = SUITES[name];
        if (!r) {
          return `<tr class="bench__none"><td><code>${name}</code></td><td class="num">${t('harnesses', { n: suite.count })}</td><td>${t('noReport')}</td></tr>`;
        }
        const failed = (r.harnesses ?? []).filter((h) => !h.ok);
        const gaps = failed.length
          ? `<ul class="bench__gaps"${gapsLang}>${failed.map((h) => `<li><code>${h.name}</code> : ${esc(gapSummary(h.gap))}</li>`).join('')}</ul>`
          : '';
        const ok = r.ok === r.total;
        return `<tr><td><code>${name}</code></td><td class="num"><span class="state state--${ok ? 'ok' : 'warn'}">${r.ok} / ${r.total}</span></td><td>${r.date ? tr.shortDate(r.date) : ''}${gaps}</td></tr>`;
      })
      .join('\n');
    const head = sum.total ? t('summary', { ok: tr.count(sum.ok), total: tr.count(sum.total) }) : t('noReportShort');
    return `<details class="cfg-section bench">
<summary>${groupName(tr, g.id)}<span class="cfg-count">${head}</span></summary>
<div class="table-wrap">
<table class="table">
<thead><tr><th>${t('suite')}</th><th class="num">${t('matching')}</th><th>${t('details')}</th></tr></thead>
<tbody>
${rows}
</tbody>
</table>
</div>
</details>`;
  }).join('\n');
}

/**
 * Numbers read from the data, for the page text: {{n.key}}. An unknown key stops the build. They are written in
 * the language of `tr` (thousands separator, decimal mark, percent sign).
 */
export function numbers(tr) {
  const n = {
    'bench.ok': tr.count(BENCH_TOTAL.ok),
    'bench.total': tr.count(BENCH_TOTAL.total),
    'bench.suites': String(Object.keys(RESULTS).length),
    'bench.all-suites': String(Object.keys(SUITES).length),
    'bench.unreported': String(UNREPORTED.length),
    'survival.ok': tr.count(survival.ok),
    'survival.total': tr.count(survival.total),
    'mass.ok': tr.count(MASS_BLOCKS.ok),
    'mass.total': tr.count(MASS_BLOCKS.total),
    'loot.ok': tr.count(LOOT_TABLES.ok),
    'loot.total': tr.count(LOOT_TABLES.total),
    'trades.ok': tr.count(TRADE_TABLES.ok),
    'trades.total': tr.count(TRADE_TABLES.total),
    'inventory.percent': tr.percent(roundShare(INVENTORY_TOTAL.ok, INVENTORY_TOTAL.total)),
    'inventory.total': tr.count(INVENTORY_TOTAL.total),
    'inventory.verified': tr.count(INVENTORY_TOTAL['vérifié']),
    'inventory.date': tr.longDate(inventory.date),
  };
  for (const [name, r] of Object.entries(RESULTS)) n[`suite.${name}`] = `${r.ok} / ${r.total}`;
  return Object.assign(n, repoNumbers(tr));
}

// ── Roadmap timeline ───────────────────────────────────────────────────────────────────────────────────

/** Redstone lamp: lit for a step passed, unlit for a step to come. */
const lamp = (lit) => blockSvg(lit ? 'lamp-on' : 'lamp-off', `lamp lamp--${lit ? 'on' : 'off'}`);

/**
 * Steps passed, dated from the git history, then what remains, without a date, by stage. Titles and texts are in
 * the dictionaries (progress.milestones.<id>).
 */
const MILESTONES = [
  { id: 'first-commit', date: '2026-02-24' },
  { id: 'game-connects', date: '2026-04-14' },
  { id: 'web-panel', date: '2026-04-22' },
  { id: 'terrain-118', date: '2026-05-28' },
  { id: 'bds-reference', date: '2026-09-10' },
  { id: 'menu-forge', date: '2026-09-11' },
  { id: 'compared', date: '2026-10-25' },
  { id: 'parity-bench', date: '2026-12-04' },
  { id: 'nethernet', date: '2026-12-05' },
  { id: 'living-world', date: '2026-12-06' },
  { id: 'bedrock-12670', date: '2026-12-09' },
  { id: 'chunks', date: '2026-12-12' },
  { id: 'connection', date: '2026-12-16' },
  { id: 'villages', date: '2026-12-17', now: true },
  { id: 'real-game', stage: 1 },
  { id: 'movement', stage: 1 },
  { id: 'sub-chunks', stage: 1 },
  { id: 'liquids', stage: 1 },
  { id: 'plugins-world', stage: 2 },
  { id: 'content', stage: 2 },
  { id: 'interfaces', stage: 2 },
];

export function roadmapFrise(tr) {
  const t = (key, vars) => tr.t(`progress.frise.${key}`, vars);
  let lastStage = null;
  const steps = MILESTONES.map((s, i) => {
    const done = Boolean(s.date);
    const stageLabel = !done && s.stage !== lastStage ? `<span class="frise__phase">${t('stage', { n: s.stage })}</span>` : '';
    lastStage = s.stage ?? lastStage;
    const cls = ['frise__step', done ? 'frise__step--done' : 'frise__step--todo', s.now ? 'frise__step--now' : '', stageLabel ? 'frise__step--first' : '']
      .filter(Boolean)
      .join(' ');
    const when = done ? `<time datetime="${s.date}">${tr.longDate(s.date)}</time>` : '';
    return `<li class="${cls}" style="--i: ${i}"${s.now ? ' data-now aria-current="step"' : ''}>
  ${stageLabel}<span class="frise__lamp">${lamp(false)}${done ? lamp(true) : ''}</span>
  ${when}
  <strong>${tr.t(`progress.milestones.${s.id}.title`)}</strong>
  <span class="frise__text">${tr.t(`progress.milestones.${s.id}.text`)}</span>${s.now ? `\n  <span class="frise__now">${t('today')}</span>` : ''}
</li>`;
  }).join('\n');
  const done = MILESTONES.filter((s) => s.date).length;
  return `<figure class="frise" data-reveal data-frise>
<div class="frise__scroll">
<ol class="frise__track">
${steps}
</ol>
</div>
<figcaption>${t('caption', { n: done })}</figcaption>
</figure>`;
}
