// Colonne de chunk, page Protocole : choisir un sous-chunk montre sa palette, et les deux boutons rejouent l'envoi
// de la colonne par MC-RS et par BDS. Sans ce script, la colonne et les deux listes de paquets restent affichées.
(() => {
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
  const fmt = (n) => n.toLocaleString('fr-FR');
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

  function select(index) {
    const sub = subs.find((s) => s.index === index);
    range.value = String(index);
    output.textContent = String(index);
    for (const cube of cubes) cube.classList.toggle('is-selected', Number(cube.dataset.index) === index);
    const from = index * 16;
    const head = `<p><strong>Sous-chunk ${index}</strong>, de y ${from} à y ${from + 15} : ${fmt(4096)} blocs.</p>`;
    if (sub.bits === 0) {
      detail.innerHTML = `${head}<p>Un seul état, <code>${esc(sub.palette[0])}</code> : 0 bit par bloc, aucun rang à envoyer.</p>`;
      return;
    }
    const chips = sub.palette.map((name, i) => `<li><span class="chunk__slot">${i}</span><code>${esc(name)}</code></li>`).join('');
    detail.innerHTML = `${head}<p>Palette de ${sub.palette.length} états. Chaque bloc ne garde que son rang dans la palette, sur ${sub.bits} bit${sub.bits > 1 ? 's' : ''}, soit ${fmt(sub.bytes)} octets pour les ${fmt(4096)} rangs.</p><ol class="chunk__palette">${chips}</ol>`;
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
