// Liste filtrable de la page Commandes, rendue à la construction depuis commands.json (commands-data.py) :
// lisible sans JavaScript, docs/js/commands.js n'ajoute que le filtre.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const commands = JSON.parse(readFileSync(join(here, 'commands.json'), 'utf8'));
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

const groups = [...new Set(commands.map((c) => c.group))].sort((a, b) => (a === 'Autres') - (b === 'Autres') || a.localeCompare(b, 'fr'));

/** Nombre de commandes par provenance, pour le texte de la page. */
export const commandCounts = {
  vanilla: commands.filter((c) => c.origin === 'vanilla').length,
  handled: commands.filter((c) => c.origin === 'vanilla' && c.handled).length,
  extra: commands.filter((c) => c.origin === 'mc-rs').length,
};

function row(c) {
  const flags = [];
  if (c.origin === 'mc-rs') flags.push('<span class="cmd__flag cmd__flag--own">MC-RS</span>');
  if (!c.handled) flags.push('<span class="cmd__flag cmd__flag--off">Annoncée, pas exécutée</span>');
  if (!c.op) flags.push('<span class="cmd__flag">Tous les joueurs</span>');
  const aliases = c.aliases.length ? `<span class="cmd__aliases">aussi ${c.aliases.map((a) => `<code>/${esc(a)}</code>`).join(', ')}</span>` : '';
  const forms = c.forms > 1 ? `<span class="cmd__forms">${c.forms} formes</span>` : '';
  const search = [c.name, ...c.aliases, c.description, c.group].join(' ').toLowerCase();
  return `<li class="cmd" data-group="${esc(c.group)}" data-origin="${c.origin}" data-handled="${c.handled}" data-search="${esc(search)}">
  <div class="cmd__head"><code class="cmd__name">/${esc(c.name)}</code>${aliases}${flags.join('')}</div>
  <p class="cmd__desc">${esc(c.description)}</p>
  <div class="cmd__usage"><code>${esc(c.usage)}</code>${forms}</div>
</li>`;
}

export function commandsList() {
  const options = groups.map((g) => `<option value="${esc(g)}">${esc(g)}</option>`).join('');
  return `<div class="cmds" data-commands>
<div class="cmds__filters">
  <div class="field">
    <label class="label" for="cmd-search">Chercher une commande</label>
    <input class="input" id="cmd-search" type="search" placeholder="tp, bloc, météo…" autocomplete="off" data-cmd-search>
  </div>
  <div class="field">
    <label class="label" for="cmd-group">Catégorie</label>
    <select class="input" id="cmd-group" data-cmd-group><option value="">Toutes</option>${options}</select>
  </div>
  <div class="field">
    <label class="label" for="cmd-origin">Provenance</label>
    <select class="input" id="cmd-origin" data-cmd-origin>
      <option value="">Toutes</option>
      <option value="vanilla">Commandes de BDS</option>
      <option value="mc-rs">Propres à MC-RS</option>
    </select>
  </div>
</div>
<p class="cmds__count" aria-live="polite" data-cmd-count>${commands.length} commandes</p>
<ul class="cmds__list">
${commands.map(row).join('\n')}
</ul>
<p class="cmds__empty" data-cmd-empty hidden>Aucune commande ne correspond.</p>
</div>`;
}
