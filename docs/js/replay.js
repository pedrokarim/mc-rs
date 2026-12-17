// Replayed harness, Parity page: one step at a time, with the buttons or the arrow keys. Without this script, every
// step stays shown one under the other.
(() => {
  const { t } = window.I18N;
  for (const figure of document.querySelectorAll('[data-replay]')) {
    const steps = [...figure.querySelectorAll('[data-step]')];
    const bar = figure.querySelector('[data-replay-bar]');
    const prev = figure.querySelector('[data-replay-prev]');
    const next = figure.querySelector('[data-replay-next]');
    const count = figure.querySelector('[data-replay-count]');
    if (!steps.length || !bar) continue;
    let current = 0;

    const show = (index, focus) => {
      current = Math.max(0, Math.min(steps.length - 1, index));
      steps.forEach((step, i) => {
        step.hidden = i !== current;
      });
      prev.disabled = current === 0;
      next.disabled = current === steps.length - 1;
      count.textContent = t('replay.step', { n: current + 1, total: steps.length });
      if (focus) steps[current].querySelector('.replay__title')?.focus({ preventScroll: true });
    };

    for (const step of steps) step.querySelector('.replay__title')?.setAttribute('tabindex', '-1');
    figure.dataset.replayReady = '';
    bar.hidden = false;
    prev.addEventListener('click', () => show(current - 1, true));
    next.addEventListener('click', () => show(current + 1, true));
    figure.addEventListener('keydown', (event) => {
      if (event.target.closest('input, textarea, pre')) return;
      if (event.key === 'ArrowRight') show(current + 1, true);
      else if (event.key === 'ArrowLeft') show(current - 1, true);
      else return;
      event.preventDefault();
    });
    show(0, false);
  }
})();
