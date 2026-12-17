// État d'avancement et frise de la feuille de route, rendus à la construction.
//
// Les chiffres du banc ne sont pas recopiés : bench.mjs les lit dans les rapports versionnés (document 38 et
// dev-docs/inventaire/banc-*.md) et dans les relevés par élément. L'inventaire vient de inventaire.json. Les
// mesures de génération viennent des relevés de la page Monde et du document 14 ; elles sont écrites ici, une
// seule fois.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { blockSvg } from './blocks.mjs';
import { REPO_NUMBERS } from './repo-stats.mjs';
import { RESULTS, SUITES, UNREPORTED, sumSuites, BENCH_TOTAL, MASS_BLOCKS, LOOT_TABLES, TRADE_TABLES } from './bench.mjs';

const here = dirname(fileURLToPath(import.meta.url));
// Inventaire de tout ce que contient BDS, écrit par scripts/dev/inventory/build_inventory.py.
const inventory = JSON.parse(readFileSync(join(here, '..', '..', 'dev-docs', 'inventaire', 'inventaire.json'), 'utf8'));

const MONTHS = ['janvier', 'février', 'mars', 'avril', 'mai', 'juin', 'juillet', 'août', 'septembre', 'octobre', 'novembre', 'décembre'];
export const longDate = (iso) => {
  const [y, m, d] = iso.split('-').map(Number);
  return `${d === 1 ? '1er' : d} ${MONTHS[m - 1]} ${y}`;
};
/** « 16 décembre », sans l'année, pour les tableaux. */
const shortDate = (iso) => longDate(iso).replace(/ \d{4}$/, '');

// ── Suites du banc, par domaine ────────────────────────────────────────────────────────────────────────

/**
 * Chaque suite du banc dans un domaine ; une suite absente de cette liste tombe dans « Autres suites ». Un domaine
 * qui a un `block` a aussi sa barre sur la page Présentation, faite de ce bloc, avec `note` sous la barre.
 */
export const SUITE_GROUPS = [
  {
    name: 'Partie de survie',
    block: 'log',
    href: 'gameplay.html',
    note: 'harnais identiques, des premières bûches au Nether, redstone, cultures et règles de jeu comprises',
    suites: ['survie-outils', 'survie-vie', 'survie-blocs', 'survie-combat', 'survie-nether', 'survie-sauvegarde', 'survie-deux-joueurs', 'survie-liquides', 'survie-redstone', 'survie-cultures', 'survie-regles'],
  },
  {
    name: 'Connexion et paquets',
    block: 'redstone',
    href: 'networking.html',
    note: 'harnais identiques : séquence de connexion, paquets du client, refus, statistiques',
    suites: ['connexion', 'paquets-du-client', 'paquets-a-evaluer', 'refus-version', 'refus-plein', 'refus-hors-ligne', 'evenements'],
  },
  {
    name: 'Joueur, commandes et administration',
    block: 'command',
    href: 'commands.html',
    note: 'harnais identiques : modes de jeu, opérateurs, liste d\'autorisation, réglages du serveur',
    suites: ['joueur', 'commandes', 'administration', 'liste-autorisation', 'sans-triche', 'membre-par-defaut', 'difficulte', 'graine-plate', 'graine-normale', 'redemarrage', 'dimensions'],
  },
  {
    name: 'Inventaire, objets et postes',
    block: 'chest',
    href: 'gameplay.html#objets',
    note: 'harnais identiques : demandes de pile, postes de travail, usage de chaque objet',
    suites: ['inventaire', 'demandes-de-pile', 'postes', 'objets-au-sol', 'objets', 'juke-box', 'alambic', 'cartes'],
  },
  {
    name: 'Blocs',
    block: 'stonebricks',
    href: 'gameplay.html#blocs',
    suites: ['blocs', 'blocs-masse', 'blocs-restes', 'blocs-tuiles', 'blocs-vus', 'casse-conteneurs', 'casse-tuiles', 'casse-vitesses', 'casse-duree', 'appui', 'echafaudage', 'panneaux', 'etageres', 'capteurs'],
  },
  {
    name: 'Mobs et combat',
    block: 'spawner',
    href: 'gameplay.html#mobs',
    note: 'harnais identiques : apparition, déplacements, attaques, wither, volants, armes',
    suites: ['mobs', 'mobs-restes', 'entites', 'invocations', 'equipement-des-mobs', 'monstres', 'wither', 'wither-restes', 'volants', 'volants-restes', 'cavalier', 'armes', 'bouclier', 'effets', 'fleches', 'fleches-joueurs'],
  },
  {
    name: 'Villages, patrouilles et raids',
    block: 'emerald',
    href: 'gameplay.html#villages',
    note: 'harnais identiques : villageois, patrouilles de pillards, vagues des raids',
    suites: ['villages', 'villages-restes', 'rassemblement', 'zombification', 'echanges', 'patrouilles', 'patrouilles-apparition', 'raids', 'raids-facile', 'raids-difficile'],
  },
  {
    name: 'Monde',
    block: 'grass',
    href: 'world.html',
    suites: ['chunks', 'biomes', 'butin-1', 'butin-2', 'butin-3', 'butin-4', 'butin-5', 'butin-6', 'butin-7', 'butin-8'],
  },
];

