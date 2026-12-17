// French strings of the site. Same keys as en.mjs; a key missing here stops the build (i18n.mjs).
// French typography (non-breaking spaces before : ; ! ? and %) is added by build.mjs on French pages: write a
// plain space here.

export default {
  format: {
    percent: '{n} %',
  },

  site: {
    language: { name: 'Français', switch: 'Lire cette page en français' },
    header: {
      home: 'Accueil',
      start: 'Démarrer',
      docs: 'Documentation',
      skip: 'Aller au contenu',
      navLabel: 'Principale',
      search: 'Rechercher',
      github: 'Dépôt GitHub',
      searchDialog: 'Rechercher dans la documentation',
      searchPlaceholder: 'Rechercher : NetherNet, server.toml, /menu…',
    },
    footer: {
      eco: "Les sites de l'écosystème",
      legal: "Licence MIT. Minecraft est une marque de Mojang ; MC-RS n'est ni affilié à Mojang ni approuvé par Mojang.",
    },
    docs: {
      sidebarButton: 'Pages de la documentation',
      sidebarLabel: 'Documentation',
      toc: 'Sur cette page',
      neighbours: 'Pages voisines',
      previous: 'Page précédente',
      next: 'Page suivante',
      edit: 'Modifier cette page sur GitHub',
    },
    downloads: {
      windows: 'Télécharger pour Windows',
      linux: 'Télécharger pour Linux',
      latest: 'Dernière version publiée sur GitHub',
      all: 'Toutes les versions et leurs notes',
    },
    code: { terminal: 'Terminal', text: 'Texte' },
    sections: {
      start: 'Démarrer',
      game: 'Le jeu',
      network: 'Réseau',
      extend: 'Étendre le serveur',
      project: 'Le projet',
    },
    pages: {
      overview: 'Présentation',
      install: 'Installer et lancer',
      configuration: 'Configuration',
      world: 'Monde et génération',
      gameplay: 'Survie et gameplay',
      commands: 'Commandes',
      networking: 'Connexion des joueurs',
      protocol: 'Protocole',
      plugins: 'Plugins Lua',
      'resource-packs': 'Packs et interfaces',
      'menu-forge': 'Menu Forge',
      'web-panel': 'Panneau web',
      architecture: 'Architecture',
      parity: 'Parité avec BDS',
      roadmap: 'Feuille de route',
    },
  },

  progress: {
    domainGroups: {
      bench: 'Le jeu, rejoué contre BDS',
      world: 'Le monde, comparé bloc à bloc',
    },
    groups: {
      survival: {
        name: 'Partie de survie',
        note: 'harnais identiques, des premières bûches au Nether, redstone, cultures et règles de jeu comprises',
      },
      connection: {
        name: 'Connexion et paquets',
        note: 'harnais identiques : séquence de connexion, paquets du client, refus, statistiques',
      },
      admin: {
        name: 'Joueur, commandes et administration',
        note: "harnais identiques : modes de jeu, opérateurs, liste d'autorisation, réglages du serveur",
      },
      inventory: {
        name: 'Inventaire, objets et postes',
        note: 'harnais identiques : demandes de pile, postes de travail, usage de chaque objet',
      },
      blocks: { name: 'Blocs' },
      mobs: {
        name: 'Mobs et combat',
        note: 'harnais identiques : apparition, déplacements, attaques, wither, volants, armes',
      },
      villages: {
        name: 'Villages, patrouilles et raids',
        note: 'harnais identiques : villageois, patrouilles de pillards, vagues des raids',
      },
      world: { name: 'Monde' },
      other: { name: 'Autres suites' },
    },
    rows: {
      mass: {
        name: 'Blocs posés et cassés',
        note: 'blocs sans comportement propre, posés par commande et par le joueur puis cassés : toutes les comparaisons identiques',
      },
      loot: { name: 'Tables de butin', note: 'tables tirées 300 fois chacune par /loot, mêmes fréquences que BDS' },
      biomes: { name: "Biomes de l'Overworld", note: 'des colonnes ont le même biome que chez BDS, même graine' },
      locate: {
        name: 'Biomes trouvés par /locate',
        note: 'harnais identiques : chaque biome cherché, puis 3 × 3 colonnes autour du point de BDS',
      },
      water: { name: 'Eau et cavités', note: "des blocs d'eau et d'air des aquifères aux mêmes places" },
      nether: { name: 'Nether', note: 'des blocs identiques dans la zone la moins fidèle des trois relevées' },
      end: { name: "Île centrale de l'End", note: 'des blocs identiques' },
      structures: {
        name: 'Structures',
        note: 'familles de structures construites comme chez BDS ; villages, cités antiques et portails en ruine encore proches',
      },
    },
    ofTotal: '{ok} sur {total}',
    meterLabel: '{name} : {value}, {note}',
    states: {
      verified: {
        legend: 'vérifié contre BDS',
        column: 'vérifié',
        count: { one: '{count} vérifié contre BDS', other: '{count} vérifiés contre BDS' },
      },
      done: { legend: 'codé', column: 'codé', count: { one: '{count} codé', other: '{count} codés' } },
      partial: { legend: 'partiel', column: 'partiel', count: { one: '{count} partiel', other: '{count} partiels' } },
      unsorted: {
        legend: 'pas encore trié',
        column: 'pas encore trié',
        count: { one: '{count} pas encore trié', other: '{count} pas encore triés' },
      },
      missing: { legend: 'absent', column: 'absent', count: { one: '{count} absent', other: '{count} absents' } },
    },
    inventory: {
      title: 'Tout ce que contient BDS, au {date}',
      states: 'États',
      caption: `Chaque barre est un domaine de BDS, découpé par état ; le pourcentage compte les éléments vérifiés et codés.
Survoler une couleur donne son nombre.`,
      tableSummary: 'Les nombres en tableau',
      domain: 'Domaine',
      total: 'Total',
      segment: '{name} : {state} sur {total}',
      barLabel: '{name} : {note}, sur {total}',
      domains: {
        packets: 'Paquets',
        commands: 'Commandes',
        gameRules: 'Règles de jeu',
        entities: 'Entités',
        blocks: 'Blocs',
        items: 'Objets',
        recipes: 'Recettes',
        loot: 'Tables de butin',
        trades: 'Échanges',
        spawnRules: "Règles d'apparition",
        biomes: 'Biomes',
        effects: 'Effets',
        enchantments: 'Enchantements',
        engine: 'Mécaniques du moteur',
      },
    },
    bench: {
      harnesses: { one: '{n} harnais', other: '{n} harnais' },
      noReport: 'Pas de rapport complet dans le dépôt',
      noReportShort: 'aucun rapport complet dans le dépôt',
      summary: '{ok} harnais identiques sur {total}',
      suite: 'Suite',
      matching: 'Identiques',
      details: 'Relevé et écarts',
    },
    frise: {
      stage: 'Étape {n}',
      today: "Aujourd'hui",
      caption: "{n} étapes franchies depuis février 2026, lampes allumées ; les lampes éteintes sont la suite, dans l'ordre prévu.",
    },
    milestones: {
      'first-commit': { title: 'Premier commit', text: 'Réécriture de PocketMine-MP en Rust.' },
      'game-connects': { title: 'Le jeu se connecte', text: 'Protocole 944 (1.26.10) ; inventaires et combat portés de PocketMine-MP.' },
      'web-panel': { title: 'Panneau web', text: 'État, joueurs, console et monde dans un navigateur.' },
      'terrain-118': { title: 'Terrain de 1.18', text: 'Générateur des density functions, comme le jeu actuel.' },
      'bds-reference': { title: 'BDS devient la référence', text: "PocketMine-MP s'arrête au protocole 1001 ; MC-RS passe au 2169." },
      'menu-forge': { title: 'Menu Forge', text: 'Les menus du serveur dessinés dans le studio.' },
      compared: { title: 'Comparé à BDS', text: 'Protocole 2193 ; premiers paquets relevés sur BDS.' },
      'parity-bench': { title: 'Banc de parité', text: 'Protocole 2225 ; un bot joue les mêmes scénarios sur les deux serveurs.' },
      nethernet: { title: 'NetherNet', text: 'Le transport du jeu 1.26.6x, servi à côté de RakNet.' },
      'living-world': { title: 'Monde vivant', text: 'Mobs sauvegardés, bastions, événements des plugins.' },
      'bedrock-12670': { title: 'Bedrock 1.26.70', text: 'Protocole 2259 ; BDS 1.26.70.3 devient la référence du banc.' },
      chunks: { title: 'Chunks au rythme de BDS', text: "La vue d'un joueur chargée deux fois plus vite." },
      connection: { title: 'Connexion comme BDS', text: 'Paquets de départ, inventaire tenu par le serveur, raids.' },
      villages: { title: 'Villages et volants', text: 'Wither, blaze, ghast, phantom ; villageois guéris.' },
      'real-game': { title: 'Essai du vrai jeu', text: 'Une partie complète avec Minecraft 1.26.70 en NetherNet.' },
      movement: { title: 'Mouvement du joueur', text: 'Simulé et corrigé par le serveur, comme BDS.' },
      'sub-chunks': { title: 'Sous-chunks', text: 'Colonnes envoyées vides, sous-chunks à la demande du jeu.' },
      liquids: { title: 'Liquides et décor', text: 'Écoulement, arbres et fleurs aux places de BDS.' },
      'plugins-world': { title: 'Plugins dans le monde', text: 'Lire et poser des blocs, créer des entités sans commande.' },
      content: { title: 'Contenu ajouté', text: 'Objets, blocs et entités envoyés au jeu à la connexion.' },
      interfaces: { title: 'Interfaces et mécaniques', text: 'Menus, dégâts, faim, apparitions changés par un plugin.' },
    },
  },

  commands: {
    search: 'Chercher une commande',
    searchPlaceholder: 'tp, bloc, météo…',
    group: 'Catégorie',
    all: 'Toutes',
    origin: 'Provenance',
    originVanilla: 'Commandes de BDS',
    originOwn: 'Propres à MC-RS',
    empty: 'Aucune commande ne correspond.',
    notHandled: 'Annoncée, pas exécutée',
    allPlayers: 'Tous les joueurs',
    aliases: 'aussi {list}',
    forms: { one: '{n} forme', other: '{n} formes' },
    groups: {
      blocks: 'Blocs',
      chat: 'Chat',
      entities: 'Entités',
      execution: 'Exécution',
      functions: 'Fonctions',
      players: 'Joueurs',
      display: 'Affichage',
      scores: 'Scores',
      server: 'Serveur',
      structures: 'Structures',
      teleport: 'Téléportation',
      world: 'Monde',
      other: 'Autres',
    },
  },

  illustrations: {
    scenes: {
      'parity-setup': 'Plateforme de pierre en y = 199, un bloc de terre posé dessus en (2, 200, 0).',
      'parity-break': 'Le même bloc de terre, fissuré : le bot le frappe.',
      'parity-after': "Le bloc a disparu ; un petit cube de terre, l'objet lâché, est posé à sa place.",
    },
    chunk: {
      svgLabel: "Colonne de 24 sous-chunks empilés, de y -64 à y 320 : bedrock et ardoise en bas, pierre, surface d'herbe à y 64, puis quinze sous-chunks d'air.",
      pick: 'Sous-chunk',
      sendTitle: 'Arrivée chez le client',
      replayLabel: "Rejouer l'envoi de la colonne",
      asMcrs: 'Comme MC-RS',
      asBds: 'Comme BDS',
      mcrsLevelChunk: '<code>LevelChunk</code> : la colonne entière, ses 24 sous-chunks et ses biomes.',
      bdsLevelChunk: `<code>LevelChunk</code> : les biomes, aucun sous-chunk, et la limite de demande, {top} ici
          (le plus haut sous-chunk utile, compté depuis le bas).`,
      bdsRequest: '<code>SubChunkRequest</code>, envoyé par le jeu : 24 décalages, de -4 à 19.',
      bdsSubChunk: `<code>SubChunk</code> : un résultat par décalage, <code>Success</code> avec le sous-chunk, ou
          <code>SuccessAllAir</code> pour un sous-chunk d'air.`,
      volume: `Dans la suite <code>connexion</code> du banc, une colonne pèse en moyenne 17,6 Ko chez MC-RS
    et 20,0 Ko chez BDS (1,2 Ko de <code>LevelChunk</code>, 18,8 Ko de <code>SubChunk</code>) : la demande laisse au
    jeu le choix de l'ordre, sans gagner de place.`,
      caption: `Une colonne d'exemple, simplifiée : surface à y 64, air au-dessus. Choisir un sous-chunk montre sa palette
et la place que prennent ses 4 096 blocs ; les deux boutons rejouent l'envoi de la colonne par chaque serveur.`,
    },
  },

  config: {
    ui: {
      notApplied: "Sans effet pour l'instant",
      none: 'aucune',
      composer: 'Composeur de server.toml',
      presets: "Partir d'un modèle",
      presetLocal: 'Serveur local',
      presetBds: 'Monde comme BDS',
      presetPublic: 'Serveur public derrière un NAT',
      presetDefaults: 'Valeurs par défaut',
      import: 'Importer mon server.toml',
      previewLabel: 'Aperçu dans la liste des serveurs du jeu',
      previewHelp: "Aperçu de la ligne du serveur dans l'onglet Serveurs du jeu.",
      onlyChanged: "N'écrire que les réglages modifiés",
      download: 'Télécharger',
      key: 'Clé',
      default: 'Défaut',
      role: 'Rôle',
    },
    sections: {
      server: {
        title: 'Serveur',
        intro: 'Identité du serveur dans la liste du jeu, port, nombre de joueurs.',
        fields: {
          motd: {
            label: 'Nom du serveur',
            help: 'Première ligne dans la liste des serveurs. Les codes de couleur § sont acceptés.',
          },
          sub_motd: {
            label: 'Sous-titre',
            help: 'Pas encore utilisé : la réponse au ping met le nom du monde à cette place, comme BDS.',
          },
          port: {
            label: 'Port',
            help: 'Port UDP de RakNet, et port TCP de la signalisation NetherNet.',
          },
          max_players: {
            label: 'Joueurs au plus',
            help: 'Au-delà, le joueur est refusé comme sur BDS (« Le serveur est plein »). La liste des serveurs affiche les joueurs connectés et ce maximum. /setmaxplayers le change sans redémarrer.',
          },
          online_mode: {
            label: 'Authentification Xbox Live',
            help: 'Vérifie le jeton de chaque joueur auprès des services de Minecraft, comme BDS et PocketMine-MP, et refuse un joueur non connecté à Xbox Live. Le serveur doit pouvoir joindre ces services en HTTPS. BDS l\'active par défaut.',
          },
          view_distance: {
            label: 'Distance de vue (chunks)',
            help: 'Le client peut demander moins, jamais plus.',
          },
          tick_rate: {
            label: 'Durée d\'un tick serveur (ms)',
            help: '10 ms donne 100 ticks par seconde pour le réseau ; le jeu avance d\'un tick toutes les 5 boucles. À laisser à 10.',
          },
        },
      },
      world: {
        title: 'Monde',
        intro: 'Le monde est créé au premier lancement avec ces réglages ; changer de générateur ensuite ne modifie que les chunks pas encore générés.',
        fields: {
          name: {
            label: 'Nom du monde',
            help: 'Dossier worlds/<nom>/. Changer de nom ouvre ou crée un autre monde.',
          },
          generator: {
            label: 'Générateur',
            help: 'noise reproduit le terrain, les biomes et les structures de BDS pour une même graine.',
            options: { noise: 'noise : terrain de BDS (recommandé)', normal: 'normal : ancien générateur Simplex', flat: 'flat : monde plat' },
          },
          seed: {
            label: 'Graine',
            help: '0 : tirée au hasard puis gardée dans worlds/<nom>/level_seed.txt. Même graine et générateur noise : même terrain que BDS.',
          },
          generation_threads: {
            label: 'Threads de génération',
            help: '0 : automatique, nombre de cœurs moins deux, entre 1 et 4.',
          },
        },
      },
      gameplay: {
        title: 'Jeu',
        intro: 'Valeurs de départ ; les commandes /gamemode, /difficulty et /gamerule les changent en jeu.',
        fields: {
          gamemode: {
            label: 'Mode de jeu',
            help: 'Mode des nouveaux joueurs. Une valeur inconnue donne la survie, comme BDS.',
            options: { survival: 'Survie', creative: 'Créatif', adventure: 'Aventure', spectator: 'Spectateur' },
          },
          difficulty: {
            label: 'Difficulté',
            options: { peaceful: 'Paisible', easy: 'Facile', normal: 'Normale', hard: 'Difficile' },
          },
          pvp: {
            label: 'Combat entre joueurs',
            help: 'Valeur de la règle pvp à chaque démarrage. /gamerule pvp la change ensuite, jusqu\'à l\'arrêt du serveur.',
          },
          do_daylight_cycle: {
            label: 'Cycle jour et nuit',
            help: 'Une journée dure 20 minutes. Valeur de la règle doDaylightCycle à chaque démarrage.',
          },
          do_weather_cycle: {
            label: 'Changements de météo',
            help: 'Pluie et orage. Valeur de la règle doWeatherCycle à chaque démarrage.',
          },
        },
      },
      nethernet: {
        title: 'NetherNet',
        intro: 'Transport du client Bedrock 1.26.6x, servi à côté de RakNet. Sans lui, ce client ne peut pas se connecter.',
        fields: {
          enabled: {
            label: 'Servir NetherNet',
          },
          udp_port: {
            label: 'Port UDP de WebRTC',
            help: '0 : un port éphémère par connexion, comme BDS. À fixer pour un serveur derrière un NAT.',
          },
          public_ip: {
            label: 'Adresse IP publique',
            help: 'Annoncée aux joueurs hors du réseau local. Exige un port UDP fixe.',
          },
          public_port: {
            label: 'Port public',
            help: 'Port que le NAT redirige vers le port UDP. 0 : le même.',
          },
          key_file: {
            label: 'Fichier de la clé d\'opérateur',
            help: 'Créé au premier démarrage. Le changer fait reposer la question de confiance à tous les joueurs.',
          },
          domain: {
            label: 'Domaine',
            help: 'Comme BDS ; à laisser à self.',
          },
          lan_visibility: {
            label: 'Annoncer le serveur sur le réseau local',
            help: 'Réponse à la découverte LAN (port UDP 7551), comme enable-lan-visibility de BDS. Désactivée : un joueur qui choisirait le serveur dans l\'onglet du réseau local ne pourrait pas encore s\'y connecter.',
          },
          lan_discovery_port: {
            label: 'Port de la découverte LAN',
            help: 'Le jeu n\'en interroge pas d\'autre que 7551 ; un autre port ne sert qu\'aux tests.',
          },
        },
      },
      plugins: {
        title: 'Plugins',
        fields: {
          directory: {
            label: 'Dossier des plugins',
            help: 'Un sous-dossier par plugin. Leurs données vont dans plugin_data/.',
          },
        },
      },
      resource_pack: {
        title: 'Packs de ressources',
        fields: {
          directory: {
            label: 'Dossier des packs',
            help: 'Sous-dossiers et fichiers .mcpack, envoyés à chaque joueur à la connexion.',
          },
          must_accept: {
            label: 'Packs obligatoires',
            help: 'Le joueur doit accepter les packs pour entrer. Sans cela, Bedrock peut ignorer les surcharges d\'interface.',
          },
        },
      },
      menu_forge: {
        title: 'Menu Forge',
        fields: {
          enabled: {
            label: 'Charger les menus Menu Forge',
          },
          directory: {
            label: 'Dossier d\'export du studio',
            help: 'Contient runtime.json et pack/.',
          },
          menu_command: {
            label: '/menu ouvre Menu Forge',
            help: 'Désactivé : /menu ouvre les anciens formulaires.',
          },
        },
      },
      webui: {
        title: 'Panneau web',
        intro: 'Désactivé par défaut. Hors de 127.0.0.1, servez-le derrière HTTPS.',
        fields: {
          enabled: {
            label: 'Activer le panneau web',
          },
          bind: {
            label: 'Adresse d\'écoute',
            help: 'Adresse et port. 127.0.0.1 : accessible depuis la machine seulement.',
          },
          database_url: {
            label: 'Base de données',
            help: 'sqlite://, ou postgres:// et mongodb:// si le serveur est compilé avec ces options.',
          },
          session_duration_hours: {
            label: 'Durée d\'une session (heures)',
          },
        },
      },
      webui_tls: {
        title: 'HTTPS du panneau web',
        fields: {
          enabled: {
            label: 'Servir en HTTPS',
            help: 'Avec le certificat et la clé ci-dessous, au format PEM.',
          },
          cert_path: {
            label: 'Certificat (PEM)',
          },
          key_path: {
            label: 'Clé privée (PEM)',
          },
        },
      },
      rcon: {
        title: 'RCON',
        intro: 'Console distante au format Source, compatible mcrcon. Le mot de passe circule en clair : à garder derrière un pare-feu.',
        fields: {
          enabled: {
            label: 'Activer RCON',
          },
          address: {
            label: 'Adresse d\'écoute',
          },
          port: {
            label: 'Port TCP',
          },
          password: {
            label: 'Mot de passe',
          },
        },
      },
      query: {
        title: 'Query',
        intro: 'Protocole Query de GameSpy 4, en lecture seule : nom, joueurs et version pour les sites de classement.',
        fields: {
          enabled: {
            label: 'Activer Query',
          },
          address: {
            label: 'Adresse d\'écoute',
          },
          port: {
            label: 'Port UDP',
            help: '0 : Query répond sur le port du jeu, comme PocketMine-MP. Un autre port ouvre un socket à part.',
          },
        },
      },
      logging: {
        title: 'Journaux',
        fields: {
          directory: {
            label: 'Dossier des journaux',
          },
          rotation: {
            label: 'Rotation',
            options: { daily: 'Un fichier par jour', hourly: 'Un fichier par heure', minutely: 'Un fichier par minute', never: 'Un seul fichier' },
          },
          max_files: {
            label: 'Fichiers gardés',
            help: '0 : tous.',
          },
          level: {
            label: 'Niveau',
            help: 'Format de RUST_LOG, qui prend le dessus s\'il est défini.',
          },
          stdout: {
            label: 'Écrire dans la console',
          },
          file: {
            label: 'Écrire dans un fichier',
          },
          ansi: {
            label: 'Couleurs dans la console',
          },
        },
      },
      console: {
        title: 'Console',
        intro: 'Console du terminal où tourne le serveur. La ligne de commande l\'emporte : --console=plain, --console=interactive, --no-banner.',
        fields: {
          mode: {
            label: 'Mode',
            help: 'Hors d\'un terminal (redirection, service, conteneur sans pseudo-terminal), la console passe toujours ligne par ligne.',
            options: { auto: 'auto : interactive dans un terminal', interactive: 'interactive : logo, saisie avec complétion, barre d\'état', plain: 'plain : ligne par ligne' },
          },
          banner: {
            label: 'Logo au démarrage',
            help: 'Logo et informations du serveur en tête de la console interactive.',
          },
          history_file: {
            label: 'Historique des commandes',
            help: 'Fichier relu au démarrage, dans le dossier de lancement. Vide : historique gardé en mémoire seulement.',
          },
        },
      },
    },
  },

  /** Strings of the browser scripts (docs/js/), written to docs/js/fr/strings.js. */
  client: {
    copy: 'Copier',
    copied: 'Copié',
    theme: { toLight: 'Passer au thème clair', toDark: 'Passer au thème sombre' },
    menu: { open: 'Ouvrir le menu', close: 'Fermer le menu' },
    search: { empty: 'Aucune page ne contient ces mots.' },
    release: 'Version {version} du {date}',
    commands: {
      all: { one: '{n} commande', other: '{n} commandes' },
      some: '{shown} sur {n} commandes',
    },
    replay: { step: 'Étape {n} sur {total}' },
    swipe: { label: 'Part de la carte visible : {left} à gauche, {right} à droite' },
    chunk: {
      head: '<p><strong>Sous-chunk {index}</strong>, de y {from} à y {to} : {blocks} blocs.</p>',
      single: '<p>Un seul état, <code>{state}</code> : 0 bit par bloc, aucun rang à envoyer.</p>',
      palette: {
        one: '<p>Palette de {states} états. Chaque bloc ne garde que son rang dans la palette, sur {n} bit, soit {bytes} octets pour les {blocks} rangs.</p>',
        other: '<p>Palette de {states} états. Chaque bloc ne garde que son rang dans la palette, sur {n} bits, soit {bytes} octets pour les {blocks} rangs.</p>',
      },
    },
    config: {
      errors: {
        int64: 'Un entier de 64 bits.',
        int: 'Un nombre entier.',
        min: 'Au moins {n}.',
        max: 'Au plus {n}.',
        ip: 'Une adresse IPv4 (203.0.113.10) ou IPv6.',
        udpPort: 'Avec une adresse publique, le port UDP doit être fixé : le serveur refuse de démarrer avec 0.',
      },
      warnings: {
        webui: 'Le panneau web écoute hors de la machine sans HTTPS : mots de passe et jetons circulent en clair.',
        rcon: 'RCON est activé sans mot de passe.',
        nethernet: 'Sans NetherNet, le client Bedrock 1.26.6x ne peut pas se connecter.',
        generator: 'Pour un terrain identique à celui de BDS, choisissez le générateur noise.',
        query: "Query et le serveur ont le même port UDP : RakNet l'occupe déjà, Query ne démarrera pas. Choisissez un autre port pour Query.",
        notApplied: "{label} ({name}) est lu mais n'a pas encore d'effet dans le serveur.",
      },
      tomlHeader: '# server.toml composé sur la documentation de MC-RS',
      tomlDefaults: '# Tous les réglages ont leur valeur par défaut.',
      changed: { one: '{n} modifié', other: '{n} modifiés' },
      imported: { one: '{n} réglage importé', other: '{n} réglages importés' },
      unknown: ' ; inconnus de MC-RS, ignorés : {list}',
      motdLocal: '§cMC-RS §fen local',
      motdPublic: '§c§lMon serveur',
    },
  },
};
