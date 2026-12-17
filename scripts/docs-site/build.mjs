// Builds the public documentation site (docs/, served by GitHub Pages) from the pages of content/<lang>/.
// Usage, from the repository root: node scripts/docs-site/build.mjs
//
// The site has one tree per language (i18n.mjs): English at the root of docs/, French under docs/fr/. Each page of
// content/<lang>/ only holds its article, after a metadata block:
//   <!--
//   title: Install and run
//   description: One sentence for search engines and the site search.
//   -->
// The template (header, sidebar, table of contents, neighbour pages, footer) is written here once, with its texts
// from the dictionaries. The script also applies French typography to French pages, gives headings their ids (an
// English heading takes the id of the French heading at the same place, so anchors match across languages), renders
// code blocks (<pre data-lang data-file>) and writes a search index per language.

import { readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { composer, reference, schemaScript } from './config-page.mjs';
import { commandsList, commandCounts } from './commands-page.mjs';
import { progressBoard, progressStrip, roadmapFrise, suiteCount, benchTable, numbers } from './progress.mjs';
import { writeBlockFiles } from './blocks.mjs';
import { isoFigure, chunkExplorer } from './illustrations.mjs';
import { LANGS, LANG_CODES, SITE_URL, translator, clientStrings, frenchSpaces } from './i18n.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
const out = join(repo, 'docs');
const GITHUB = 'https://github.com/pedrokarim/mc-rs';
/** The language whose headings give their ids to the other languages. */
const ID_LANG = 'fr';

/** Archives of the latest release: GitHub sends releases/latest/download/<archive> to the most recent release, and
 * the archives carry no version number (scripts/release/package.sh). The link stays right at every release
 * without rebuilding the site. */
const DOWNLOADS = {
  windows: `${GITHUB}/releases/latest/download/mc-rs-windows-x64.zip`,
  linux: `${GITHUB}/releases/latest/download/mc-rs-linux-x64.tar.gz`,
  releases: `${GITHUB}/releases`,
};

/** Site map: the order of the sidebar is the order of neighbour pages. Titles: site.sections and site.pages. */
const SECTIONS = [
  { id: 'start', pages: ['overview', 'install', 'configuration'] },
  { id: 'game', pages: ['world', 'gameplay', 'commands'] },
  { id: 'network', pages: ['networking', 'protocol'] },
  { id: 'extend', pages: ['plugins', 'resource-packs', 'menu-forge', 'web-panel'] },
  { id: 'project', pages: ['architecture', 'parity', 'roadmap'] },
];

const PAGES = SECTIONS.flatMap((section) => section.pages.map((slug) => ({ slug, section: section.id })));

/** Scripts that exist once per language, in docs/js/<lang>/. */
const LANG_SCRIPTS = new Set(['config-schema']);

// ── Pixelarticons icons (MIT), read from icons/ ────────────────────────────────────────────────────────

function icon(name, label) {
  const svg = readFileSync(join(here, 'icons', `${name}.svg`), 'utf8');
  const inner = svg.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '').trim();
  const a11y = label ? `role="img" aria-label="${label}"` : 'aria-hidden="true"';
  return `<svg class="icon" viewBox="0 0 24 24" fill="currentColor" ${a11y}>${inner}</svg>`;
}

/** Redstone ore block, 8 × 8 pixels, colors taken from the accent tokens. */
const ORE = `<svg class="ore" viewBox="0 0 8 8" shape-rendering="crispEdges" aria-hidden="true">
<rect width="8" height="8" fill="#7f7f7f"/><rect x="0" y="0" width="3" height="1" fill="#8f8f8f"/><rect x="5" y="2" width="3" height="1" fill="#6f6f6f"/><rect x="1" y="5" width="2" height="1" fill="#8f8f8f"/><rect x="4" y="7" width="4" height="1" fill="#6f6f6f"/><rect x="0" y="3" width="1" height="2" fill="#6f6f6f"/><rect x="6" y="5" width="2" height="1" fill="#8f8f8f"/>
<g class="ore__nugget"><rect x="1" y="1" width="2" height="2"/><rect x="5" y="3" width="2" height="2"/><rect x="2" y="5" width="2" height="2"/><rect x="5" y="6" width="1" height="1"/></g>
<g class="ore__hi"><rect x="1" y="1" width="1" height="1"/><rect x="5" y="3" width="1" height="1"/><rect x="2" y="5" width="1" height="1"/></g>
<g class="ore__lo"><rect x="2" y="2" width="1" height="1"/><rect x="6" y="4" width="1" height="1"/><rect x="3" y="6" width="1" height="1"/></g>
</svg>`;

