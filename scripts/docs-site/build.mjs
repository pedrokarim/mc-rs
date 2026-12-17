// Construit le site public de documentation (docs/, publié par GitHub Pages) à partir des pages de content/.
// Usage, depuis la racine du dépôt : node scripts/docs-site/build.mjs
//
// Chaque page de content/ ne contient que son article, précédé d'un bloc de métadonnées :
//   <!--
//   title: Installer et lancer
//   description: Une phrase pour les moteurs de recherche et la recherche du site.
//   -->
// Le gabarit (en-tête, menu latéral, table des matières, pages voisines, pied de page) est écrit ici une
// seule fois. Le script ajoute aussi la typographie française du texte, les identifiants des titres, les
// blocs de code (<pre data-lang data-file>) et l'index de la recherche.

import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { composer, reference, schemaScript } from './config-page.mjs';
import { commandsList, commandCounts } from './commands-page.mjs';
import { progressBoard, progressStrip, roadmapFrise, suiteCount, benchTable, NUMBERS } from './progress.mjs';
import { writeBlockFiles } from './blocks.mjs';
import { isoFigure, chunkExplorer } from './illustrations.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
const out = join(repo, 'docs');
const GITHUB = 'https://github.com/pedrokarim/mc-rs';

/** Archives de la dernière release : GitHub dirige releases/latest/download/<archive> vers la release la plus
 * récente, et les archives ne portent pas de numéro de version (scripts/release/package.sh). Le lien reste
 * juste à chaque release sans reconstruire le site. */
const DOWNLOADS = {
  windows: `${GITHUB}/releases/latest/download/mc-rs-windows-x64.zip`,
  linux: `${GITHUB}/releases/latest/download/mc-rs-linux-x64.tar.gz`,
  releases: `${GITHUB}/releases`,
};

/** Plan du site : l'ordre du menu latéral est celui des pages voisines. */
const SECTIONS = [
  {
    title: 'Démarrer',
    pages: [
      ['overview', 'Présentation'],
      ['install', 'Installer et lancer'],
      ['configuration', 'Configuration'],
    ],
  },
  {
    title: 'Le jeu',
    pages: [
      ['world', 'Monde et génération'],
      ['gameplay', 'Survie et gameplay'],
      ['commands', 'Commandes'],
    ],
  },
  {
    title: 'Réseau',
    pages: [
      ['networking', 'Connexion des joueurs'],
      ['protocol', 'Protocole'],
    ],
  },
  {
    title: 'Étendre le serveur',
    pages: [
      ['plugins', 'Plugins Lua'],
      ['resource-packs', 'Packs et interfaces'],
      ['menu-forge', 'Menu Forge'],
      ['web-panel', 'Panneau web'],
    ],
  },
  {
    title: 'Le projet',
    pages: [
      ['architecture', 'Architecture'],
      ['parity', 'Parité avec BDS'],
      ['roadmap', 'Feuille de route'],
    ],
  },
];

const PAGES = SECTIONS.flatMap((section) => section.pages.map(([slug, title]) => ({ slug, title, section: section.title })));

// ── Icônes Pixelarticons (MIT), lues dans icons/ ───────────────────────────────────────────────────────

function icon(name, label) {
  const svg = readFileSync(join(here, 'icons', `${name}.svg`), 'utf8');
  const inner = svg.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '').trim();
  const a11y = label ? `role="img" aria-label="${label}"` : 'aria-hidden="true"';
  return `<svg class="icon" viewBox="0 0 24 24" fill="currentColor" ${a11y}>${inner}</svg>`;
}

/** Bloc de minerai de redstone, 8 × 8 pixels, couleurs prises dans les jetons d'accent. */
const ORE = `<svg class="ore" viewBox="0 0 8 8" shape-rendering="crispEdges" aria-hidden="true">
<rect width="8" height="8" fill="#7f7f7f"/><rect x="0" y="0" width="3" height="1" fill="#8f8f8f"/><rect x="5" y="2" width="3" height="1" fill="#6f6f6f"/><rect x="1" y="5" width="2" height="1" fill="#8f8f8f"/><rect x="4" y="7" width="4" height="1" fill="#6f6f6f"/><rect x="0" y="3" width="1" height="2" fill="#6f6f6f"/><rect x="6" y="5" width="2" height="1" fill="#8f8f8f"/>
<g class="ore__nugget"><rect x="1" y="1" width="2" height="2"/><rect x="5" y="3" width="2" height="2"/><rect x="2" y="5" width="2" height="2"/><rect x="5" y="6" width="1" height="1"/></g>
<g class="ore__hi"><rect x="1" y="1" width="1" height="1"/><rect x="5" y="3" width="1" height="1"/><rect x="2" y="5" width="1" height="1"/></g>
<g class="ore__lo"><rect x="2" y="2" width="1" height="1"/><rect x="6" y="4" width="1" height="1"/><rect x="3" y="6" width="1" height="1"/></g>
</svg>`;

