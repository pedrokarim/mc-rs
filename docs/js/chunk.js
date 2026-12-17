// Chunk column, Protocol page: picking a sub-chunk shows its palette, and the two buttons replay how MC-RS and BDS
// send the column. Without this script, the column and both packet lists stay shown.
(() => {
  const { t, locale } = window.I18N;
  const figure = document.querySelector('[data-chunk]');
  if (!figure) return;
  const subs = JSON.parse(figure.dataset.chunk);
  const range = figure.querySelector('[data-chunk-range]');
  const output = figure.querySelector('[data-chunk-index]');
  const detail = figure.querySelector('[data-chunk-detail]');
  const cubes = [...figure.querySelectorAll('.chunk__cube')];
  const buttons = [...figure.querySelectorAll('[data-chunk-send]')];
  const lists = [...figure.querySelectorAll('[data-chunk-list]')];
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const fmt = (n) => n.toLocaleString(locale);
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

  function select(index) {
    const sub = subs.find((s) => s.index === index);
    range.value = String(index);
    output.textContent = String(index);
    for (const cube of cubes) cube.classList.toggle('is-selected', Number(cube.dataset.index) === index);
    const from = index * 16;
    const head = t('chunk.head', { index, from, to: from + 15, blocks: fmt(4096) });
    if (sub.bits === 0) {
      detail.innerHTML = `${head}${t('chunk.single', { state: esc(sub.palette[0]) })}`;
      return;
    }
    const chips = sub.palette.map((name, i) => `<li><span class="chunk__slot">${i}</span><code>${esc(name)}</code></li>`).join('');
    const text = t('chunk.palette', { states: sub.palette.length, n: sub.bits, bytes: fmt(sub.bytes), blocks: fmt(4096) });
    detail.innerHTML = `${head}${text}<ol class="chunk__palette">${chips}</ol>`;
  }

  range.addEventListener('input', () => select(Number(range.value)));
  for (const cube of cubes) {
    cube.addEventListener('click', () => {
      select(Number(cube.dataset.index));
      range.focus();
    });
  }

  // Envoi rejoué : la colonne se vide, puis les sous-chunks arrivent comme chaque serveur les envoie.
  let timers = [];
  function play(server) {
    timers.forEach(clearTimeout);
    timers = [];
    for (const b of buttons) b.setAttribute('aria-pressed', String(b.dataset.chunkSend === server));
    for (const list of lists) list.hidden = list.dataset.chunkList !== server;
    const items = [...figure.querySelectorAll(`[data-chunk-list="${server}"] li`)];
    const later = (ms, fn) => (still ? fn() : timers.push(setTimeout(fn, ms)));
    const show = (n) => items.forEach((li, i) => li.classList.toggle('is-current', i === n));
    for (const cube of cubes) cube.classList.add('is-waiting');
    items.forEach((li) => li.classList.remove('is-current'));
    const order = [...cubes].sort((a, b) => Number(a.dataset.index) - Number(b.dataset.index));
    if (server === 'mcrs') {
      later(300, () => {
        show(0);
        for (const cube of cubes) cube.classList.remove('is-waiting');
      });
    } else {
      later(300, () => show(0));
      later(1100, () => show(1));
      later(1900, () => show(2));
      order.forEach((cube, i) => later(1900 + i * 70, () => cube.classList.remove('is-waiting')));
    }
  }
  for (const b of buttons) b.addEventListener('click', () => play(b.dataset.chunkSend));
  figure.querySelector('[data-chunk-buttons]').hidden = false;
  for (const list of lists) list.hidden = list.dataset.chunkList !== 'mcrs';
  buttons[0].setAttribute('aria-pressed', 'true');
  figure.dataset.chunkReady = '';
  select(0);
})();
