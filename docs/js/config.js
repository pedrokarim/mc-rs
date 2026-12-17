// server.toml composer of the Configuration page. Settings come from js/<lang>/config-schema.js, generated from
// scripts/docs-site/config-schema.mjs, and texts from js/<lang>/strings.js: this script holds no setting or text.
(() => {
  const t = (key, vars) => window.I18N.t(`config.${key}`, vars);
  const box = document.querySelector('[data-composer]');
  if (!box || !window.CONFIG_SCHEMA) return;

  const fields = new Map();
  for (const section of window.CONFIG_SCHEMA) {
    for (const field of section.fields) fields.set(`${section.id}.${field.key}`, { section, field });
  }
  const input = (name) => box.querySelector(`[data-field="${name}"]`);

  // ── Lecture et écriture des valeurs ──────────────────────────────────────

  function read(name) {
    const { field } = fields.get(name);
    const el = input(name);
    if (field.type === 'bool') return el.checked;
    // Une graine dépasse les entiers exacts de JavaScript : elle reste une chaîne de chiffres.
    if (field.big) return el.value.trim() === '' ? String(field.default) : el.value.trim();
    if (field.type === 'int') return el.value === '' ? field.default : Number(el.value);
    if (field.type === 'ip') return el.value.trim() || null;
    return el.value;
  }

  function write(name, value) {
    const { field } = fields.get(name);
    const el = input(name);
    if (field.type === 'bool') el.checked = Boolean(value);
    else el.value = value ?? '';
  }

  const quote = (s) => `"${String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
  function toml(field, value) {
    if (field.type === 'int') return String(value);
    if (field.type === 'bool') return value ? 'true' : 'false';
    return quote(value);
  }

  // ── Contrôles ────────────────────────────────────────────────────────────

  const IPV4 = /^(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/;

  function validate(values) {
    const errors = new Map();
    for (const [name, { field }] of fields) {
      const v = values.get(name);
      if (field.big) {
        const ok = /^-?\d+$/.test(v) && BigInt(v) >= -(2n ** 63n) && BigInt(v) < 2n ** 63n;
        if (!ok) errors.set(name, t('errors.int64'));
      } else if (field.type === 'int') {
        if (!Number.isInteger(v)) errors.set(name, t('errors.int'));
        else if (field.min !== undefined && v < field.min) errors.set(name, t('errors.min', { n: field.min }));
        else if (field.max !== undefined && v > field.max) errors.set(name, t('errors.max', { n: field.max }));
      }
      if (field.type === 'ip' && v !== null && !IPV4.test(v) && !v.includes(':')) errors.set(name, t('errors.ip'));
    }
    if (values.get('nethernet.public_ip') && values.get('nethernet.udp_port') === 0) {
      errors.set('nethernet.udp_port', t('errors.udpPort'));
    }
    return errors;
  }

  function warnings(values) {
    const list = [];
    if (values.get('webui.enabled') && !values.get('webui.bind').startsWith('127.0.0.1') && !values.get('webui.tls.enabled')) {
      list.push(t('warnings.webui'));
    }
    if (values.get('rcon.enabled') && values.get('rcon.password') === '') list.push(t('warnings.rcon'));
    if (values.get('nethernet.enabled') === false) list.push(t('warnings.nethernet'));
    if (values.get('world.generator') !== 'noise') list.push(t('warnings.generator'));
    if (values.get('query.enabled') && values.get('query.port') === values.get('server.port')) {
      list.push(t('warnings.query'));
    }
    for (const [name, { field }] of fields) {
      if (field.notApplied && String(values.get(name)) !== String(field.default)) list.push(t('warnings.notApplied', { label: field.label, name }));
    }
    return list;
  }

  // ── Codes de couleur § du jeu ────────────────────────────────────────────

  const COLORS = {
    0: '#000000', 1: '#0000aa', 2: '#00aa00', 3: '#00aaaa', 4: '#aa0000', 5: '#aa00aa', 6: '#ffaa00', 7: '#aaaaaa',
    8: '#555555', 9: '#5555ff', a: '#55ff55', b: '#55ffff', c: '#ff5555', d: '#ff55ff', e: '#ffff55', f: '#ffffff',
    g: '#ddd605', h: '#e3d4d1', i: '#cecaca', j: '#443a3b', m: '#971607', n: '#b4684d', p: '#deb12d', q: '#47a036',
    s: '#2cbaa8', t: '#21497b', u: '#9a5cc6', v: '#eb7114',
  };

  function mcText(el, text, base) {
    el.replaceChildren();
    let color = base;
    let bold = false;
    let italic = false;
    const parts = text.split(/(§.)/);
    for (const part of parts) {
      if (/^§.$/.test(part)) {
        const code = part[1].toLowerCase();
        if (COLORS[code]) {
          color = COLORS[code];
          bold = italic = false;
        } else if (code === 'l') bold = true;
        else if (code === 'o') italic = true;
        else if (code === 'r') {
          color = base;
          bold = italic = false;
        }
        continue;
      }
      if (!part) continue;
      const span = document.createElement('span');
      span.textContent = part;
      span.style.color = color;
      if (bold) span.style.fontWeight = '700';
      if (italic) span.style.fontStyle = 'italic';
      el.append(span);
    }
  }

  // ── Rendu ────────────────────────────────────────────────────────────────

  const code = box.querySelector('[data-toml]');
  const onlyChanged = box.querySelector('[data-only-changed]');
  let lastToml = '';

  function render() {
    const values = new Map([...fields.keys()].map((name) => [name, read(name)]));
    const errors = validate(values);

    for (const el of box.querySelectorAll('[data-error-for]')) {
      const message = errors.get(el.dataset.errorFor);
      el.hidden = !message;
      el.textContent = message ?? '';
      input(el.dataset.errorFor).toggleAttribute('aria-invalid', Boolean(message));
    }

    const lines = [t('tomlHeader')];
    for (const section of window.CONFIG_SCHEMA) {
      const body = [];
      let changed = 0;
      for (const field of section.fields) {
        const name = `${section.id}.${field.key}`;
        const v = values.get(name);
        const isDefault = field.big ? v === String(field.default) : v === field.default || (v === null && field.default === null);
        if (!isDefault) changed += 1;
        if (onlyChanged.checked && isDefault) continue;
        if (v === null) {
          body.push(`# ${field.key} = …`);
          continue;
        }
        body.push(`${field.key} = ${toml(field, v)}`);
      }
      const counter = box.querySelector(`[data-count-for="${section.id}"]`);
      counter.textContent = changed ? t('changed', { n: changed }) : '';
      if (body.length) lines.push('', `[${section.id}]`, ...body);
    }
    if (lines.length === 1) lines.push('', t('tomlDefaults'));
    lastToml = `${lines.join('\n')}\n`;

    // Coloration, avec les mêmes classes que les blocs de code du site.
    code.innerHTML = lastToml
      .split('\n')
      .map((line) => {
        const e = line.replace(/&/g, '&amp;').replace(/</g, '&lt;');
        if (e.startsWith('#')) return `<span class="tok-c">${e}</span>`;
        if (e.startsWith('[')) return `<span class="tok-k">${e}</span>`;
        return e.replace(/= (.*)$/, (_, v) => `= ${/^"/.test(v) ? `<span class="tok-s">${v}</span>` : /^-?\d/.test(v) ? `<span class="tok-n">${v}</span>` : `<span class="tok-k">${v}</span>`}`);
      })
      .join('\n');

    const motd = box.querySelector('[data-preview-motd]');
    mcText(motd, values.get('server.motd') || ' ', '#ffffff');
    // Le nom est coupé comme dans le jeu : le texte entier reste lisible en infobulle.
    motd.title = motd.textContent;
    mcText(box.querySelector('[data-preview-world]'), values.get('world.name'), '#aaaaaa');
    box.querySelector('[data-preview-players]').textContent = `0/${values.get('server.max_players')}`;

    const warnList = box.querySelector('[data-warnings]');
    warnList.replaceChildren(
      ...[...errors.values()].map((m) => Object.assign(document.createElement('li'), { className: 'state--bad', textContent: m })),
      ...warnings(values).map((m) => Object.assign(document.createElement('li'), { textContent: m })),
    );
  }

  box.addEventListener('input', render);
  box.addEventListener('change', render);

  // ── Modèles ──────────────────────────────────────────────────────────────

  const PRESETS = {
    defaults: {},
    local: { 'server.motd': t('motdLocal'), 'gameplay.gamemode': 'creative', 'world.generator': 'noise' },
    bds: { 'world.generator': 'noise', 'world.seed': '4817747595384169343', 'gameplay.gamemode': 'survival', 'gameplay.do_weather_cycle': true },
    public: {
      'server.motd': t('motdPublic'),
      'world.generator': 'noise',
      'nethernet.public_ip': '203.0.113.10',
      'nethernet.udp_port': 19133,
      'gameplay.gamemode': 'survival',
    },
  };

  function applyPreset(name) {
    for (const [key, { field }] of fields) write(key, field.default);
    for (const [key, value] of Object.entries(PRESETS[name])) write(key, value);
    render();
  }

  for (const button of box.querySelectorAll('[data-preset]')) button.addEventListener('click', () => applyPreset(button.dataset.preset));

  // ── Import d'un server.toml (sections et clé = valeur, ce que MC-RS écrit) ─

  const status = box.querySelector('[data-import-status]');
  box.querySelector('[data-import]').addEventListener('change', async (event) => {
    const file = event.target.files[0];
    if (!file) return;
    const text = await file.text();
    for (const [key, { field }] of fields) write(key, field.default);
    let section = '';
    let known = 0;
    const unknown = [];
    for (const raw of text.split(/\r?\n/)) {
      const line = raw.replace(/\s+#.*$/, '').trim();
      if (!line || line.startsWith('#')) continue;
      const header = line.match(/^\[([\w.]+)\]$/);
      if (header) {
        section = header[1];
        continue;
      }
      const pair = line.match(/^([\w-]+)\s*=\s*(.+)$/);
      if (!pair) continue;
      const name = `${section}.${pair[1]}`;
      if (!fields.has(name)) {
        unknown.push(name);
        continue;
      }
      const { field } = fields.get(name);
      let value = pair[2].trim();
      if (/^".*"$/.test(value)) value = value.slice(1, -1).replace(/\\"/g, '"').replace(/\\\\/g, '\\');
      else if (value === 'true' || value === 'false') value = value === 'true';
      else if (/^-?\d+$/.test(value) && !field.big) value = Number(value);
      write(name, value);
      known += 1;
    }
    status.textContent = `${t('imported', { n: known })}${unknown.length ? t('unknown', { list: unknown.join(', ') }) : ''}.`;
    event.target.value = '';
    render();
  });

  // ── Copier, télécharger ──────────────────────────────────────────────────

  box.querySelector('[data-copy-toml]').addEventListener('click', async (event) => {
    await navigator.clipboard.writeText(lastToml);
    event.target.textContent = window.I18N.t('copied');
    setTimeout(() => (event.target.textContent = window.I18N.t('copy')), 2000);
  });

  box.querySelector('[data-download-toml]').addEventListener('click', () => {
    const url = URL.createObjectURL(new Blob([lastToml], { type: 'text/plain' }));
    const a = Object.assign(document.createElement('a'), { href: url, download: 'server.toml' });
    a.click();
    URL.revokeObjectURL(url);
  });

  render();
})();