// ── Reading a page ─────────────────────────────────────────────────────────────────────────────────────

function readPage(lang, slug) {
  const file = join(here, 'content', lang, `${slug}.html`);
  const source = readFileSync(file, 'utf8');
  const match = source.match(/^<!--([\s\S]*?)-->\s*/);
  if (!match) throw new Error(`${lang}/${slug}.html: metadata block missing`);
  const meta = {};
  for (const line of match[1].split('\n')) {
    const [key, ...rest] = line.split(':');
    if (rest.length) meta[key.trim()] = rest.join(':').trim();
  }
  for (const key of ['title', 'description']) {
    if (!meta[key]) throw new Error(`${lang}/${slug}.html: "${key}" missing`);
  }
  return { meta, body: source.slice(match[0].length) };
}

/** Download buttons of the latest release, on the home page and the Install page. */
const downloadButtons = (tr) => `<a class="btn btn-primary" href="${DOWNLOADS.windows}">${icon('download')}${tr.t('site.downloads.windows')}</a>
<a class="btn" href="${DOWNLOADS.linux}">${icon('download')}${tr.t('site.downloads.linux')}</a>`;

/** Line under the buttons: site.js writes the number and date of the latest release in it, read from GitHub.
 * Without the script, or if GitHub does not answer, it stays as it is. */
const releaseMeta = (tr) => `<p class="release-meta"><span data-latest-release>${tr.t('site.downloads.latest')}</span>.
<a href="${DOWNLOADS.releases}">${tr.t('site.downloads.all')}</a></p>`;

/**
 * Relative asset paths of a page (images, files, not links to other pages) written for the English tree; a page
 * of a language folder reaches them one level higher.
 */
function relocateAssets(html, ctx) {
  if (!ctx.dir) return html;
  const up = '../'.repeat(ctx.dir.split('/').filter(Boolean).length);
  return html.replace(/\b(src|href)="(?![a-z]+:|#|\/)([^"]+)"/g, (all, attr, target) => (/\.html(#|$)/.test(target) ? all : `${attr}="${up}${target}"`));
}

/** Replaces the <!-- include: diagrams/x.svg --> by the file, so diagrams follow the theme, the <!-- icon: name -->
 * by the icon, and the generated blocks of the pages. */
function includes(html, ctx) {
  const { tr } = ctx;
  const n = numbers(tr);
  return html
    .replace(/<!--\s*icon:\s*([\w-]+)\s*-->/g, (_, name) => icon(name))
    .replace('<!-- config-composer -->', () => composer(tr))
    .replace('<!-- config-reference -->', () => reference(tr))
    .replace('<!-- commands-list -->', () => commandsList(tr))
    .replace(/\{\{commands\.(\w+)\}\}/g, (_, key) => String(commandCounts[key]))
    .replace('<!-- progress-board -->', () => progressBoard(tr, '', ctx.assetRoot))
    .replace('<!-- progress-strip -->', () => progressStrip(tr, 'pages/', ctx.assetRoot))
    .replace('<!-- roadmap-frise -->', () => roadmapFrise(tr))
    .replace(/<!--\s*download-buttons\s*-->/g, () => downloadButtons(tr))
    .replace(/<!--\s*release-meta\s*-->/g, () => releaseMeta(tr))
    .replace('<!-- bench-table -->', () => benchTable(tr))
    .replace('<!-- chunk-explorer -->', () => chunkExplorer(tr))
    .replace(/<!--\s*iso:\s*([\w-]+)\s*-->/g, (_, name) => isoFigure(tr, name))
    .replace(/\{\{suite\.([\w+-]+)\}\}/g, (_, names) => suiteCount(names))
    .replace(/\{\{n\.([\w.-]+)\}\}/g, (_, key) => {
      if (!(key in n)) throw new Error(`{{n.${key}}}: unknown number (progress.mjs, numbers)`);
      return n[key];
    })
    .replace(/<!--\s*include:\s*([\w./-]+)\s*-->/g, (_, file) => readFileSync(join(here, 'content', ctx.lang, file), 'utf8').trim());
}

