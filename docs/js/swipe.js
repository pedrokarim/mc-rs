// Compared maps, World page: the two images are stacked and a handle moves the line between them. Without this
// script, the two maps stay side by side.
(() => {
  const { t } = window.I18N;
  for (const compare of document.querySelectorAll('[data-swipe]')) {
    const figures = [...compare.querySelectorAll('figure')];
    if (figures.length !== 2) continue;
    const [left, right] = figures.map((f) => ({ img: f.querySelector('img'), caption: f.querySelector('figcaption').textContent.trim() }));

    const stage = document.createElement('div');
    stage.className = 'swipe';
    const under = left.img.cloneNode();
    const over = right.img.cloneNode();
    over.classList.add('swipe__over');
    over.alt = '';
    under.alt = `${left.img.alt} ${right.img.alt}`;
    const line = document.createElement('span');
    line.className = 'swipe__line';
    line.setAttribute('aria-hidden', 'true');
    const tagLeft = document.createElement('span');
    tagLeft.className = 'swipe__tag swipe__tag--left';
    tagLeft.textContent = left.caption;
    tagLeft.setAttribute('aria-hidden', 'true');
    const tagRight = document.createElement('span');
    tagRight.className = 'swipe__tag swipe__tag--right';
    tagRight.textContent = right.caption;
    tagRight.setAttribute('aria-hidden', 'true');
    stage.append(under, over, line, tagLeft, tagRight);

    const range = document.createElement('input');
    range.type = 'range';
    range.min = '0';
    range.max = '100';
    range.value = '50';
    range.className = 'swipe__range';
    range.setAttribute('aria-label', t('swipe.label', { left: left.caption, right: right.caption }));

    const set = (value) => {
      const v = Math.max(0, Math.min(100, value));
      range.value = String(v);
      stage.style.setProperty('--split', `${v}%`);
    };
    range.addEventListener('input', () => set(Number(range.value)));

    // Glisser sur la carte elle-même déplace aussi la limite.
    const fromPointer = (event) => {
      const box = stage.getBoundingClientRect();
      set(Math.round(((event.clientX - box.left) / box.width) * 100));
    };
    stage.addEventListener('pointerdown', (event) => {
      stage.setPointerCapture(event.pointerId);
      fromPointer(event);
    });
    stage.addEventListener('pointermove', (event) => {
      if (stage.hasPointerCapture(event.pointerId)) fromPointer(event);
    });

    compare.classList.add('compare--swipe');
    compare.append(stage, range);
    set(50);
  }
})();