// ── Lecture d'une page ─────────────────────────────────────────────────────────────────────────────────

function readPage(slug) {
  const source = readFileSync(join(here, 'content', `${slug}.html`), 'utf8');
  const match = source.match(/^<!--([\s\S]*?)-->\s*/);
  if (!match) throw new Error(`${slug}.html : bloc de métadonnées absent`);
  const meta = {};
  for (const line of match[1].split('\n')) {
    const [key, ...rest] = line.split(':');
    if (rest.length) meta[key.trim()] = rest.join(':').trim();
  }
  for (const key of ['title', 'description']) {
    if (!meta[key]) throw new Error(`${slug}.html : « ${key} » manquant`);
  }
  return { meta, body: source.slice(match[0].length) };
}

/** Boutons de téléchargement de la dernière release, sur l'accueil et la page Installer. */
const downloadButtons = () => `<a class="btn btn-primary" href="${DOWNLOADS.windows}">${icon('download')}Télécharger pour Windows</a>
<a class="btn" href="${DOWNLOADS.linux}">${icon('download')}Télécharger pour Linux</a>`;

/** Ligne sous les boutons : site.js y écrit le numéro et la date de la dernière release, lus sur GitHub. Sans
 * script, ou si GitHub ne répond pas, elle reste telle quelle. */
const releaseMeta = () => `<p class="release-meta"><span data-latest-release>Dernière version publiée sur GitHub</span>.
<a href="${DOWNLOADS.releases}">Toutes les versions et leurs notes</a></p>`;

/** Remplace les <!-- include: diagrams/x.svg --> par le fichier, pour que les schémas suivent le thème, les
 * <!-- icon: nom --> par l'icône, et les blocs générés des pages Configuration et Commandes. */
function includes(html) {
  return html
    .replace(/<!--\s*icon:\s*([\w-]+)\s*-->/g, (_, name) => icon(name))
    .replace('<!-- config-composer -->', composer)
    .replace('<!-- config-reference -->', reference)
    .replace('<!-- commands-list -->', commandsList)
    .replace(/\{\{commands\.(\w+)\}\}/g, (_, key) => String(commandCounts[key]))
    .replace('<!-- progress-board -->', progressBoard())
    .replace('<!-- progress-strip -->', progressStrip())
    .replace('<!-- roadmap-frise -->', roadmapFrise())
    .replace(/<!--\s*download-buttons\s*-->/g, downloadButtons)
    .replace(/<!--\s*release-meta\s*-->/g, releaseMeta)
    .replace('<!-- bench-table -->', benchTable)
    .replace('<!-- chunk-explorer -->', chunkExplorer)
    .replace(/<!--\s*iso:\s*([\w-]+)\s*-->/g, (_, name) => isoFigure(name))
    .replace(/\{\{suite\.([\w+-]+)\}\}/g, (_, names) => suiteCount(names))
    .replace(/\{\{n\.([\w.-]+)\}\}/g, (_, key) => {
      if (!(key in NUMBERS)) throw new Error(`{{n.${key}}} : nombre inconnu (progress.mjs, NUMBERS)`);
      return NUMBERS[key];
    })
    .replace(/<!--\s*include:\s*([\w./-]+)\s*-->/g, (_, file) => readFileSync(join(here, 'content', file), 'utf8').trim());
}

// ── Typographie française, hors code ───────────────────────────────────────────────────────────────────

const NBSP = ' ';
const RAW = new Set(['pre', 'code', 'script', 'style', 'kbd', 'samp']);

function frenchTypography(html) {
  const parts = html.split(/(<[^>]+>)/);
  const stack = [];
  return parts
    .map((part) => {
      if (part.startsWith('<')) {
        const tag = part.match(/^<\/?([a-zA-Z0-9]+)/)?.[1]?.toLowerCase();
        if (tag && RAW.has(tag) && !part.endsWith('/>')) {
          if (part.startsWith('</')) stack.pop();
          else stack.push(tag);
        }
        return part;
      }
      if (stack.length) return part;
      return part
        .replace(/ ([:;!?»%])/g, `${NBSP}$1`)
        .replace(/« /g, `«${NBSP}`)
        .replace(/(\d) (\d{3})(?!\d)/g, `$1${NBSP}$2`);
    })
    .join('');
}

