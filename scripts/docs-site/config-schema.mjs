// server.toml settings, read from crates/mc-rs-server/src/config.rs and crates/mc-rs-webui/src/config.rs.
// Single source: build.mjs turns it into the tables of the Configuration page and the interactive composer
// (docs/js/<lang>/config-schema.js). A setting added to the code is added here, and its label and help text
// in both dictionaries (i18n/<lang>.mjs, config.sections).
//
// type: string, int, bool, select, ip; default: value used by the code when the section or key is missing;
// notApplied: setting read but without effect in the server (remove when the code applies it);
// options: values of a select, labelled in the dictionaries.

export const CONFIG_SCHEMA = [
  {
    id: 'server',
    fields: [
      { key: 'motd', type: 'string', default: 'MC-RS Server' },
      { key: 'sub_motd', type: 'string', default: 'Powered by Rust', notApplied: true },
      { key: 'port', type: 'int', default: 19132, min: 1, max: 65535 },
      { key: 'max_players', type: 'int', default: 20, min: 1, max: 1000 },
      { key: 'online_mode', type: 'bool', default: false },
      { key: 'view_distance', type: 'int', default: 16, min: 2, max: 32 },
      { key: 'tick_rate', type: 'int', default: 10, min: 1, max: 50 },
    ],
  },
  {
    id: 'world',
    fields: [
      { key: 'name', type: 'string', default: 'world' },
      { key: 'generator', type: 'select', default: 'normal', options: ['noise', 'normal', 'flat'] },
      { key: 'seed', type: 'int', big: true, default: 0 },
      { key: 'generation_threads', type: 'int', default: 0, min: 0, max: 64 },
    ],
  },
  {
    id: 'gameplay',
    fields: [
      { key: 'gamemode', type: 'select', default: 'survival', options: ['survival', 'creative', 'adventure', 'spectator'] },
      { key: 'difficulty', type: 'select', default: 'normal', options: ['peaceful', 'easy', 'normal', 'hard'] },
      { key: 'pvp', type: 'bool', default: true },
      { key: 'do_daylight_cycle', type: 'bool', default: true },
      { key: 'do_weather_cycle', type: 'bool', default: false },
    ],
  },
  {
    id: 'nethernet',
    fields: [
      { key: 'enabled', type: 'bool', default: true },
      { key: 'udp_port', type: 'int', default: 0, min: 0, max: 65535 },
      { key: 'public_ip', type: 'ip', default: null },
      { key: 'public_port', type: 'int', default: 0, min: 0, max: 65535 },
      { key: 'key_file', type: 'string', default: 'nethernet_identity_key.pem' },
      { key: 'domain', type: 'string', default: 'self' },
      { key: 'lan_visibility', type: 'bool', default: false },
      { key: 'lan_discovery_port', type: 'int', default: 7551, min: 1, max: 65535 },
    ],
  },
  {
    id: 'plugins',
    fields: [{ key: 'directory', type: 'string', default: 'plugins' }],
  },
  {
    id: 'resource_pack',
    fields: [
      { key: 'directory', type: 'string', default: 'resource_packs' },
      { key: 'must_accept', type: 'bool', default: true },
    ],
  },
  {
    id: 'menu_forge',
    fields: [
      { key: 'enabled', type: 'bool', default: true },
      { key: 'directory', type: 'string', default: 'menu_forge/export' },
      { key: 'menu_command', type: 'bool', default: true },
    ],
  },
  {
    id: 'webui',
    fields: [
      { key: 'enabled', type: 'bool', default: false },
      { key: 'bind', type: 'string', default: '127.0.0.1:8080' },
      { key: 'database_url', type: 'string', default: 'sqlite://webui.db' },
      { key: 'session_duration_hours', type: 'int', default: 24, min: 1, max: 8760 },
    ],
  },
  {
    id: 'webui.tls',
    fields: [
      { key: 'enabled', type: 'bool', default: false },
      { key: 'cert_path', type: 'string', default: '' },
      { key: 'key_path', type: 'string', default: '' },
    ],
  },
  {
    id: 'rcon',
    fields: [
      { key: 'enabled', type: 'bool', default: false },
      { key: 'address', type: 'string', default: '127.0.0.1' },
      { key: 'port', type: 'int', default: 25575, min: 1, max: 65535 },
      { key: 'password', type: 'string', default: '', secret: true },
    ],
  },
  {
    id: 'query',
    fields: [
      { key: 'enabled', type: 'bool', default: false },
      { key: 'address', type: 'string', default: '0.0.0.0' },
      { key: 'port', type: 'int', default: 0, min: 0, max: 65535 },
    ],
  },
  {
    id: 'logging',
    fields: [
      { key: 'directory', type: 'string', default: 'logs' },
      { key: 'rotation', type: 'select', default: 'daily', options: ['daily', 'hourly', 'minutely', 'never'] },
      { key: 'max_files', type: 'int', default: 14, min: 0, max: 10000 },
      { key: 'level', type: 'string', default: 'info,mc_rs_raknet=debug' },
      { key: 'stdout', type: 'bool', default: true },
      { key: 'file', type: 'bool', default: true },
      { key: 'ansi', type: 'bool', default: true },
    ],
  },
  {
    id: 'console',
    fields: [
      { key: 'mode', type: 'select', default: 'auto', options: ['auto', 'interactive', 'plain'] },
      { key: 'banner', type: 'bool', default: true },
      { key: 'history_file', type: 'string', default: 'console_history.txt' },
    ],
  },
];

/**
 * The schema with the titles, intros, labels, help texts and option labels of one language, for the page and
 * for docs/js/<lang>/config-schema.js. `tr` comes from i18n.mjs.
 */
export function localizedSchema(tr) {
  return CONFIG_SCHEMA.map((section) => {
    const base = `config.sections.${section.id.replace('.', '_')}`;
    const optional = (key) => (tr.has(key) ? tr.t(key) : undefined);
    return {
      ...section,
      title: tr.t(`${base}.title`),
      intro: optional(`${base}.intro`),
      fields: section.fields.map((field) => {
        const fbase = `${base}.fields.${field.key}`;
        return {
          ...field,
          label: tr.t(`${fbase}.label`),
          help: optional(`${fbase}.help`),
          options: field.options?.map((value) => [value, tr.t(`${fbase}.options.${value}`)]),
        };
      }),
    };
  });
}