{
  const listed = new Set(SUITE_GROUPS.flatMap((g) => g.suites));
  const others = Object.keys(SUITES).filter((s) => !listed.has(s));
  if (others.length) SUITE_GROUPS.push({ name: 'Autres suites', suites: others });
}

/** Une ligne de barre pour un domaine du banc : la somme de ses suites qui ont un lancement complet. */
function benchRow(group) {
  const r = sumSuites(group.suites);
  return { name: group.name, block: group.block, href: group.href, ok: r.ok, total: r.total, note: group.note };
}

// ── Lecture de l'inventaire ────────────────────────────────────────────────────────────────────────────

const INVENTORY_DOC = 'https://github.com/pedrokarim/mc-rs/blob/main/dev-docs/40-INVENTAIRE-BDS.md';

/** Bloc de la barre de chaque domaine de l'inventaire. */
const INVENTORY_BLOCKS = {
  Paquets: 'redstone',
  Commandes: 'command',
  'Règles de jeu': 'bookshelf',
  Entités: 'spawner',
  Blocs: 'stonebricks',
  Objets: 'diamond',
  Recettes: 'crafting',
  'Tables de butin': 'chest',
  Échanges: 'emerald',
  "Règles d'apparition": 'grass',
  Biomes: 'log',
  Effets: 'water',
  Enchantements: 'lapis',
  'Mécaniques du moteur': 'piston',
};

/** Domaines de l'inventaire qui ont leur page sur le site ; les autres mènent au document 40. */
const INVENTORY_PAGES = { Commandes: 'commands.html', 'Règles de jeu': 'gameplay.html#manque' };

/** Les états de l'inventaire, dans l'ordre de la note de chaque barre. */
const INVENTORY_STATES = [
  ['vérifié', 'vérifié contre BDS', 'vérifiés contre BDS'],
  ['fait', 'codé', 'codés'],
  ['partiel', 'partiel', 'partiels'],
  ['à évaluer', 'pas encore trié', 'pas encore triés'],
  ['absent', 'absent', 'absents'],
];

const fmtCount = (n) => n.toLocaleString('fr-FR');
/** Classe CSS d'un état de l'inventaire. */
const stateClass = (key) => ({ vérifié: 'verified', fait: 'done', partiel: 'partial', 'à évaluer': 'unsorted', absent: 'missing' })[key];

function inventoryRow(name, counts) {
  const block = INVENTORY_BLOCKS[name];
  if (!block) throw new Error(`inventaire.json : domaine « ${name} » sans bloc dans progress.mjs`);
  const total = INVENTORY_STATES.reduce((acc, [key]) => acc + (counts[key] ?? 0), 0);
  const note = INVENTORY_STATES.filter(([key]) => counts[key])
    .map(([key, one, many]) => `${fmtCount(counts[key])} ${counts[key] > 1 ? many : one}`)
    .join(', ');
  return { name, block, href: INVENTORY_PAGES[name] ?? INVENTORY_DOC, ok: counts['vérifié'] + counts['fait'], total, note, counts };
}

/** Les sous-domaines « Mécaniques : … » de l'inventaire tiennent en une seule barre. */
function inventoryDomains() {
  const merged = {};
  for (const [name, counts] of Object.entries(inventory.domains)) {
    const key = name.startsWith('Mécaniques') ? 'Mécaniques du moteur' : name;
    merged[key] ??= {};
    for (const [state, n] of Object.entries(counts)) merged[key][state] = (merged[key][state] ?? 0) + n;
  }
  return Object.entries(merged);
}

const inventoryRows = inventoryDomains()
  .map(([name, counts]) => inventoryRow(name, counts))
  .sort((a, b) => b.ok / b.total - a.ok / a.total || b.total - a.total);