// ── Titres, table des matières ─────────────────────────────────────────────────────────────────────────

function slugify(text) {
  return text
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/<[^>]+>/g, '')
    .replace(/&[a-z]+;/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
}

const stripTags = (html) => html.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();

function headings(html) {
  const toc = [];
  const used = new Set();
  const body = html.replace(/<(h[23])([^>]*)>([\s\S]*?)<\/\1>/g, (all, tag, attrs, inner) => {
    let id = attrs.match(/id="([^"]+)"/)?.[1];
    if (!id) {
      id = slugify(inner);
      while (used.has(id)) id += '-2';
      attrs += ` id="${id}"`;
    }
    used.add(id);
    toc.push({ level: tag === 'h2' ? 2 : 3, id, text: stripTags(inner) });
    return `<${tag}${attrs}>${inner}</${tag}>`;
  });
  return { body, toc };
}

// ── Blocs de code ──────────────────────────────────────────────────────────────────────────────────────

const escapeHtml = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

/** Coloration minimale : commentaires, chaînes, nombres, en-têtes TOML, mots-clés courants. */
function highlight(code, lang) {
  const comment = { toml: '#', yaml: '#', bash: '#', powershell: '#', lua: '--', rust: '//', text: null }[lang] ?? null;
  const keywords = {
    lua: /\b(local|function|end|return|if|then|else|elseif|for|in|do|nil|true|false|and|or|not)\b/g,
    rust: /\b(fn|let|mut|pub|struct|impl|match|use|mod|if|else|return|true|false)\b/g,
    toml: /\b(true|false)\b/g,
    yaml: /\b(true|false)\b/g,
  }[lang];
  return code
    .split('\n')
    .map((line) => {
      let rest = line;
      let tail = '';
      if (comment) {
        // Un commentaire commence hors d'une chaîne.
        let inString = false;
        for (let i = 0; i < line.length; i += 1) {
          if (line[i] === '"') inString = !inString;
          if (!inString && line.startsWith(comment, i)) {
            rest = line.slice(0, i);
            tail = `<span class="tok-c">${escapeHtml(line.slice(i))}</span>`;
            break;
          }
        }
      }
      const tokens = [];
      const keep = (html) => `\u0000${tokens.push(html) - 1}\u0000`;
      let html = rest.replace(/"(?:[^"\\]|\\.)*"/g, (s) => keep(`<span class="tok-s">${escapeHtml(s)}</span>`));
      if (lang === 'toml') html = html.replace(/^(\s*)(\[[^\]]+\])/, (_, sp, h) => sp + keep(`<span class="tok-k">${escapeHtml(h)}</span>`));
      html = escapeHtml(html);
      if (keywords) html = html.replace(keywords, (k) => keep(`<span class="tok-k">${k}</span>`));
      // Les marqueurs \u0000N\u0000 des jetons déjà colorés ne sont pas des nombres.
      html = html.replace(/(?<![\w.\-\u0000])(-?\d+(?:\.\d+)?)(?![\w.\u0000])/g, (n) => keep(`<span class="tok-n">${n}</span>`));
      html = html.replace(/\u0000(\d+)\u0000/g, (_, i) => tokens[Number(i)]);
      html = html.replace(/\u0000(\d+)\u0000/g, (_, i) => tokens[Number(i)]);
      if (html.includes('\u0000')) throw new Error(`Coloration ${lang} : jeton non restitué dans « ${line} »`);
      return html + tail;
    })
    .join('\n');
}

function codeBlocks(html) {
  return html.replace(/<pre data-lang="([\w-]+)"(?: data-file="([^"]*)")?>([\s\S]*?)<\/pre>/g, (_, lang, file, code) => {
    const text = code.replace(/^\n/, '').replace(/\n\s*$/, '');
    const raw = text.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
    const label = file || { toml: 'TOML', yaml: 'YAML', lua: 'Lua', bash: 'Terminal', sh: 'Terminal', powershell: 'PowerShell', rust: 'Rust', text: 'Texte', json: 'JSON' }[lang] || lang;
    return `<figure class="code">
<figcaption class="code__head"><span title="${escapeHtml(label)}">${escapeHtml(label)}</span><button class="btn btn-sm" type="button" data-copy>${icon('copy')}<span>Copier</span></button></figcaption>
<pre><code>${highlight(raw, lang)}</code></pre>
</figure>`;
  });
}

