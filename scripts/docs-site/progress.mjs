// État d'avancement et frise de la feuille de route, rendus à la construction.
//
// Les chiffres du banc ne sont pas recopiés : ils sont lus dans dev-docs/38-PARITE-BDS.md (bloc écrit par
// `bds-capture parity`, puis tableau « Résultats » de la partie de survie, plus récent). Les mesures de
// génération viennent des relevés de la page Monde et du document 14 ; elles sont écrites ici, une seule fois.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { blockSvg } from './blocks.mjs';
import { commandCounts } from './commands-page.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const parityDoc = readFileSync(join(here, '..', '..', 'dev-docs', '38-PARITE-BDS.md'), 'utf8');

// ── Lecture du banc ────────────────────────────────────────────────────────────────────────────────────

/** Réussis et total par suite, dans le bloc écrit par `bds-capture parity`. */
function benchSuites() {
  const start = parityDoc.indexOf('<!-- parity:début');
  if (start < 0) throw new Error('38-PARITE-BDS.md : bloc « parity:début » introuvable');
  const suites = {};
  const block = parityDoc.slice(start);
  for (const m of block.matchAll(/### Suite `([^`]+)`([\s\S]*?)(?=### Suite|<!-- parity:fin|$)/g)) {
    const rows = [...m[2].matchAll(/^\| `[^`]+` \| [^|]+ \| ([^|]+) \|/gm)];
    suites[m[1]] = { ok: rows.filter((r) => r[1].includes('réussi')).length, total: rows.length };
  }
  return suites;
}

/** Tableau « Résultats » de la partie de survie : la dernière partie complète, plus récente que le bloc. */
function survivalRun() {
  const section = parityDoc.slice(parityDoc.indexOf('### Résultats'), parityDoc.indexOf('## État'));
  const rows = [...section.matchAll(/^\| [^|]+ \| (\d+) \/ (\d+) \|/gm)];
  if (!rows.length) throw new Error('38-PARITE-BDS.md : tableau des résultats de survie introuvable');
  return rows.reduce((acc, r) => ({ ok: acc.ok + Number(r[1]), total: acc.total + Number(r[2]) }), { ok: 0, total: 0 });
}

const suites = benchSuites();
const sum = (...names) =>
  names.reduce((acc, n) => {
    if (!suites[n]) throw new Error(`38-PARITE-BDS.md : suite « ${n} » absente`);
    return { ok: acc.ok + suites[n].ok, total: acc.total + suites[n].total };
  }, { ok: 0, total: 0 });

const survival = survivalRun();
const bench = Object.values(suites).reduce((a, s) => ({ ok: a.ok + s.ok, total: a.total + s.total }), { ok: 0, total: 0 });

// ── Données ────────────────────────────────────────────────────────────────────────────────────────────

/**
 * Une ligne par domaine. `ok`/`total` pour un compte, `percent` pour une part mesurée ; `note` dit ce qui est
 * compté, `href` mène à la page qui en parle, `block` est le bloc dont sa barre est faite (blocks.mjs).
 */
export const DOMAINS = [
  {
    group: 'Le jeu, rejoué contre BDS',
    rows: [
      { name: 'Partie de survie', block: 'log', href: 'gameplay.html', ...survival, note: 'vérifications identiques, des premières bûches au Nether, redstone et cultures comprises' },
      { name: 'Commandes', block: 'command', href: 'commands.html', ok: commandCounts.handled, total: commandCounts.vanilla, note: 'commandes de BDS exécutées ; les autres sont annoncées avec leur complétion' },
      { name: 'Règles de jeu', block: 'bookshelf', href: 'gameplay.html#manque', ok: 30, total: 39, note: 'règles appliquées comme chez BDS ; restent surtout celles des blocs de commande' },
      { name: 'Postes de travail et conteneurs', block: 'furnace', href: 'parity.html', ...sum('postes'), note: 'harnais identiques : établi, fours, enclume, coffres, entonnoirs' },
      { name: 'Inventaire, objets, flèches, mobs', block: 'chest', href: 'parity.html', ...sum('inventaire', 'objets-au-sol', 'fleches', 'mobs'), note: 'harnais identiques' },
      { name: 'Connexion et paquets de départ', block: 'redstone', href: 'networking.html', ...sum('connexion'), note: 'harnais identiques ; ordre des paquets, objets et recettes encore repris de dragonfly' },
    ],
  },
  {
    group: 'Le monde, comparé bloc à bloc',
    rows: [
      { name: 'Biomes de l\'Overworld', block: 'grass', href: 'world.html', percent: 99.4, note: 'des colonnes ont le même biome que chez BDS, même graine' },
      { name: 'Eau et cavités', block: 'water', href: 'world.html', percent: 99.6, note: 'des blocs d\'eau et d\'air des aquifères aux mêmes places' },
      { name: 'Nether', block: 'netherrack', href: 'world.html#nether', percent: 99.6, note: 'des blocs identiques dans la zone la moins fidèle des trois relevées' },
      { name: 'Île centrale de l\'End', block: 'endstone', href: 'world.html#end', percent: 100, note: 'des blocs identiques' },
      { name: 'Structures', block: 'stonebricks', href: 'world.html#structures', ok: 8, total: 12, note: 'familles de structures construites comme chez BDS ; villages, cités antiques et portails en ruine encore proches' },
    ],
  },
];

export const BENCH = bench;

/** « réussis / total » d'une ou plusieurs suites, pour les tableaux écrits dans les pages : {{suite.postes}}. */
export const suiteCount = (names) => {
  const r = names === 'survie' ? survival : sum(...names.split('+'));
  return `${r.ok} / ${r.total}`;
};
export const SURVIVAL = survival;

// ── Rendu ──────────────────────────────────────────────────────────────────────────────────────────────

const pct = (row) => (row.percent ?? (100 * row.ok) / row.total);
const fr = (n, digits = 1) => n.toLocaleString('fr-FR', { maximumFractionDigits: digits });

function meter(row, root, imgRoot) {
  const value = pct(row);
  const shown = row.percent !== undefined ? `${fr(row.percent)} %` : `${row.ok} sur ${row.total}`;
  const done = value >= 100;
  const label = `${row.name} : ${shown}, ${row.note}`;
  return `<li class="meter${done ? ' meter--done' : ''}" style="--v: ${value.toFixed(2)}">
  <div class="meter__head"><a class="meter__name" href="${root}${row.href}">${row.name}</a><span class="meter__value">${shown}</span></div>
  <div class="meter__bar" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${value.toFixed(1)}" aria-label="${label.replace(/"/g, '&quot;')}"><span class="meter__fill" style="background-image: url(${imgRoot}img/blocks/${row.block}.svg)"></span></div>
  <p class="meter__note">${row.note}</p>
</li>`;
}

/** Tableau de bord de la page Présentation : tous les domaines, par groupe. */
export function progressBoard(root = '', imgRoot = '../') {
  return DOMAINS.map(
    (d) => `<section class="meters-group">
<h3>${d.group}</h3>
<ul class="meters" data-reveal>
${d.rows.map((r) => meter(r, root, imgRoot)).join('\n')}
</ul>
</section>`,
  ).join('\n');
}

/** Bande de l'accueil : quatre domaines choisis, sans les notes. */
export function progressStrip(root = 'pages/', imgRoot = '') {
  const pick = ['Partie de survie', 'Commandes', 'Biomes de l\'Overworld', 'Nether'];
  const rows = DOMAINS.flatMap((d) => d.rows).filter((r) => pick.includes(r.name));
  return `<ul class="meters meters--strip" data-reveal>
${rows.map((r) => meter(r, root, imgRoot)).join('\n')}
</ul>`;
}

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
  { date: '2026-12-06', title: 'Monde vivant', text: 'Mobs sauvegardés, bastions, événements des plugins.', now: true },
  { phase: 'Étape 1', title: 'Essai du vrai jeu', text: 'Minecraft 1.26.6x en NetherNet sur MC-RS.' },
  { phase: 'Étape 1', title: 'Villages', text: 'Lits, cloches et postes répartis entre villageois, comme BDS.' },
  { phase: 'Étape 1', title: 'Liquides et décor', text: 'Écoulement, arbres et fleurs aux places de BDS.' },
  { phase: 'Étape 1', title: 'Paquets de BDS', text: 'Ordre de connexion, registre d\'objets, inventaire créatif.' },
  { phase: 'Étape 2', title: 'Plugins dans le monde', text: 'Lire et poser des blocs, créer des entités sans commande.' },
  { phase: 'Étape 2', title: 'Contenu ajouté', text: 'Objets, blocs et entités envoyés au jeu à la connexion.' },
  { phase: 'Étape 2', title: 'Interfaces et mécaniques', text: 'Menus, dégâts, faim, apparitions changés par un plugin.' },
];

const MONTHS = ['janvier', 'février', 'mars', 'avril', 'mai', 'juin', 'juillet', 'août', 'septembre', 'octobre', 'novembre', 'décembre'];
const longDate = (iso) => {
  const [y, m, d] = iso.split('-').map(Number);
  return `${d === 1 ? '1er' : d} ${MONTHS[m - 1]} ${y}`;
};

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