const groupByName = (name) => SUITE_GROUPS.find((g) => g.name === name);
const survival = sumSuites(groupByName('Partie de survie').suites);

// ── Données ────────────────────────────────────────────────────────────────────────────────────────────

/**
 * Une ligne par domaine. `ok`/`total` pour un compte, `percent` pour une part mesurée ; `note` dit ce qui est
 * compté, `href` mène à la page qui en parle, `block` est le bloc dont sa barre est faite (blocks.mjs).
 */
export const DOMAINS = [
  {
    group: 'Le jeu, rejoué contre BDS',
    rows: [
      ...SUITE_GROUPS.filter((g) => g.note).map(benchRow).filter((r) => r.total),
      { name: 'Blocs posés et cassés', block: 'stonebricks', href: 'gameplay.html#blocs', ...MASS_BLOCKS, note: 'blocs sans comportement propre, posés par commande et par le joueur puis cassés : toutes les comparaisons identiques' },
      { name: 'Tables de butin', block: 'chest', href: 'gameplay.html#butin', ...LOOT_TABLES, note: 'tables tirées 300 fois chacune par /loot, mêmes fréquences que BDS' },
    ],
  },
  {
    group: 'Le monde, comparé bloc à bloc',
    rows: [
      { name: 'Biomes de l\'Overworld', block: 'grass', href: 'world.html', percent: 99.4, note: 'des colonnes ont le même biome que chez BDS, même graine' },
      { name: 'Biomes trouvés par /locate', block: 'log', href: 'world.html#biomes', ...sumSuites(['biomes']), note: 'harnais identiques : chaque biome cherché, puis 3 × 3 colonnes autour du point de BDS' },
      { name: 'Eau et cavités', block: 'water', href: 'world.html', percent: 99.6, note: 'des blocs d\'eau et d\'air des aquifères aux mêmes places' },
      { name: 'Nether', block: 'netherrack', href: 'world.html#nether', percent: 99.7, note: 'des blocs identiques dans la zone la moins fidèle des trois relevées' },
      { name: 'Île centrale de l\'End', block: 'endstone', href: 'world.html#end', percent: 100, note: 'des blocs identiques' },
      { name: 'Structures', block: 'stonebricks', href: 'world.html#structures', ok: 8, total: 12, note: 'familles de structures construites comme chez BDS ; villages, cités antiques et portails en ruine encore proches' },
    ],
  },
];

/** Tous les harnais des lancements complets retenus par bench.mjs. */
export const BENCH = BENCH_TOTAL;
export const SURVIVAL = survival;
export const INVENTORY_DATE = inventory.date;

/** Part de l'inventaire faite ou vérifiée, tous domaines confondus. */
export const INVENTORY_TOTAL = (() => {
  const t = {};
  for (const counts of Object.values(inventory.domains)) for (const [k, n] of Object.entries(counts)) t[k] = (t[k] ?? 0) + n;
  const total = Object.values(t).reduce((a, n) => a + n, 0);
  return { ...t, total, ok: t['vérifié'] + t['fait'] };
})();

/** « réussis / total » d'une ou plusieurs suites, pour les textes des pages : {{suite.postes}}, {{suite.survie}}. */
export const suiteCount = (names) => {
  const r = names === 'survie' ? survival : sumSuites(names.split('+'));
  if (!r.total) throw new Error(`{{suite.${names}}} : aucun lancement complet versionné`);
  return `${r.ok} / ${r.total}`;
};

// ── Rendu ──────────────────────────────────────────────────────────────────────────────────────────────

/** Part arrondie au dixième, sans jamais afficher 100 % tant qu'il manque un élément. */
const roundShare = (ok, total) => Math.min(Math.round((1000 * ok) / total) / 10, ok < total ? 99.9 : 100);
const pct = (row) => (row.percent ?? (100 * row.ok) / row.total);
export const fr = (n, digits = 1) => n.toLocaleString('fr-FR', { maximumFractionDigits: digits });
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