// ── French typography, outside code, on French pages only ─────────────────────────────────────────────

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
      return stack.length ? part : frenchSpaces(part);
    })
    .join('');
}

// ── Headings, table of contents ────────────────────────────────────────────────────────────────────────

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

/**
 * Gives every h2 and h3 an id and lists them. Without `ids`, a heading without an id gets the slug of its text;
 * with `ids` (the ids of the same page in ID_LANG), it gets the id at the same place, and both pages must have the
 * same number of headings.
 */
function headings(html, ids, where) {
  const toc = [];
  const used = new Set();
  let index = 0;
  const body = html.replace(/<(h[23])([^>]*)>([\s\S]*?)<\/\1>/g, (all, tag, attrs, inner) => {
    let id = attrs.match(/id="([^"]+)"/)?.[1];
    if (!id) {
      id = ids ? ids[index] : slugify(inner);
      if (!ids) while (used.has(id)) id += '-2';
      attrs += ` id="${id}"`;
    }
    index += 1;
    used.add(id);
    toc.push({ level: tag === 'h2' ? 2 : 3, id, text: stripTags(inner) });
    return `<${tag}${attrs}>${inner}</${tag}>`;
  });
  if (ids && index !== ids.length) throw new Error(`${where}: ${index} headings, ${ids.length} in the ${ID_LANG} page`);
  return { body, toc };
}

// ── Code blocks ────────────────────────────────────────────────────────────────────────────────────────

const escapeHtml = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

/** Minimal highlighting: comments, strings, numbers, TOML headers, common keywords. */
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
        // A comment starts outside a string.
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
      // The \u0000N\u0000 markers of tokens already highlighted are not numbers.
      html = html.replace(/(?<![\w.\-\u0000])(-?\d+(?:\.\d+)?)(?![\w.\u0000])/g, (n) => keep(`<span class="tok-n">${n}</span>`));
      html = html.replace(/\u0000(\d+)\u0000/g, (_, i) => tokens[Number(i)]);
      html = html.replace(/\u0000(\d+)\u0000/g, (_, i) => tokens[Number(i)]);
      if (html.includes('\u0000')) throw new Error(`Highlighting ${lang}: token not restored in "${line}"`);
      return html + tail;
    })
    .join('\n');
}

/** <pre data-lang data-file lang>: a code block with its caption and copy button; `lang` marks a block whose text
 * is in another language than the page (a French server log on an English page). */
function codeBlocks(html, tr) {
  return html.replace(/<pre data-lang="([\w-]+)"(?: data-file="([^"]*)")?(?: lang="([\w-]+)")?>([\s\S]*?)<\/pre>/g, (_, lang, file, textLang, code) => {
    const text = code.replace(/^\n/, '').replace(/\n\s*$/, '');
    const raw = text.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
    const label = file || { toml: 'TOML', yaml: 'YAML', lua: 'Lua', bash: tr.t('site.code.terminal'), sh: tr.t('site.code.terminal'), powershell: 'PowerShell', rust: 'Rust', text: tr.t('site.code.text'), json: 'JSON' }[lang] || lang;
    return `<figure class="code">
<figcaption class="code__head"><span title="${escapeHtml(label)}">${escapeHtml(label)}</span><button class="btn btn-sm" type="button" data-copy>${icon('copy')}<span>${tr.t('client.copy')}</span></button></figcaption>
<pre${textLang ? ` lang="${textLang}"` : ''}><code>${highlight(raw, lang)}</code></pre>
</figure>`;
  });
}

