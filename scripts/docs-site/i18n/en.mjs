// English strings of the site, the main language. Same keys as fr.mjs; a key missing here stops the build
// (i18n.mjs).

export default {
  format: {
    percent: '{n}%',
  },

  site: {
    language: { name: 'English', switch: 'Read this page in English' },
    header: {
      home: 'Home',
      start: 'Get started',
      docs: 'Documentation',
      skip: 'Skip to content',
      navLabel: 'Main',
      search: 'Search',
      github: 'GitHub repository',
      searchDialog: 'Search the documentation',
      searchPlaceholder: 'Search: NetherNet, server.toml, /menu…',
    },
    footer: {
      eco: 'Related sites',
      legal: 'MIT license. Minecraft is a trademark of Mojang; MC-RS is not affiliated with or endorsed by Mojang.',
    },
    docs: {
      sidebarButton: 'Documentation pages',
      sidebarLabel: 'Documentation',
      toc: 'On this page',
      neighbours: 'Previous and next pages',
      previous: 'Previous page',
      next: 'Next page',
      edit: 'Edit this page on GitHub',
    },
    downloads: {
      windows: 'Download for Windows',
      linux: 'Download for Linux',
      latest: 'Latest version published on GitHub',
      all: 'All versions and their release notes',
    },
    code: { terminal: 'Terminal', text: 'Text' },
    sections: {
      start: 'Getting started',
      game: 'The game',
      network: 'Networking',
      extend: 'Extending the server',
      project: 'The project',
    },
    pages: {
      overview: 'Overview',
      install: 'Install and run',
      configuration: 'Configuration',
      world: 'World and generation',
      gameplay: 'Survival and gameplay',
      commands: 'Commands',
      networking: 'Player connections',
      protocol: 'Protocol',
      plugins: 'Lua plugins',
      'resource-packs': 'Packs and interfaces',
      'menu-forge': 'Menu Forge',
      'web-panel': 'Web panel',
      architecture: 'Architecture',
      parity: 'Parity with BDS',
      roadmap: 'Roadmap',
    },
  },

  progress: {
    domainGroups: {
      bench: 'The game, replayed against BDS',
      world: 'The world, compared block by block',
    },
    groups: {
      survival: {
        name: 'Survival game',
        note: 'matching harnesses, from the first logs to the Nether, with redstone, crops and game rules',
      },
      connection: {
        name: 'Connection and packets',
        note: 'matching harnesses: login sequence, client packets, refusals, statistics',
      },
      admin: {
        name: 'Player, commands and administration',
        note: 'matching harnesses: game modes, operators, allowlist, server settings',
      },
      inventory: {
        name: 'Inventory, items and workstations',
        note: 'matching harnesses: stack requests, workstations, use of each item',
      },
      blocks: { name: 'Blocks' },
      mobs: {
        name: 'Mobs and combat',
        note: 'matching harnesses: spawning, movement, attacks, wither, flying mobs, weapons',
      },
      villages: {
        name: 'Villages, patrols and raids',
        note: 'matching harnesses: villagers, pillager patrols, raid waves',
      },
      world: { name: 'World' },
      other: { name: 'Other suites' },
    },
    rows: {
      mass: {
        name: 'Blocks placed and broken',
        note: 'blocks with no behavior of their own, placed by command and by the player, then broken: every comparison matches',
      },
      loot: { name: 'Loot tables', note: 'tables rolled 300 times each with /loot, same frequencies as BDS' },
      biomes: { name: 'Overworld biomes', note: 'of the columns have the same biome as on BDS, same seed' },
      locate: {
        name: 'Biomes found by /locate',
        note: 'matching harnesses: each biome searched, then 3 × 3 columns around the BDS point',
      },
      water: { name: 'Water and caves', note: 'of the aquifer water and air blocks in the same places' },
      nether: { name: 'Nether', note: 'of the blocks match in the least accurate of the three captured areas' },
      end: { name: 'End main island', note: 'of the blocks match' },
      structures: {
        name: 'Structures',
        note: 'structure families built as on BDS; villages, ancient cities and ruined portals still close',
      },
    },
    ofTotal: '{ok} of {total}',
    meterLabel: '{name}: {value}, {note}',
    states: {
      verified: {
        legend: 'verified against BDS',
        column: 'verified',
        count: { one: '{count} verified against BDS', other: '{count} verified against BDS' },
      },
      done: { legend: 'implemented', column: 'implemented', count: { one: '{count} implemented', other: '{count} implemented' } },
      partial: { legend: 'partial', column: 'partial', count: { one: '{count} partial', other: '{count} partial' } },
      unsorted: {
        legend: 'not yet sorted',
        column: 'not yet sorted',
        count: { one: '{count} not yet sorted', other: '{count} not yet sorted' },
      },
      missing: { legend: 'missing', column: 'missing', count: { one: '{count} missing', other: '{count} missing' } },
    },
    inventory: {
      title: 'Everything BDS contains, as of {date}',
      states: 'States',
      caption: `Each bar is a BDS domain, split by state; the percentage counts the verified and implemented elements.
Hover over a color to see its count.`,
      tableSummary: 'The numbers as a table',
      domain: 'Domain',
      total: 'Total',
      segment: '{name}: {state} of {total}',
      barLabel: '{name}: {note}, out of {total}',
      domains: {
        packets: 'Packets',
        commands: 'Commands',
        gameRules: 'Game rules',
        entities: 'Entities',
        blocks: 'Blocks',
        items: 'Items',
        recipes: 'Recipes',
        loot: 'Loot tables',
        trades: 'Trades',
        spawnRules: 'Spawn rules',
        biomes: 'Biomes',
        effects: 'Effects',
        enchantments: 'Enchantments',
        engine: 'Engine mechanics',
      },
    },
    bench: {
      harnesses: { one: '{n} harness', other: '{n} harnesses' },
      noReport: 'No complete report in the repository',
      noReportShort: 'no complete report in the repository',
      summary: '{ok} of {total} harnesses match',
      suite: 'Suite',
      matching: 'Matching',
      details: 'Capture and gaps',
    },
    frise: {
      stage: 'Stage {n}',
      today: 'Today',
      caption: '{n} steps passed since February 2026, with lit lamps; the unlit lamps are what comes next, in the planned order.',
    },
    milestones: {
      'first-commit': { title: 'First commit', text: 'PocketMine-MP rewritten in Rust.' },
      'game-connects': { title: 'The game connects', text: 'Protocol 944 (1.26.10); inventories and combat ported from PocketMine-MP.' },
      'web-panel': { title: 'Web panel', text: 'Status, players, console and world in a browser.' },
      'terrain-118': { title: '1.18 terrain', text: 'Density function generator, like the current game.' },
      'bds-reference': { title: 'BDS becomes the reference', text: 'PocketMine-MP stops at protocol 1001; MC-RS moves to 2169.' },
      'menu-forge': { title: 'Menu Forge', text: 'Server menus designed in the studio.' },
      compared: { title: 'Compared with BDS', text: 'Protocol 2193; first packets captured on BDS.' },
      'parity-bench': { title: 'Parity bench', text: 'Protocol 2225; a bot plays the same scenarios on both servers.' },
      nethernet: { title: 'NetherNet', text: 'The transport of the 1.26.6x game, served next to RakNet.' },
      'living-world': { title: 'Living world', text: 'Saved mobs, bastions, plugin events.' },
      'bedrock-12670': { title: 'Bedrock 1.26.70', text: 'Protocol 2259; BDS 1.26.70.3 becomes the bench reference.' },
      chunks: { title: 'Chunks at BDS speed', text: "A player's view loaded twice as fast." },
      connection: { title: 'Login like BDS', text: 'Start packets, server-authoritative inventory, raids.' },
      villages: { title: 'Villages and flying mobs', text: 'Wither, blaze, ghast, phantom; cured villagers.' },
      'real-game': { title: 'Test with the real game', text: 'A full game session with Minecraft 1.26.70 over NetherNet.' },
      movement: { title: 'Player movement', text: 'Simulated and corrected by the server, like BDS.' },
      'sub-chunks': { title: 'Sub-chunks', text: 'Columns sent empty, sub-chunks when the game asks for them.' },
      liquids: { title: 'Liquids and decoration', text: 'Flowing liquids, trees and flowers in the BDS places.' },
      'plugins-world': { title: 'Plugins in the world', text: 'Read and place blocks, create entities without a command.' },
      content: { title: 'Added content', text: 'Items, blocks and entities sent to the game on joining.' },
      interfaces: { title: 'Interfaces and mechanics', text: 'Menus, damage, hunger and spawning changed by a plugin.' },
    },
  },

  commands: {
    search: 'Find a command',
    searchPlaceholder: 'tp, block, weather…',
    group: 'Category',
    all: 'All',
    origin: 'Origin',
    originVanilla: 'BDS commands',
    originOwn: 'MC-RS only',
    empty: 'No command matches.',
    notHandled: 'Announced, not run',
    allPlayers: 'All players',
    aliases: 'also {list}',
    forms: { one: '{n} form', other: '{n} forms' },
    groups: {
      blocks: 'Blocks',
      chat: 'Chat',
      entities: 'Entities',
      execution: 'Execution',
      functions: 'Functions',
      players: 'Players',
      display: 'Display',
      scores: 'Scores',
      server: 'Server',
      structures: 'Structures',
      teleport: 'Teleport',
      world: 'World',
      other: 'Other',
    },
  },

  illustrations: {
    scenes: {
      'parity-setup': 'Stone platform at y = 199, a dirt block placed on it at (2, 200, 0).',
      'parity-break': 'The same dirt block, cracked: the bot is hitting it.',
      'parity-after': 'The block is gone; a small dirt cube, the dropped item, lies in its place.',
    },
    chunk: {
      svgLabel: 'Column of 24 stacked sub-chunks, from y -64 to y 320: bedrock and deepslate at the bottom, stone, a grass surface at y 64, then fifteen air sub-chunks.',
      pick: 'Sub-chunk',
      sendTitle: 'How the client receives it',
      replayLabel: 'Replay how the column is sent',
      asMcrs: 'Like MC-RS',
      asBds: 'Like BDS',
      mcrsLevelChunk: '<code>LevelChunk</code>: the whole column, its 24 sub-chunks and its biomes.',
      bdsLevelChunk: `<code>LevelChunk</code>: the biomes, no sub-chunk, and the request limit, {top} here
          (the highest useful sub-chunk, counted from the bottom).`,
      bdsRequest: '<code>SubChunkRequest</code>, sent by the game: 24 offsets, from -4 to 19.',
      bdsSubChunk: `<code>SubChunk</code>: one result per offset, <code>Success</code> with the sub-chunk, or
          <code>SuccessAllAir</code> for an air sub-chunk.`,
      volume: `In the bench's <code>connexion</code> suite, a column weighs 17.6 KB on average on MC-RS
    and 20.0 KB on BDS (1.2 KB of <code>LevelChunk</code>, 18.8 KB of <code>SubChunk</code>): the request lets
    the game choose the order, and saves no space.`,
      caption: `A sample column, simplified: surface at y 64, air above. Picking a sub-chunk shows its palette and the
space its 4,096 blocks take; the two buttons replay how each server sends the column.`,
    },
  },

  config: {
    ui: {
      notApplied: 'No effect yet',
      none: 'none',
      composer: 'server.toml composer',
      presets: 'Start from a preset',
      presetLocal: 'Local server',
      presetBds: 'World like BDS',
      presetPublic: 'Public server behind a NAT',
      presetDefaults: 'Default values',
      import: 'Import my server.toml',
      previewLabel: "Preview in the game's server list",
      previewHelp: "Preview of the server's line in the game's Servers tab.",
      onlyChanged: 'Only write changed settings',
      download: 'Download',
      key: 'Key',
      default: 'Default',
      role: 'Purpose',
    },
    sections: {
      server: {
        title: 'Server',
        intro: "The server's name in the game's list, port, number of players.",
        fields: {
          motd: {
            label: 'Server name',
            help: 'First line in the server list. § color codes are accepted.',
          },
          sub_motd: {
            label: 'Subtitle',
            help: 'Not used yet: the ping reply puts the world name in this place, like BDS.',
          },
          port: {
            label: 'Port',
            help: 'UDP port of RakNet, and TCP port of the NetherNet signaling.',
          },
          max_players: {
            label: 'Maximum players',
            help: 'Beyond it, the player is refused as on BDS ("The server is full"). The server list shows the connected players and this maximum. /setmaxplayers changes it without a restart.',
          },
          online_mode: {
            label: 'Xbox Live authentication',
            help: "Checks each player's token with the Minecraft services, like BDS and PocketMine-MP, and refuses a player who is not signed in to Xbox Live. The server must be able to reach these services over HTTPS. BDS turns it on by default.",
          },
          view_distance: {
            label: 'View distance (chunks)',
            help: 'The client can ask for less, never more.',
          },
          tick_rate: {
            label: 'Length of a server tick (ms)',
            help: '10 ms gives 100 ticks per second for the network; the game moves one tick every 5 loops. Leave it at 10.',
          },
        },
      },
      world: {
        title: 'World',
        intro: 'The world is created on first launch with these settings; changing the generator later only changes chunks not generated yet.',
        fields: {
          name: {
            label: 'World name',
            help: 'Folder worlds/<name>/. Another name opens or creates another world.',
          },
          generator: {
            label: 'Generator',
            help: 'noise reproduces the terrain, biomes and structures of BDS for the same seed.',
            options: { noise: 'noise: BDS terrain (recommended)', normal: 'normal: old Simplex generator', flat: 'flat: flat world' },
          },
          seed: {
            label: 'Seed',
            help: '0: picked at random, then kept in worlds/<name>/level_seed.txt. Same seed and noise generator: same terrain as BDS.',
          },
          generation_threads: {
            label: 'Generation threads',
            help: '0: automatic, number of cores minus two, between 1 and 4.',
          },
        },
      },
      gameplay: {
        title: 'Game',
        intro: 'Starting values; the /gamemode, /difficulty and /gamerule commands change them in game.',
        fields: {
          gamemode: {
            label: 'Game mode',
            help: 'Mode of new players. An unknown value gives survival, like BDS.',
            options: { survival: 'Survival', creative: 'Creative', adventure: 'Adventure', spectator: 'Spectator' },
          },
          difficulty: {
            label: 'Difficulty',
            options: { peaceful: 'Peaceful', easy: 'Easy', normal: 'Normal', hard: 'Hard' },
          },
          pvp: {
            label: 'Player versus player combat',
            help: 'Value of the pvp rule at each start. /gamerule pvp changes it afterwards, until the server stops.',
          },
          do_daylight_cycle: {
            label: 'Day and night cycle',
            help: 'A day lasts 20 minutes. Value of the doDaylightCycle rule at each start.',
          },
          do_weather_cycle: {
            label: 'Weather changes',
            help: 'Rain and thunderstorms. Value of the doWeatherCycle rule at each start.',
          },
        },
      },
      nethernet: {
        title: 'NetherNet',
        intro: 'Transport of the Bedrock 1.26.6x client, served next to RakNet. Without it, this client cannot connect.',
        fields: {
          enabled: { label: 'Serve NetherNet' },
          udp_port: {
            label: 'WebRTC UDP port',
            help: '0: an ephemeral port per connection, like BDS. Set it for a server behind a NAT.',
          },
          public_ip: {
            label: 'Public IP address',
            help: 'Announced to players outside the local network. Needs a fixed UDP port.',
          },
          public_port: {
            label: 'Public port',
            help: 'Port that the NAT forwards to the UDP port. 0: the same.',
          },
          key_file: {
            label: 'Operator key file',
            help: 'Created on first start. Changing it asks every player the trust question again.',
          },
          domain: {
            label: 'Domain',
            help: 'Like BDS; leave it at self.',
          },
          lan_visibility: {
            label: 'Announce the server on the local network',
            help: 'Answer to LAN discovery (UDP port 7551), like enable-lan-visibility in BDS. Off: a player who picked the server in the local network tab could not connect to it yet.',
          },
          lan_discovery_port: {
            label: 'LAN discovery port',
            help: 'The game queries no port other than 7551; another port is only for tests.',
          },
        },
      },
      plugins: {
        title: 'Plugins',
        fields: {
          directory: {
            label: 'Plugin folder',
            help: 'One subfolder per plugin. Their data goes into plugin_data/.',
          },
        },
      },
      resource_pack: {
        title: 'Resource packs',
        fields: {
          directory: {
            label: 'Pack folder',
            help: 'Subfolders and .mcpack files, sent to each player on joining.',
          },
          must_accept: {
            label: 'Required packs',
            help: 'The player must accept the packs to join. Without this, Bedrock may ignore interface overrides.',
          },
        },
      },
      menu_forge: {
        title: 'Menu Forge',
        fields: {
          enabled: { label: 'Load the Menu Forge menus' },
          directory: {
            label: 'Studio export folder',
            help: 'Holds runtime.json and pack/.',
          },
          menu_command: {
            label: '/menu opens Menu Forge',
            help: 'Off: /menu opens the old forms.',
          },
        },
      },
      webui: {
        title: 'Web panel',
        intro: 'Off by default. Outside 127.0.0.1, serve it behind HTTPS.',
        fields: {
          enabled: { label: 'Enable the web panel' },
          bind: {
            label: 'Listen address',
            help: 'Address and port. 127.0.0.1: reachable from this machine only.',
          },
          database_url: {
            label: 'Database',
            help: 'sqlite://, or postgres:// and mongodb:// if the server is built with these options.',
          },
          session_duration_hours: { label: 'Session length (hours)' },
        },
      },
      webui_tls: {
        title: 'Web panel HTTPS',
        fields: {
          enabled: {
            label: 'Serve over HTTPS',
            help: 'With the certificate and key below, in PEM format.',
          },
          cert_path: { label: 'Certificate (PEM)' },
          key_path: { label: 'Private key (PEM)' },
        },
      },
      rcon: {
        title: 'RCON',
        intro: 'Remote console in the Source format, compatible with mcrcon. The password travels in clear text: keep it behind a firewall.',
        fields: {
          enabled: { label: 'Enable RCON' },
          address: { label: 'Listen address' },
          port: { label: 'TCP port' },
          password: { label: 'Password' },
        },
      },
      query: {
        title: 'Query',
        intro: 'GameSpy 4 Query protocol, read only: name, players and version for server list sites.',
        fields: {
          enabled: { label: 'Enable Query' },
          address: { label: 'Listen address' },
          port: {
            label: 'UDP port',
            help: '0: Query answers on the game port, like PocketMine-MP. Another port opens a separate socket.',
          },
        },
      },
      logging: {
        title: 'Logs',
        fields: {
          directory: { label: 'Log folder' },
          rotation: {
            label: 'Rotation',
            options: { daily: 'One file per day', hourly: 'One file per hour', minutely: 'One file per minute', never: 'A single file' },
          },
          max_files: {
            label: 'Files kept',
            help: '0: all of them.',
          },
          level: {
            label: 'Level',
            help: 'RUST_LOG format; RUST_LOG takes over if it is set.',
          },
          stdout: { label: 'Write to the console' },
          file: { label: 'Write to a file' },
          ansi: { label: 'Colors in the console' },
        },
      },
      console: {
        title: 'Console',
        intro: 'Console of the terminal the server runs in. The command line wins: --console=plain, --console=interactive, --no-banner.',
        fields: {
          mode: {
            label: 'Mode',
            help: 'Outside a terminal (redirection, service, container without a pseudo-terminal), the console always goes line by line.',
            options: { auto: 'auto: interactive in a terminal', interactive: 'interactive: logo, input with completion, status bar', plain: 'plain: line by line' },
          },
          banner: {
            label: 'Logo at startup',
            help: 'Logo and server information at the top of the interactive console.',
          },
          history_file: {
            label: 'Command history',
            help: 'File read again at startup, in the launch folder. Empty: history kept in memory only.',
          },
        },
      },
    },
  },

  /** Strings of the browser scripts (docs/js/), written to docs/js/en/strings.js. */
  client: {
    copy: 'Copy',
    copied: 'Copied',
    theme: { toLight: 'Switch to the light theme', toDark: 'Switch to the dark theme' },
    menu: { open: 'Open the menu', close: 'Close the menu' },
    search: { empty: 'No page contains these words.' },
    release: 'Version {version}, {date}',
    commands: {
      all: { one: '{n} command', other: '{n} commands' },
      some: '{shown} of {n} commands',
    },
    replay: { step: 'Step {n} of {total}' },
    swipe: { label: 'Visible share of the map: {left} on the left, {right} on the right' },
    chunk: {
      head: '<p><strong>Sub-chunk {index}</strong>, from y {from} to y {to}: {blocks} blocks.</p>',
      single: '<p>A single state, <code>{state}</code>: 0 bits per block, no index to send.</p>',
      palette: {
        one: '<p>Palette of {states} states. Each block only keeps its index in the palette, in {n} bit, so {bytes} bytes for the {blocks} indices.</p>',
        other: '<p>Palette of {states} states. Each block only keeps its index in the palette, in {n} bits, so {bytes} bytes for the {blocks} indices.</p>',
      },
    },
    config: {
      errors: {
        int64: 'A 64-bit integer.',
        int: 'A whole number.',
        min: 'At least {n}.',
        max: 'At most {n}.',
        ip: 'An IPv4 (203.0.113.10) or IPv6 address.',
        udpPort: 'With a public address, the UDP port must be fixed: the server refuses to start with 0.',
      },
      warnings: {
        webui: 'The web panel listens outside this machine without HTTPS: passwords and tokens travel in clear text.',
        rcon: 'RCON is enabled without a password.',
        nethernet: 'Without NetherNet, the Bedrock 1.26.6x client cannot connect.',
        generator: 'For terrain identical to BDS, choose the noise generator.',
        query: 'Query and the server use the same UDP port: RakNet already holds it, so Query will not start. Choose another port for Query.',
        notApplied: '{label} ({name}) is read but has no effect in the server yet.',
      },
      tomlHeader: '# server.toml composed on the MC-RS documentation',
      tomlDefaults: '# Every setting has its default value.',
      changed: { one: '{n} changed', other: '{n} changed' },
      imported: { one: '{n} setting imported', other: '{n} settings imported' },
      unknown: '; unknown to MC-RS, ignored: {list}',
      motdLocal: '§cMC-RS §flocal',
      motdPublic: '§c§lMy server',
    },
  },
};