function meter(row, root, imgRoot) {
  const value = pct(row);
  const shown = row.percent !== undefined ? `${fr(row.percent)} %` : `${fmtCount(row.ok)} sur ${fmtCount(row.total)}`;
  const href = /^https?:/.test(row.href) ? row.href : `${root}${row.href}`;
  const done = value >= 100;
  const label = `${row.name} : ${shown}, ${row.note}`;
  return `<li class="meter${done ? ' meter--done' : ''}" style="--v: ${value.toFixed(2)}">
  <div class="meter__head"><a class="meter__name" href="${href}">${row.name}</a><span class="meter__value">${shown}</span></div>
  <div class="meter__bar" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${value.toFixed(1)}" aria-label="${esc(label)}"><span class="meter__fill" style="background-image: url(${imgRoot}img/blocks/${row.block}.svg)"></span></div>
  <p class="meter__note">${row.note}</p>
</li>`;
}

/** Graphe de l'inventaire : une barre par domaine, découpée par état, de « vérifié » à « absent ». */
function inventoryChart(root) {
  const legend = INVENTORY_STATES.map(([key, one]) => `<li><span class="inv__swatch inv__seg--${stateClass(key)}"></span>${one}</li>`).join('');
  const rows = inventoryRows
    .map((row) => {
      const href = /^https?:/.test(row.href) ? row.href : `${root}${row.href}`;
      const segs = INVENTORY_STATES.filter(([key]) => row.counts[key])
        .map(([key, one, many]) => {
          const n = row.counts[key];
          const tip = `${row.name} : ${fmtCount(n)} ${n > 1 ? many : one} sur ${fmtCount(row.total)}`;
          return `<span class="inv__seg inv__seg--${stateClass(key)}" style="flex-grow: ${n}" title="${esc(tip)}"></span>`;
        })
        .join('');
      return `<li class="inv__row">
  <a class="inv__name" href="${href}">${row.name}</a>
  <span class="inv__bar" role="img" aria-label="${esc(`${row.name} : ${row.note}, sur ${fmtCount(row.total)}`)}">${segs}</span>
  <span class="inv__value">${fr(roundShare(row.ok, row.total))} %</span>
</li>`;
    })
    .join('\n');
  const tableRows = inventoryRows
    .map((row) => `<tr><td>${row.name}</td>${INVENTORY_STATES.map(([key]) => `<td class="num">${fmtCount(row.counts[key] ?? 0)}</td>`).join('')}<td class="num">${fmtCount(row.total)}</td></tr>`)
    .join('');
  return `<figure class="inv" data-reveal>
<ul class="inv__legend" aria-label="États">${legend}</ul>
<ul class="inv__rows">
${rows}
</ul>
<figcaption>Chaque barre est un domaine de BDS, découpé par état ; le pourcentage compte les éléments vérifiés et codés.
Survoler une couleur donne son nombre.</figcaption>
<details class="inv__table">
<summary>Les nombres en tableau</summary>
<div class="table-wrap">
<table class="table">
<thead><tr><th>Domaine</th>${INVENTORY_STATES.map(([, one]) => `<th class="num">${one.replace(' contre BDS', '')}</th>`).join('')}<th class="num">Total</th></tr></thead>
<tbody>${tableRows}</tbody>
</table>
</div>
</details>
</figure>`;
}

/** Tableau de bord de la page Présentation : les domaines mesurés en barres, puis le graphe de l'inventaire. */
export function progressBoard(root = '', imgRoot = '../') {
  const meters = DOMAINS.map(
    (d) => `<section class="meters-group">
<h3>${d.group}</h3>
<ul class="meters" data-reveal>
${d.rows.map((r) => meter(r, root, imgRoot)).join('\n')}
</ul>
</section>`,
  ).join('\n');
  return `${meters}
<section class="meters-group">
<h3>Tout ce que contient BDS, au ${longDate(inventory.date)}</h3>
${inventoryChart(root)}
</section>`;
}

/** Bande de l'accueil : quatre domaines choisis, sans les notes. */
export function progressStrip(root = 'pages/', imgRoot = '') {
  const pick = ['Partie de survie', 'Mobs et combat', 'Blocs posés et cassés', 'Biomes de l\'Overworld'];
  const rows = DOMAINS.flatMap((d) => d.rows).filter((r) => pick.includes(r.name));
  if (rows.length !== pick.length) throw new Error('progressStrip : domaine introuvable');
  return `<ul class="meters meters--strip" data-reveal>
${rows.map((r) => meter(r, root, imgRoot)).join('\n')}
</ul>`;
}

// ── Tableau des suites, page Parité ────────────────────────────────────────────────────────────────────