// ── Template ───────────────────────────────────────────────────────────────────────────────────────────

/** Absolute URL of a page of a language, for hreflang links. */
const absolute = (lang, path) => `${SITE_URL}${LANGS[lang].dir}${path === 'index.html' ? '' : path}`;

function head({ title, description, ctx, scripts = [] }) {
  const { tr, assetRoot } = ctx;
  const extra = scripts.map((name) => `<script src="${assetRoot}js/${LANG_SCRIPTS.has(name) ? `${ctx.lang}/` : ''}${name}.js" defer></script>`).join('\n');
  const alternates = [
    ...LANG_CODES.map((lang) => `<link rel="alternate" hreflang="${lang}" href="${absolute(lang, ctx.path)}">`),
    `<link rel="alternate" hreflang="x-default" href="${absolute('en', ctx.path)}">`,
  ].join('\n');
  return `<!DOCTYPE html>
<html lang="${ctx.lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${description}">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${description}">
<meta property="og:locale" content="${tr.locale.replace('-', '_')}">
<meta property="og:image" content="${SITE_URL}img/og.png">
<meta name="theme-color" content="#1b1c21">
<link rel="canonical" href="${absolute(ctx.lang, ctx.path)}">
${alternates}
<link rel="icon" href="${assetRoot}favicon.svg" type="image/svg+xml">
<script>document.documentElement.dataset.theme = localStorage.getItem('theme') ?? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');</script>
<link rel="stylesheet" href="${assetRoot}css/base.css">
<link rel="stylesheet" href="${assetRoot}css/accent-redstone.css">
<link rel="stylesheet" href="${assetRoot}css/components.css">
<link rel="stylesheet" href="${assetRoot}css/site.css">
<script src="${assetRoot}js/${ctx.lang}/strings.js" defer></script>
<script src="${assetRoot}js/site.js" defer></script>
${extra}
</head>`;
}

/** Link to the same page in the other language(s). */
function languageSwitch(ctx) {
  return LANG_CODES.filter((lang) => lang !== ctx.lang)
    .map((lang) => {
      const other = translator(lang);
      const name = other.t('site.language.name');
      return `<a class="btn btn-sm lang-switch" href="${ctx.assetRoot}${LANGS[lang].dir}${ctx.path}" hreflang="${lang}" lang="${lang}" aria-label="${other.t('site.language.switch')}" data-lang-switch><span class="lang-switch__long">${name}</span><span class="lang-switch__short" aria-hidden="true">${lang.toUpperCase()}</span></a>`;
    })
    .join('\n      ');
}

function header(ctx, current) {
  const { tr, langRoot } = ctx;
  const t = (key) => tr.t(`site.header.${key}`);
  const nav = [
    ['index.html', t('home'), 'home'],
    ['pages/install.html', t('start'), 'install'],
    ['pages/overview.html', t('docs'), 'docs'],
  ]
    .map(([href, label, key]) => `<a href="${langRoot}${href}"${key === current ? ' aria-current="page"' : ''}>${label}</a>`)
    .join('\n      ');
  return `<a class="sr-only" href="#main-content">${t('skip')}</a>
<header class="site-header">
  <div class="site-header__inner">
    <a class="wordmark" href="${langRoot}index.html">${ORE}MC-RS</a>
    <nav class="site-nav" aria-label="${t('navLabel')}">
      ${nav}
    </nav>
    <div class="site-header__end">
      ${languageSwitch(ctx)}
      <button class="btn btn-sm search-open" type="button" data-search-open aria-haspopup="dialog">${icon('search')}<span>${t('search')}</span><kbd>/</kbd></button>
      <a class="btn btn-sm btn-icon" href="${GITHUB}" aria-label="${t('github')}">${icon('github')}</a>
      <button class="btn btn-sm btn-icon" type="button" data-theme-toggle aria-label="${tr.t('client.theme.toLight')}">${icon('sun')}${icon('moon')}</button>
      <button class="btn btn-sm btn-icon site-menu-btn" type="button" data-menu aria-expanded="false" aria-label="${tr.t('client.menu.open')}">${icon('menu')}</button>
    </div>
  </div>
</header>
<div class="search" data-search hidden>
  <div class="search__panel" role="dialog" aria-modal="true" aria-label="${t('searchDialog')}">
    <label class="sr-only" for="search-input">${t('search')}</label>
    <input class="input" id="search-input" type="search" placeholder="${t('searchPlaceholder')}" autocomplete="off">
    <ul class="search__results" data-search-results></ul>
  </div>
</div>`;
}

