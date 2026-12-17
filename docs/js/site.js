// Shared site behavior: theme, folded menus, table of contents, code copy, search, latest release. Texts come from
// js/<lang>/strings.js (window.I18N), generated from the site dictionaries.
(() => {
  const root = document.documentElement;
  const { t, locale, lang } = window.I18N;

  // Thème : le script du <head> l'a déjà posé avant le rendu ; ici, le bouton le change.
  const themeButton = document.querySelector('[data-theme-toggle]');
  const labelTheme = () => {
    themeButton?.setAttribute('aria-label', t(root.dataset.theme === 'dark' ? 'theme.toLight' : 'theme.toDark'));
  };
  labelTheme();
  themeButton?.addEventListener('click', () => {
    root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark';
    localStorage.setItem('theme', root.dataset.theme);
    labelTheme();
  });

  // Language switch: headings have the same ids in every language, so the section being read follows.
  for (const link of document.querySelectorAll('[data-lang-switch]')) {
    link.addEventListener('click', () => {
      if (location.hash) link.hash = location.hash;
    });
  }

  // Menu de l'en-tête et menu latéral, repliés sur petit écran.
  const toggle = (button, target, labels) => {
    button?.addEventListener('click', () => {
      const open = button.getAttribute('aria-expanded') !== 'true';
      button.setAttribute('aria-expanded', String(open));
      if (labels) button.setAttribute('aria-label', open ? labels[1] : labels[0]);
      target.dataset.open = String(open);
    });
  };
  toggle(document.querySelector('[data-menu]'), document.querySelector('.site-nav'), [t('menu.open'), t('menu.close')]);
  toggle(document.querySelector('[data-sidebar]'), document.querySelector('.docs__sidebar'));

  // Table des matières : la section lue est mise en avant.
  const tocLinks = [...document.querySelectorAll('.docs__toc a')];
  if (tocLinks.length) {
    const targets = tocLinks.map((a) => document.getElementById(decodeURIComponent(a.hash.slice(1)))).filter(Boolean);
    const update = () => {
      const limit = 120;
      let current = targets[0];
      for (const t of targets) if (t.getBoundingClientRect().top < limit) current = t;
      for (const a of tocLinks) a.toggleAttribute('aria-current', a.hash === `#${current?.id}`);
      for (const a of tocLinks) if (a.hasAttribute('aria-current')) a.setAttribute('aria-current', 'true');
    };
    addEventListener('scroll', update, { passive: true });
    update();
  }

  // Copie des blocs de code.
  for (const button of document.querySelectorAll('[data-copy]')) {
    button.addEventListener('click', async () => {
      const code = button.closest('.code').querySelector('code').innerText;
      await navigator.clipboard.writeText(code);
      const label = button.querySelector('span');
      label.textContent = t('copied');
      setTimeout(() => (label.textContent = t('copy')), 2000);
    });
  }

  // Barres d'avancement et frise : remplies ou allumées quand elles entrent dans la fenêtre. Sans ce script,
  // elles sont affichées pleines ; data-reveal-ready ne les vide qu'une fois l'observateur en place.
  const reveals = document.querySelectorAll('[data-reveal]');
  if (reveals.length && 'IntersectionObserver' in window && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          entry.target.setAttribute('data-revealed', '');
          observer.unobserve(entry.target);
        }
      },
      { threshold: 0.25 },
    );
    for (const el of reveals) {
      el.setAttribute('data-reveal-ready', '');
      observer.observe(el);
    }
  }

  // Frise : l'étape du jour est amenée vers la droite de la partie visible, après les dernières étapes franchies.
  for (const frise of document.querySelectorAll('[data-frise]')) {
    const scroller = frise.querySelector('.frise__scroll');
    const now = frise.querySelector('[data-now]');
    if (scroller && now && scroller.scrollWidth > scroller.clientWidth) {
      const left = now.getBoundingClientRect().left - scroller.getBoundingClientRect().left + scroller.scrollLeft;
      scroller.scrollLeft = Math.max(0, left - scroller.clientWidth * 0.62);
    }
  }

  // Search: the index of the page's language (js/<lang>/search-index.js) is only loaded on first opening. Its URLs
  // are relative to the site root.
  const box = document.querySelector('[data-search]');
  const input = document.getElementById('search-input');
  const list = document.querySelector('[data-search-results]');
  let index = null;
  let selected = -1;

  const loadIndex = () =>
    new Promise((resolve) => {
      if (index) return resolve(index);
      const script = document.createElement('script');
      script.src = `${window.SITE_ROOT}js/${lang}/search-index.js`;
      script.onload = () => resolve((index = window.SEARCH_INDEX));
      document.head.append(script);
    });

  const fold = (s) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
  const escape = (s) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

  function excerpt(text, words) {
    const folded = fold(text);
    const at = Math.max(0, ...words.map((w) => folded.indexOf(w)));
    const start = Math.max(0, at - 60);
    let snippet = escape((start ? '…' : '') + text.slice(start, start + 160) + '…');
    for (const w of words) {
      snippet = snippet.replace(new RegExp(`(${w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')})`, 'gi'), '<mark>$1</mark>');
    }
    return snippet;
  }

  function search() {
    const words = fold(input.value).split(/\s+/).filter((w) => w.length > 1);
    selected = -1;
    if (!words.length) {
      list.innerHTML = '';
      return;
    }
    const hits = index
      .map((entry) => {
        const haystack = fold(`${entry.title} ${entry.section} ${entry.text}`);
        if (!words.every((w) => haystack.includes(w))) return null;
        const inTitle = words.filter((w) => fold(`${entry.title} ${entry.section}`).includes(w)).length;
        return { entry, score: inTitle * 10 - haystack.length / 1000 };
      })
      .filter(Boolean)
      .sort((a, b) => b.score - a.score)
      .slice(0, 12);
    list.innerHTML = hits.length
      ? hits
          .map(({ entry }) => `<li><a href="${window.SITE_ROOT}${entry.url}"><strong>${escape(entry.section || entry.title)}</strong>${entry.section ? `<small>${escape(entry.title)}</small>` : ''}<span>${excerpt(entry.text, words)}</span></a></li>`)
          .join('')
      : `<li class="search__empty">${escape(t('search.empty'))}</li>`;
  }

  async function open() {
    box.hidden = false;
    input.focus();
    await loadIndex();
    search();
  }

  const close = () => {
    box.hidden = true;
  };

  document.querySelector('[data-search-open]')?.addEventListener('click', open);
  input?.addEventListener('input', search);
  box?.addEventListener('click', (event) => {
    if (event.target === box) close();
  });
  addEventListener('keydown', (event) => {
    if (event.key === '/' && box.hidden && !/input|textarea/i.test(document.activeElement.tagName)) {
      event.preventDefault();
      open();
    } else if (event.key === 'Escape' && !box.hidden) {
      close();
    } else if (!box.hidden && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      const links = [...list.querySelectorAll('a')];
      if (!links.length) return;
      event.preventDefault();
      selected = (selected + (event.key === 'ArrowDown' ? 1 : -1) + links.length) % links.length;
      links.forEach((a, i) => a.setAttribute('aria-selected', String(i === selected)));
      links[selected].scrollIntoView({ block: 'nearest' });
    } else if (!box.hidden && event.key === 'Enter' && selected >= 0) {
      list.querySelectorAll('a')[selected].click();
    }
  });

  // Numéro et date de la dernière release, lus sur l'API de GitHub (60 requêtes par heure et par adresse sans
  // compte) et gardés le temps de la session. Si GitHub ne répond pas, le texte d'origine reste.
  const releaseLabels = document.querySelectorAll('[data-latest-release]');
  if (releaseLabels.length) {
    const show = ({ tag, date }) => {
      const day = new Date(date).toLocaleDateString(locale, { day: 'numeric', month: 'long', year: 'numeric' });
      for (const label of releaseLabels) label.textContent = t('release', { version: tag.replace(/^v/, ''), date: day });
    };
    const cached = sessionStorage.getItem('latest-release');
    if (cached) {
      show(JSON.parse(cached));
    } else {
      fetch('https://api.github.com/repos/pedrokarim/mc-rs/releases/latest', { headers: { Accept: 'application/vnd.github+json' } })
        .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
        .then(({ tag_name: tag, published_at: date }) => {
          sessionStorage.setItem('latest-release', JSON.stringify({ tag, date }));
          show({ tag, date });
        })
        .catch(() => {});
    }
  }
})();