/** Première phrase d'un écart du rapport, sans le détail technique qui suit. */
/** Écart d'un harnais tel que le rapport l'écrit, réduit à sa première phrase et coupé entre deux mots. */
const gapSummary = (gap) => {
  const text = gap.replace(/\*\*/g, '').split(/(?<=\.) (?=[A-Z][\w ]+ :)/)[0].replace(/ → /g, ' à ');
  if (text.length <= 240) return text;
  return `${text.slice(0, 240).replace(/[\s,;:]+\S*$/, '')}…`;
};

/** Toutes les suites, par domaine : résultat du dernier lancement complet, date, harnais en échec et leur écart. */
export function benchTable() {
  return SUITE_GROUPS.map((g) => {
    const sum = sumSuites(g.suites);
    const rows = g.suites
      .map((name) => {
        const r = RESULTS[name];
        const suite = SUITES[name];
        if (!r) {
          return `<tr class="bench__none"><td><code>${name}</code></td><td class="num">${suite.count} harnais</td><td>Pas de rapport complet dans le dépôt</td></tr>`;
        }
        const failed = (r.harnesses ?? []).filter((h) => !h.ok);
        const gaps = failed.length
          ? `<ul class="bench__gaps">${failed.map((h) => `<li><code>${h.name}</code> : ${esc(gapSummary(h.gap))}</li>`).join('')}</ul>`
          : '';
        const ok = r.ok === r.total;
        return `<tr><td><code>${name}</code></td><td class="num"><span class="state state--${ok ? 'ok' : 'warn'}">${r.ok} / ${r.total}</span></td><td>${r.date ? shortDate(r.date) : ''}${gaps}</td></tr>`;
      })
      .join('\n');
    const head = sum.total ? `${fmtCount(sum.ok)} harnais identiques sur ${fmtCount(sum.total)}` : 'aucun rapport complet dans le dépôt';
    return `<details class="cfg-section bench">
<summary>${g.name}<span class="cfg-count">${head}</span></summary>
<div class="table-wrap">
<table class="table">
<thead><tr><th>Suite</th><th class="num">Identiques</th><th>Relevé et écarts</th></tr></thead>
<tbody>
${rows}
</tbody>
</table>
</div>
</details>`;
  }).join('\n');
}

/** Nombre de suites sans rapport complet versionné, pour le texte de la page Parité. */
export const UNREPORTED_COUNT = UNREPORTED.length;
export const SUITE_COUNT = Object.keys(SUITES).length;
export const REPORTED_COUNT = Object.keys(RESULTS).length;

/**
 * Nombres lus dans les données, pour le texte des pages : {{n.clé}}. Une clé inconnue arrête la construction.
 * Les nombres sont écrits à la française (espace insécable des milliers, virgule décimale).
 */
export const NUMBERS = {
  'bench.ok': fmtCount(BENCH_TOTAL.ok),
  'bench.total': fmtCount(BENCH_TOTAL.total),
  'bench.suites': String(REPORTED_COUNT),
  'bench.all-suites': String(SUITE_COUNT),
  'bench.unreported': String(UNREPORTED_COUNT),
  'survival.ok': fmtCount(survival.ok),
  'survival.total': fmtCount(survival.total),
  'mass.ok': fmtCount(MASS_BLOCKS.ok),
  'mass.total': fmtCount(MASS_BLOCKS.total),
  'loot.ok': fmtCount(LOOT_TABLES.ok),
  'loot.total': fmtCount(LOOT_TABLES.total),
  'trades.ok': fmtCount(TRADE_TABLES.ok),
  'trades.total': fmtCount(TRADE_TABLES.total),
  'inventory.percent': `${fr(roundShare(INVENTORY_TOTAL.ok, INVENTORY_TOTAL.total))} %`,
  'inventory.total': fmtCount(INVENTORY_TOTAL.total),
  'inventory.verified': fmtCount(INVENTORY_TOTAL['vérifié']),
  'inventory.date': longDate(inventory.date),
};
for (const [name, r] of Object.entries(RESULTS)) NUMBERS[`suite.${name}`] = `${r.ok} / ${r.total}`;
Object.assign(NUMBERS, REPO_NUMBERS);

// ── Frise de la feuille de route ───────────────────────────────────────────────────────────────────────

/** Lampe de redstone : allumée pour une étape franchie, éteinte pour une étape à venir. */
const lamp = (lit) => blockSvg(lit ? 'lamp-on' : 'lamp-off', `lamp lamp--${lit ? 'on' : 'off'}`);