// ── Gabarit ────────────────────────────────────────────────────────────────────────────────────────────

function head({ title, description, root, scripts = [] }) {
  const extra = scripts.map((name) => `<script src="${root}js/${name}.js" defer></script>`).join('\n');
  return `<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${description}">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${description}">
<meta property="og:image" content="https://pedrokarim.github.io/mc-rs/img/og.png">
<meta name="theme-color" content="#1b1c21">
<link rel="icon" href="${root}favicon.svg" type="image/svg+xml">
<script>document.documentElement.dataset.theme = localStorage.getItem('theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');</script>
<link rel="stylesheet" href="${root}css/base.css">
<link rel="stylesheet" href="${root}css/accent-redstone.css">
<link rel="stylesheet" href="${root}css/components.css">
<link rel="stylesheet" href="${root}css/site.css">
<script src="${root}js/site.js" defer></script>
${extra}
</head>`;
}

function header(root, current) {
  const nav = [
    ['', 'Accueil', 'home'],
    ['pages/install.html', 'Démarrer', 'install'],
    ['pages/overview.html', 'Documentation', 'docs'],
  ]
    .map(([href, label, key]) => `<a href="${root}${href || 'index.html'}"${key === current ? ' aria-current="page"' : ''}>${label}</a>`)
    .join('\n      ');
  return `<a class="sr-only" href="#contenu">Aller au contenu</a>
<header class="site-header">
  <div class="site-header__inner">
    <a class="wordmark" href="${root}index.html">${ORE}MC-RS</a>
    <nav class="site-nav" aria-label="Principale">
      ${nav}
    </nav>
    <div class="site-header__end">
      <button class="btn btn-sm search-open" type="button" data-search-open aria-haspopup="dialog">${icon('search')}<span>Rechercher</span><kbd>/</kbd></button>
      <a class="btn btn-sm btn-icon" href="${GITHUB}" aria-label="Dépôt GitHub">${icon('github')}</a>
      <button class="btn btn-sm btn-icon" type="button" data-theme-toggle aria-label="Passer au thème clair">${icon('sun')}${icon('moon')}</button>
      <button class="btn btn-sm btn-icon site-menu-btn" type="button" data-menu aria-expanded="false" aria-label="Ouvrir le menu">${icon('menu')}</button>
    </div>
  </div>
</header>
<div class="search" data-search hidden>
  <div class="search__panel" role="dialog" aria-modal="true" aria-label="Rechercher dans la documentation">
    <label class="sr-only" for="search-input">Rechercher</label>
    <input class="input" id="search-input" type="search" placeholder="Rechercher : NetherNet, server.toml, /menu…" autocomplete="off">
    <ul class="search__results" data-search-results></ul>
  </div>
</div>`;
}

function footer(root) {
  return `<footer class="site-footer">
  <div class="site-footer__inner">
    <ul class="eco-links" aria-label="Les sites de l'écosystème">
      <li><a href="https://pedrokarim.github.io/menu-forge/" data-ore="gold">${ORE}Menu Forge</a></li>
      <li><a href="https://mcinfo.ascencia.re" data-ore="diamond">${ORE}MCInfo</a></li>
      <li><a href="${root}index.html" aria-current="true" data-ore="redstone">${ORE}MC-RS</a></li>
    </ul>
    <p>Licence MIT. Minecraft est une marque de Mojang ; MC-RS n'est ni affilié à Mojang ni approuvé par Mojang.</p>
  </div>
</footer>
<script>window.SITE_ROOT = '${root}';</script>`;
}

function sidebar(root, current) {
  const groups = SECTIONS.map((section) => {
    const items = section.pages
      .map(([slug, title]) => `<li><a href="${root}pages/${slug}.html"${slug === current ? ' aria-current="page"' : ''}>${title}</a></li>`)
      .join('');
    return `<div><h2>${section.title}</h2><ul>${items}</ul></div>`;
  }).join('\n');
  return `<aside class="docs__sidebar">
  <button class="btn docs__sidebar-btn" type="button" data-sidebar aria-expanded="false">${icon('menu')}Pages de la documentation</button>
  <nav class="side-nav" aria-label="Documentation">
${groups}
  </nav>
</aside>`;
}

