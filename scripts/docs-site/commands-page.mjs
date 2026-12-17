// Filterable list of the Commands page, rendered at build time from commands.json (commands-data.py): readable
// without JavaScript, docs/js/commands.js only adds the filter.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const commands = JSON.parse(readFileSync(join(here, 'commands.json'), 'utf8'));
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** Command count by origin, for the page text. */
export const commandCounts = {
  vanilla: commands.filter((c) => c.origin === 'vanilla').length,
  handled: commands.filter((c) => c.origin === 'vanilla' && c.handled).length,
  extra: commands.filter((c) => c.origin === 'mc-rs').length,
};

function row(tr, c) {
  const t = (key, vars) => tr.t(`commands.${key}`, vars);
  const group = t(`groups.${c.group}`);
  const description = c.description[tr.lang];
  const flags = [];
  if (c.origin === 'mc-rs') flags.push('<span class="cmd__flag cmd__flag--own">MC-RS</span>');
  if (!c.handled) flags.push(`<span class="cmd__flag cmd__flag--off">${t('notHandled')}</span>`);
  if (!c.op) flags.push(`<span class="cmd__flag">${t('allPlayers')}</span>`);
  const aliases = c.aliases.length ? `<span class="cmd__aliases">${t('aliases', { list: c.aliases.map((a) => `<code>/${esc(a)}</code>`).join(', ') })}</span>` : '';
  const forms = c.forms > 1 ? `<span class="cmd__forms">${t('forms', { n: c.forms })}</span>` : '';
  const search = [c.name, ...c.aliases, description, group].join(' ').toLowerCase();
  return `<li class="cmd" data-group="${esc(c.group)}" data-origin="${c.origin}" data-handled="${c.handled}" data-search="${esc(search)}">
  <div class="cmd__head"><code class="cmd__name">/${esc(c.name)}</code>${aliases}${flags.join('')}</div>
  <p class="cmd__desc">${esc(description)}</p>
  <div class="cmd__usage"><code>${esc(c.usage)}</code>${forms}</div>
</li>`;
}

export function commandsList(tr) {
  const t = (key, vars) => tr.t(`commands.${key}`, vars);
  // Groups sorted by their label in the page's language, "other" last.
  const groups = [...new Set(commands.map((c) => c.group))]
    .map((key) => [key, t(`groups.${key}`)])
    .sort(([a, la], [b, lb]) => (a === 'other') - (b === 'other') || la.localeCompare(lb, tr.locale));
  const options = groups.map(([key, label]) => `<option value="${esc(key)}">${esc(label)}</option>`).join('');
  return `<div class="cmds" data-commands>
<div class="cmds__filters">
  <div class="field">
    <label class="label" for="cmd-search">${t('search')}</label>
    <input class="input" id="cmd-search" type="search" placeholder="${esc(t('searchPlaceholder'))}" autocomplete="off" data-cmd-search>
  </div>
  <div class="field">
    <label class="label" for="cmd-group">${t('group')}</label>
    <select class="input" id="cmd-group" data-cmd-group><option value="">${t('all')}</option>${options}</select>
  </div>
  <div class="field">
    <label class="label" for="cmd-origin">${t('origin')}</label>
    <select class="input" id="cmd-origin" data-cmd-origin>
      <option value="">${t('all')}</option>
      <option value="vanilla">${t('originVanilla')}</option>
      <option value="mc-rs">${t('originOwn')}</option>
    </select>
  </div>
</div>
<p class="cmds__count" aria-live="polite" data-cmd-count>${tr.t('client.commands.all', { n: commands.length })}</p>
<ul class="cmds__list">
${commands.map((c) => row(tr, c)).join('\n')}
</ul>
<p class="cmds__empty" data-cmd-empty hidden>${t('empty')}</p>
</div>`;
}