/** Étapes franchies, datées d'après l'historique git, puis ce qui reste, sans date. */
export const MILESTONES = [
  { date: '2026-02-24', title: 'Premier commit', text: 'Réécriture de PocketMine-MP en Rust.' },
  { date: '2026-04-14', title: 'Le jeu se connecte', text: 'Protocole 944 (1.26.10) ; inventaires et combat portés de PocketMine-MP.' },
  { date: '2026-04-22', title: 'Panneau web', text: 'État, joueurs, console et monde dans un navigateur.' },
  { date: '2026-05-28', title: 'Terrain de 1.18', text: 'Générateur des density functions, comme le jeu actuel.' },
  { date: '2026-09-10', title: 'BDS devient la référence', text: 'PocketMine-MP s\'arrête au protocole 1001 ; MC-RS passe au 2169.' },
  { date: '2026-09-11', title: 'Menu Forge', text: 'Les menus du serveur dessinés dans le studio.' },
  { date: '2026-10-25', title: 'Comparé à BDS', text: 'Protocole 2193 ; premiers paquets relevés sur BDS.' },
  { date: '2026-12-04', title: 'Banc de parité', text: 'Protocole 2225 ; un bot joue les mêmes scénarios sur les deux serveurs.' },
  { date: '2026-12-05', title: 'NetherNet', text: 'Le transport du jeu 1.26.6x, servi à côté de RakNet.' },
  { date: '2026-12-06', title: 'Monde vivant', text: 'Mobs sauvegardés, bastions, événements des plugins.' },
  { date: '2026-12-09', title: 'Bedrock 1.26.70', text: 'Protocole 2259 ; BDS 1.26.70.3 devient la référence du banc.' },
  { date: '2026-12-12', title: 'Chunks au rythme de BDS', text: 'La vue d\'un joueur chargée deux fois plus vite.' },
  { date: '2026-12-16', title: 'Connexion comme BDS', text: 'Paquets de départ, inventaire tenu par le serveur, raids.' },
  { date: '2026-12-17', title: 'Villages et volants', text: 'Wither, blaze, ghast, phantom ; villageois guéris.', now: true },
  { phase: 'Étape 1', title: 'Essai du vrai jeu', text: 'Une partie complète avec Minecraft 1.26.70 en NetherNet.' },
  { phase: 'Étape 1', title: 'Mouvement du joueur', text: 'Simulé et corrigé par le serveur, comme BDS.' },
  { phase: 'Étape 1', title: 'Sous-chunks', text: 'Colonnes envoyées vides, sous-chunks à la demande du jeu.' },
  { phase: 'Étape 1', title: 'Liquides et décor', text: 'Écoulement, arbres et fleurs aux places de BDS.' },
  { phase: 'Étape 2', title: 'Plugins dans le monde', text: 'Lire et poser des blocs, créer des entités sans commande.' },
  { phase: 'Étape 2', title: 'Contenu ajouté', text: 'Objets, blocs et entités envoyés au jeu à la connexion.' },
  { phase: 'Étape 2', title: 'Interfaces et mécaniques', text: 'Menus, dégâts, faim, apparitions changés par un plugin.' },
];

export function roadmapFrise() {
  let lastPhase = null;
  const steps = MILESTONES.map((s, i) => {
    const done = Boolean(s.date);
    const phaseLabel = !done && s.phase !== lastPhase ? `<span class="frise__phase">${s.phase}</span>` : '';
    lastPhase = s.phase ?? lastPhase;
    const cls = ['frise__step', done ? 'frise__step--done' : 'frise__step--todo', s.now ? 'frise__step--now' : '', phaseLabel ? 'frise__step--first' : '']
      .filter(Boolean)
      .join(' ');
    const when = done ? `<time datetime="${s.date}">${longDate(s.date)}</time>` : '';
    return `<li class="${cls}" style="--i: ${i}"${s.now ? ' data-now aria-current="step"' : ''}>
  ${phaseLabel}<span class="frise__lamp">${lamp(false)}${done ? lamp(true) : ''}</span>
  ${when}
  <strong>${s.title}</strong>
  <span class="frise__text">${s.text}</span>${s.now ? '\n  <span class="frise__now">Aujourd\'hui</span>' : ''}
</li>`;
  }).join('\n');
  const done = MILESTONES.filter((s) => s.date).length;
  return `<figure class="frise" data-reveal data-frise>
<div class="frise__scroll">
<ol class="frise__track">
${steps}
</ol>
</div>
<figcaption>${done} étapes franchies depuis février 2026, lampes allumées ; les lampes éteintes sont la suite, dans l\'ordre prévu.</figcaption>
</figure>`;
}