function footer(ctx) {
  const { tr, langRoot, assetRoot } = ctx;
  return `<footer class="site-footer">
  <div class="site-footer__inner">
    <ul class="eco-links" aria-label="${tr.t('site.footer.eco')}">
      <li><a href="https://pedrokarim.github.io/menu-forge/" data-ore="gold">${ORE}Menu Forge</a></li>
      <li><a href="https://mcinfo.ascencia.re" data-ore="diamond">${ORE}MCInfo</a></li>
      <li><a href="${langRoot}index.html" aria-current="true" data-ore="redstone">${ORE}MC-RS</a></li>
    </ul>
    <p>${tr.t('site.footer.legal')}</p>
  </div>
</footer>
<script>window.SITE_ROOT = '${assetRoot}';</script>`;
}

const pageTitle = (tr, slug) => tr.t(`site.pages.${slug}`);

function sidebar(ctx, current) {
  const { tr, langRoot } = ctx;
  const groups = SECTIONS.map((section) => {
    const items = section.pages
      .map((slug) => `<li><a href="${langRoot}pages/${slug}.html"${slug === current ? ' aria-current="page"' : ''}>${pageTitle(tr, slug)}</a></li>`)
      .join('');
    return `<div><h2>${tr.t(`site.sections.${section.id}`)}</h2><ul>${items}</ul></div>`;
  }).join('\n');
  return `<aside class="docs__sidebar">
  <button class="btn docs__sidebar-btn" type="button" data-sidebar aria-expanded="false">${icon('menu')}${tr.t('site.docs.sidebarButton')}</button>
  <nav class="side-nav" aria-label="${tr.t('site.docs.sidebarLabel')}">
${groups}
  </nav>
</aside>`;
}

function tocHtml(tr, toc) {
  if (toc.length < 2) return '<aside class="docs__toc"></aside>';
  const title = tr.t('site.docs.toc');
  const items = toc.map((t) => `<li class="toc-${t.level}"><a href="#${t.id}">${t.text}</a></li>`).join('');
  return `<aside class="docs__toc"><nav aria-label="${title}"><p class="docs__toc-title">${title}</p><ul>${items}</ul></nav></aside>`;
}

function pageNav(ctx, index) {
  const { tr, langRoot } = ctx;
  const prev = PAGES[index - 1];
  const next = PAGES[index + 1];
  const link = (page, label) => (page ? `<a href="${langRoot}pages/${page.slug}.html"><small>${label}</small>${pageTitle(tr, page.slug)}</a>` : '<span></span>');
  return `<nav class="page-nav" aria-label="${tr.t('site.docs.neighbours')}">${link(prev, tr.t('site.docs.previous'))}${link(next, tr.t('site.docs.next'))}</nav>`;
}

function render(body, ctx) {
  const html = codeBlocks(includes(relocateAssets(body, ctx), ctx), ctx.tr);
  return ctx.lang === 'fr' ? frenchTypography(html) : html;
}

/** Paths of a page of `lang`, from docs/: where it is written, and the relative roots it links with. */
function context(lang, path) {
  const tr = translator(lang);
  const depth = (LANGS[lang].dir + path).split('/').length - 1;
  const langDepth = path.split('/').length - 1;
  return { lang, tr, dir: LANGS[lang].dir, path, assetRoot: '../'.repeat(depth), langRoot: '../'.repeat(langDepth) };
}

