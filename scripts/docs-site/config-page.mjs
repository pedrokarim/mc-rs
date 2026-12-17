// Configuration page: interactive server.toml composer and reference tables, built from config-schema.mjs.
// Every function takes `tr`, the translator of the page's language (i18n.mjs).

import { localizedSchema } from './config-schema.mjs';

const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** Default value as written in server.toml. */
export function tomlValue(field, value = field.default) {
  if (value === null || value === undefined) return null;
  if (field.type === 'int') return String(value);
  if (field.type === 'bool') return value ? 'true' : 'false';
  return `"${String(value).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

function fieldInput(tr, section, field) {
  const id = `cfg-${section.id.replace('.', '-')}-${field.key}`;
  const name = `${section.id}.${field.key}`;
  const help = field.help ? `<p class="cfg-help" id="${id}-help">${esc(field.help)}</p>` : '';
  const described = field.help ? ` aria-describedby="${id}-help"` : '';
  const warn = field.notApplied ? `<span class="state state--warn cfg-flag">${tr.t('config.ui.notApplied')}</span>` : '';
  if (field.type === 'bool') {
    return `<div class="cfg-field cfg-field--bool">
<label class="cfg-check" for="${id}"><input type="checkbox" id="${id}" data-field="${name}"${field.default ? ' checked' : ''}${described}><span>${esc(field.label)}</span></label>${warn}
${help}</div>`;
  }
  let control;
  if (field.type === 'select') {
    const options = field.options.map(([value, label]) => `<option value="${esc(value)}"${value === field.default ? ' selected' : ''}>${esc(label)}</option>`).join('');
    control = `<select class="input" id="${id}" data-field="${name}"${described}>${options}</select>`;
  } else {
    const type = field.type === 'int' && !field.big ? 'number' : field.secret ? 'password' : 'text';
    const bounds = field.type === 'int' ? `${field.min !== undefined ? ` min="${field.min}"` : ''}${field.max !== undefined ? ` max="${field.max}"` : ''} step="1" inputmode="numeric"` : '';
    const placeholder = field.type === 'ip' ? ` placeholder="${esc(tr.t('config.ui.none'))}"` : '';
    const value = field.default === null ? '' : esc(field.default);
    control = `<input class="input" type="${type}" id="${id}" data-field="${name}" value="${value}"${bounds}${placeholder}${described} autocomplete="off" spellcheck="false">`;
  }
  return `<div class="cfg-field">
<div class="cfg-field__top"><label class="label" for="${id}">${esc(field.label)} <code>${esc(field.key)}</code></label>${warn}</div>
${control}
<p class="cfg-error" data-error-for="${name}" hidden></p>
${help}</div>`;
}

/** The composer: form on the left, preview and file on the right. js/config.js brings it to life. */
export function composer(tr) {
  const t = (key) => tr.t(`config.ui.${key}`);
  const sections = localizedSchema(tr)
    .map(
      (section, i) => `<details class="cfg-section"${i < 2 ? ' open' : ''}>
<summary><span>${esc(section.title)}</span><code>[${esc(section.id)}]</code><span class="cfg-count" data-count-for="${section.id}"></span></summary>
<div class="cfg-section__body">
${section.intro ? `<p class="cfg-intro">${esc(section.intro)}</p>` : ''}
${section.fields.map((f) => fieldInput(tr, section, f)).join('\n')}
</div>
</details>`,
    )
    .join('\n');

  return `<section class="composer" aria-label="${esc(t('composer'))}" data-composer>
<div class="composer__form">
  <div class="composer__presets">
    <p class="label">${t('presets')}</p>
    <div class="composer__buttons">
      <button class="btn btn-sm" type="button" data-preset="local">${t('presetLocal')}</button>
      <button class="btn btn-sm" type="button" data-preset="bds">${t('presetBds')}</button>
      <button class="btn btn-sm" type="button" data-preset="public">${t('presetPublic')}</button>
      <button class="btn btn-sm" type="button" data-preset="defaults">${t('presetDefaults')}</button>
    </div>
    <label class="btn btn-sm composer__import">${t('import')}<input type="file" accept=".toml,text/plain" data-import hidden></label>
    <p class="cfg-help" data-import-status role="status"></p>
  </div>
${sections}
</div>
<div class="composer__out">
  <div class="mc-server" aria-label="${esc(t('previewLabel'))}">
    <div class="mc-server__icon">${'<span></span>'.repeat(4)}</div>
    <div class="mc-server__text">
      <p class="mc-text mc-server__name" data-preview-motd></p>
      <p class="mc-text mc-server__world" data-preview-world></p>
    </div>
    <div class="mc-server__meta">
      <p class="mc-text" data-preview-players></p>
      <svg class="mc-server__ping" viewBox="0 0 10 8" shape-rendering="crispEdges" aria-hidden="true"><rect x="0" y="6" width="2" height="2"/><rect x="2" y="4" width="2" height="4"/><rect x="4" y="2" width="2" height="6"/><rect x="6" y="0" width="2" height="8"/></svg>
    </div>
  </div>
  <p class="cfg-help">${t('previewHelp')}</p>
  <div class="composer__opts">
    <label class="cfg-check"><input type="checkbox" data-only-changed checked><span>${t('onlyChanged')}</span></label>
  </div>
  <figure class="code composer__code">
    <figcaption class="code__head"><span title="run/server.toml">run/server.toml</span>
      <span class="composer__actions"><button class="btn btn-sm" type="button" data-copy-toml>${tr.t('client.copy')}</button><button class="btn btn-sm" type="button" data-download-toml>${t('download')}</button></span>
    </figcaption>
    <pre><code data-toml></code></pre>
  </figure>
  <ul class="composer__warnings" data-warnings></ul>
</div>
</section>`;
}

/** Reference tables, one per server.toml section. */
export function reference(tr) {
  const t = (key) => tr.t(`config.ui.${key}`);
  return localizedSchema(tr)
    .map((section) => {
      const rows = section.fields
        .map((f) => {
          const value = tomlValue(f);
          const state = f.notApplied ? ` <span class="state state--warn">${t('notApplied')}</span>` : '';
          return `<tr><td><code>${esc(f.key)}</code></td><td><code>${value === null ? esc(t('none')) : esc(value)}</code></td><td>${esc(f.label)}.${f.help ? ` ${esc(f.help)}` : ''}${state}</td></tr>`;
        })
        .join('');
      return `<h3 id="${section.id.replace('.', '-')}"><code>[${esc(section.id)}]</code> ${esc(section.title)}</h3>
${section.intro ? `<p>${esc(section.intro)}</p>` : ''}
<div class="table-wrap"><table class="table"><thead><tr><th>${t('key')}</th><th>${t('default')}</th><th>${t('role')}</th></tr></thead><tbody>${rows}</tbody></table></div>`;
    })
    .join('\n');
}

/** docs/js/<lang>/config-schema.js: the schema with the labels of the language, for js/config.js. */
export function schemaScript(tr) {
  return `// Generated by scripts/docs-site/build.mjs from config-schema.mjs: do not edit here.\nwindow.CONFIG_SCHEMA = ${JSON.stringify(localizedSchema(tr))};\n`;
}