function tocHtml(toc) {
  if (toc.length < 2) return '<aside class="docs__toc"></aside>';
  const items = toc.map((t) => `<li class="toc-${t.level}"><a href="#${t.id}">${t.text}</a></li>`).join('');
  return `<aside class="docs__toc"><nav aria-label="Sur cette page"><p class="docs__toc-title">Sur cette page</p><ul>${items}</ul></nav></aside>`;
}

function pageNav(index, root) {
  const prev = PAGES[index - 1];
  const next = PAGES[index + 1];
  const link = (page, label) => (page ? `<a href="${root}pages/${page.slug}.html"><small>${label}</small>${page.title}</a>` : '<span></span>');
  return `<nav class="page-nav" aria-label="Pages voisines">${link(prev, 'Page précédente')}${link(next, 'Page suivante')}</nav>`;
}

function render(body) {
  return frenchTypography(codeBlocks(includes(body)));
}

// ── Construction ───────────────────────────────────────────────────────────────────────────────────────

const searchIndex = [];

function indexPage(url, title, toc, html) {
  // Une entrée par section h2, avec le début de son texte.
  const sections = html.split(/<h2[^>]*id="([^"]+)"[^>]*>([\s\S]*?)<\/h2>/);
  searchIndex.push({ url, title, section: '', text: stripTags(sections[0]).slice(0, 400) });
  for (let i = 1; i < sections.length; i += 3) {
    searchIndex.push({ url: `${url}#${sections[i]}`, title, section: stripTags(sections[i + 1]), text: stripTags(sections[i + 2]).slice(0, 600) });
  }
}

mkdirSync(join(out, 'pages'), { recursive: true });

PAGES.forEach((page, index) => {
  const { meta, body } = readPage(page.slug);
  const root = '../';
  const { body: content, toc } = headings(render(body));
  const scripts = meta.scripts ? meta.scripts.split(/[\s,]+/) : [];
  const wide = meta.layout === 'wide';
  const html = `${head({ title: `${meta.title} · MC-RS`, description: meta.description, root, scripts })}
<body>
${header(root, 'docs')}
<div class="docs${wide ? ' docs--wide' : ''}">
${sidebar(root, page.slug)}
<main class="docs__content" id="contenu">
  <ol class="crumbs"><li><a href="${root}pages/overview.html">Documentation</a></li><li>${page.section}</li></ol>
  <article class="panel prose">
${content}
  </article>
  <p class="edit-link"><a href="${GITHUB}/blob/main/scripts/docs-site/content/${page.slug}.html">${icon('external-link')}Modifier cette page sur GitHub</a></p>
  ${pageNav(index, root)}
</main>
${wide ? '' : tocHtml(toc)}
</div>
${footer(root)}
</body>
</html>
`;
  writeFileSync(join(out, 'pages', `${page.slug}.html`), html);
  indexPage(`pages/${page.slug}.html`, page.title, toc, content);
});

// Accueil : pas de menu latéral.
{
  const { meta, body } = readPage('index');
  const root = '';
  const content = render(body);
  const current = 'home';
  writeFileSync(
    join(out, 'index.html'),
    `${head({ title: meta.title, description: meta.description, root })}
<body class="home">
${header(root, current)}
<main id="contenu">
${content}
</main>
${footer(root)}
</body>
</html>
`,
  );
  indexPage('index.html', 'Accueil', [], content);
}

writeFileSync(join(out, 'js', 'config-schema.js'), schemaScript());
writeFileSync(join(out, 'js', 'search-index.js'), `window.SEARCH_INDEX = ${JSON.stringify(searchIndex)};\n`);
writeFileSync(
  join(out, 'favicon.svg'),
  ORE.replace('<svg class="ore"', '<svg xmlns="http://www.w3.org/2000/svg"')
    .replace('class="ore__nugget"', 'fill="#f04438"')
    .replace('class="ore__hi"', 'fill="#ff9a8f"')
    .replace('class="ore__lo"', 'fill="#8a160d"')
    .replace(' aria-hidden="true"', ''),
);
writeBlockFiles(join(out, 'img', 'blocks'));
if (!existsSync(join(out, '.nojekyll'))) writeFileSync(join(out, '.nojekyll'), '');

console.log(`${PAGES.length + 1} pages écrites dans docs/, ${searchIndex.length} entrées de recherche.`);