// ── Build ──────────────────────────────────────────────────────────────────────────────────────────────

/** One search entry per h2 section, with the start of its text. URLs are relative to docs/. */
function indexPage(index, url, title, html) {
  const sections = html.split(/<h2[^>]*id="([^"]+)"[^>]*>([\s\S]*?)<\/h2>/);
  index.push({ url, title, section: '', text: stripTags(sections[0]).slice(0, 400) });
  for (let i = 1; i < sections.length; i += 3) {
    index.push({ url: `${url}#${sections[i]}`, title, section: stripTags(sections[i + 1]), text: stripTags(sections[i + 2]).slice(0, 600) });
  }
}

/** Heading ids of every page in ID_LANG, given to the other languages. */
const pageIds = {};
const ordered = [ID_LANG, ...LANG_CODES.filter((lang) => lang !== ID_LANG)];
let entries = 0;

for (const lang of ordered) {
  const searchIndex = [];
  const dir = join(out, LANGS[lang].dir);
  mkdirSync(join(dir, 'pages'), { recursive: true });
  mkdirSync(join(out, 'js', lang), { recursive: true });

  PAGES.forEach((page, index) => {
    const ctx = context(lang, `pages/${page.slug}.html`);
    const { tr, langRoot } = ctx;
    const { meta, body } = readPage(lang, page.slug);
    const ids = lang === ID_LANG ? null : pageIds[page.slug];
    const { body: content, toc } = headings(render(body, ctx), ids, `${lang}/${page.slug}.html`);
    if (lang === ID_LANG) pageIds[page.slug] = toc.map((h) => h.id);
    const scripts = meta.scripts ? meta.scripts.split(/[\s,]+/) : [];
    const wide = meta.layout === 'wide';
    const html = `${head({ title: `${meta.title} · MC-RS`, description: meta.description, ctx, scripts })}
<body>
${header(ctx, 'docs')}
<div class="docs${wide ? ' docs--wide' : ''}">
${sidebar(ctx, page.slug)}
<main class="docs__content" id="main-content">
  <ol class="crumbs"><li><a href="${langRoot}pages/overview.html">${tr.t('site.header.docs')}</a></li><li>${tr.t(`site.sections.${page.section}`)}</li></ol>
  <article class="panel prose">
${content}
  </article>
  <p class="edit-link"><a href="${GITHUB}/blob/main/scripts/docs-site/content/${lang}/${page.slug}.html">${icon('external-link')}${tr.t('site.docs.edit')}</a></p>
  ${pageNav(ctx, index)}
</main>
${wide ? '' : tocHtml(tr, toc)}
</div>
${footer(ctx)}
</body>
</html>
`;
    writeFileSync(join(dir, 'pages', `${page.slug}.html`), html);
    indexPage(searchIndex, `${LANGS[lang].dir}pages/${page.slug}.html`, pageTitle(tr, page.slug), content);
  });

  // Home page: no sidebar.
  {
    const ctx = context(lang, 'index.html');
    const { meta, body } = readPage(lang, 'index');
    const content = render(body, ctx);
    writeFileSync(
      join(dir, 'index.html'),
      `${head({ title: meta.title, description: meta.description, ctx })}
<body class="home">
${header(ctx, 'home')}
<main id="main-content">
${content}
</main>
${footer(ctx)}
</body>
</html>
`,
    );
    indexPage(searchIndex, `${LANGS[lang].dir}index.html`, ctx.tr.t('site.header.home'), content);
  }

  const tr = translator(lang);
  writeFileSync(join(out, 'js', lang, 'strings.js'), clientStrings(lang));
  writeFileSync(join(out, 'js', lang, 'config-schema.js'), schemaScript(tr));
  writeFileSync(join(out, 'js', lang, 'search-index.js'), `window.SEARCH_INDEX = ${JSON.stringify(searchIndex)};\n`);
  entries += searchIndex.length;
}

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

console.log(`${(PAGES.length + 1) * LANG_CODES.length} pages written to docs/ (${LANG_CODES.join(', ')}), ${entries} search entries.`);
