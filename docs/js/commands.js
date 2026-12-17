// Filter of the command list (Commands page). The list is already in the page; this script only hides the rows
// that do not match.
(() => {
  const { t } = window.I18N;
  const root = document.querySelector('[data-commands]');
  if (!root) return;
  const search = root.querySelector('[data-cmd-search]');
  const group = root.querySelector('[data-cmd-group]');
  const origin = root.querySelector('[data-cmd-origin]');
  const count = root.querySelector('[data-cmd-count]');
  const empty = root.querySelector('[data-cmd-empty]');
  const rows = [...root.querySelectorAll('.cmd')];

  // « tp » doit trouver /teleport par son alias, et « meteo » trouver « météo ».
  const fold = (s) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().trim();
  rows.forEach((row) => { row.dataset.fold = fold(row.dataset.search); });

  function apply() {
    const words = fold(search.value).replace(/^\//, '').split(/\s+/).filter(Boolean);
    let shown = 0;
    for (const row of rows) {
      const ok = (!group.value || row.dataset.group === group.value)
        && (!origin.value || row.dataset.origin === origin.value)
        && words.every((w) => row.dataset.fold.includes(w));
      row.hidden = !ok;
      if (ok) shown += 1;
    }
    count.textContent = shown === rows.length ? t('commands.all', { n: rows.length }) : t('commands.some', { shown, n: rows.length });
    empty.hidden = shown > 0;
  }

  [search, group, origin].forEach((el) => el.addEventListener('input', apply));
  const fromUrl = new URLSearchParams(location.search).get('q');
  if (fromUrl) search.value = fromUrl;
  apply();
})();
