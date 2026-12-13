// Réglages de server.toml, relevés dans crates/mc-rs-server/src/config.rs et crates/mc-rs-webui/src/config.rs.
// Source unique : build.mjs en tire les tableaux de la page Configuration et le composeur interactif
// (docs/js/config-schema.js). Un réglage ajouté au code s'ajoute ici.
//
// type : string, int, bool, select, ip ; default : valeur du code quand la section ou la clé manque ;
// notApplied : réglage lu mais sans effet dans le serveur (à retirer quand le code l'applique).

export const CONFIG_SCHEMA = [
  {
    id: 'server',
    title: 'Serveur',
    intro: 'Identité du serveur dans la liste du jeu, port, nombre de joueurs.',
    fields: [
      { key: 'motd', type: 'string', default: 'MC-RS Server', label: 'Nom du serveur', help: 'Première ligne dans la liste des serveurs. Les codes de couleur § sont acceptés.' },
      { key: 'sub_motd', type: 'string', default: 'Powered by Rust', label: 'Sous-titre', notApplied: true, help: 'Pas encore utilisé : la réponse au ping met le nom du monde à cette place, comme BDS.' },
      { key: 'port', type: 'int', default: 19132, min: 1, max: 65535, label: 'Port', help: 'Port UDP de RakNet, et port TCP de la signalisation NetherNet.' },
      { key: 'max_players', type: 'int', default: 20, min: 1, max: 1000, label: 'Joueurs au plus', help: 'Au-delà, le joueur est refusé comme sur BDS (« Le serveur est plein »). La liste des serveurs affiche les joueurs connectés et ce maximum. /setmaxplayers le change sans redémarrer.' },
      { key: 'online_mode', type: 'bool', default: false, label: 'Authentification Xbox Live', help: 'Vérifie le jeton de chaque joueur auprès des services de Minecraft, comme BDS et PocketMine-MP, et refuse un joueur non connecté à Xbox Live. Le serveur doit pouvoir joindre ces services en HTTPS. BDS l\'active par défaut.' },
      { key: 'view_distance', type: 'int', default: 16, min: 2, max: 32, label: 'Distance de vue (chunks)', help: 'Le client peut demander moins, jamais plus.' },
      { key: 'tick_rate', type: 'int', default: 10, min: 1, max: 50, label: 'Durée d\'un tick serveur (ms)', help: '10 ms donne 100 ticks par seconde pour le réseau ; le jeu avance d\'un tick toutes les 5 boucles. À laisser à 10.' },
    ],
  },
  {
    id: 'world',
    title: 'Monde',
    intro: 'Le monde est créé au premier lancement avec ces réglages ; changer de générateur ensuite ne modifie que les chunks pas encore générés.',
    fields: [
      { key: 'name', type: 'string', default: 'world', label: 'Nom du monde', help: 'Dossier worlds/<nom>/. Changer de nom ouvre ou crée un autre monde.' },
      { key: 'generator', type: 'select', default: 'normal', options: [['noise', 'noise : terrain de BDS (recommandé)'], ['normal', 'normal : ancien générateur Simplex'], ['flat', 'flat : monde plat']], label: 'Générateur', help: 'noise reproduit le terrain, les biomes et les structures de BDS pour une même graine.' },
      { key: 'seed', type: 'int', big: true, default: 0, label: 'Graine', help: '0 : tirée au hasard puis gardée dans worlds/<nom>/level_seed.txt. Même graine et générateur noise : même terrain que BDS.' },
      { key: 'generation_threads', type: 'int', default: 0, min: 0, max: 64, label: 'Threads de génération', help: '0 : automatique, nombre de cœurs moins deux, entre 1 et 4.' },
    ],
  },
  {
    id: 'gameplay',
    title: 'Jeu',
    intro: 'Valeurs de départ ; les commandes /gamemode, /difficulty et /gamerule les changent en jeu.',
    fields: [
      { key: 'gamemode', type: 'select', default: 'survival', options: [['survival', 'Survie'], ['creative', 'Créatif'], ['adventure', 'Aventure'], ['spectator', 'Spectateur']], label: 'Mode de jeu', help: 'Mode des nouveaux joueurs. Une valeur inconnue donne la survie, comme BDS.' },
      { key: 'difficulty', type: 'select', default: 'normal', options: [['peaceful', 'Paisible'], ['easy', 'Facile'], ['normal', 'Normale'], ['hard', 'Difficile']], label: 'Difficulté' },
      { key: 'pvp', type: 'bool', default: true, label: 'Combat entre joueurs', help: 'Valeur de la règle pvp à chaque démarrage. /gamerule pvp la change ensuite, jusqu\'à l\'arrêt du serveur.' },
      { key: 'do_daylight_cycle', type: 'bool', default: true, label: 'Cycle jour et nuit', help: 'Une journée dure 20 minutes. Valeur de la règle doDaylightCycle à chaque démarrage.' },
      { key: 'do_weather_cycle', type: 'bool', default: false, label: 'Changements de météo', help: 'Pluie et orage. Valeur de la règle doWeatherCycle à chaque démarrage.' },
    ],
  },
  {
    id: 'nethernet',
    title: 'NetherNet',
    intro: 'Transport du client Bedrock 1.26.6x, servi à côté de RakNet. Sans lui, ce client ne peut pas se connecter.',
    fields: [
      { key: 'enabled', type: 'bool', default: true, label: 'Servir NetherNet' },
      { key: 'udp_port', type: 'int', default: 0, min: 0, max: 65535, label: 'Port UDP de WebRTC', help: '0 : un port éphémère par connexion, comme BDS. À fixer pour un serveur derrière un NAT.' },
      { key: 'public_ip', type: 'ip', default: null, label: 'Adresse IP publique', help: 'Annoncée aux joueurs hors du réseau local. Exige un port UDP fixe.' },
      { key: 'public_port', type: 'int', default: 0, min: 0, max: 65535, label: 'Port public', help: 'Port que le NAT redirige vers le port UDP. 0 : le même.' },
      { key: 'key_file', type: 'string', default: 'nethernet_identity_key.pem', label: 'Fichier de la clé d\'opérateur', help: 'Créé au premier démarrage. Le changer fait reposer la question de confiance à tous les joueurs.' },
      { key: 'domain', type: 'string', default: 'self', label: 'Domaine', help: 'Comme BDS ; à laisser à self.' },
      { key: 'lan_visibility', type: 'bool', default: false, label: 'Annoncer le serveur sur le réseau local', help: 'Réponse à la découverte LAN (port UDP 7551), comme enable-lan-visibility de BDS. Désactivée : un joueur qui choisirait le serveur dans l\'onglet du réseau local ne pourrait pas encore s\'y connecter.' },
      { key: 'lan_discovery_port', type: 'int', default: 7551, min: 1, max: 65535, label: 'Port de la découverte LAN', help: 'Le jeu n\'en interroge pas d\'autre que 7551 ; un autre port ne sert qu\'aux tests.' },
    ],
  },
  {
    id: 'plugins',
    title: 'Plugins',
    fields: [
      { key: 'directory', type: 'string', default: 'plugins', label: 'Dossier des plugins', help: 'Un sous-dossier par plugin. Leurs données vont dans plugin_data/.' },
    ],
  },
  {
    id: 'resource_pack',
    title: 'Packs de ressources',
    fields: [
      { key: 'directory', type: 'string', default: 'resource_packs', label: 'Dossier des packs', help: 'Sous-dossiers et fichiers .mcpack, envoyés à chaque joueur à la connexion.' },
      { key: 'must_accept', type: 'bool', default: true, label: 'Packs obligatoires', help: 'Le joueur doit accepter les packs pour entrer. Sans cela, Bedrock peut ignorer les surcharges d\'interface.' },
    ],
  },
  {
    id: 'menu_forge',
    title: 'Menu Forge',
    fields: [
      { key: 'enabled', type: 'bool', default: true, label: 'Charger les menus Menu Forge' },
      { key: 'directory', type: 'string', default: 'menu_forge/export', label: 'Dossier d\'export du studio', help: 'Contient runtime.json et pack/.' },
      { key: 'menu_command', type: 'bool', default: true, label: '/menu ouvre Menu Forge', help: 'Désactivé : /menu ouvre les anciens formulaires.' },
    ],
  },
  {
    id: 'webui',
    title: 'Panneau web',
    intro: 'Désactivé par défaut. Hors de 127.0.0.1, servez-le derrière HTTPS.',
    fields: [
      { key: 'enabled', type: 'bool', default: false, label: 'Activer le panneau web' },
      { key: 'bind', type: 'string', default: '127.0.0.1:8080', label: 'Adresse d\'écoute', help: 'Adresse et port. 127.0.0.1 : accessible depuis la machine seulement.' },
      { key: 'database_url', type: 'string', default: 'sqlite://webui.db', label: 'Base de données', help: 'sqlite://, ou postgres:// et mongodb:// si le serveur est compilé avec ces options.' },
      { key: 'session_duration_hours', type: 'int', default: 24, min: 1, max: 8760, label: 'Durée d\'une session (heures)' },
    ],
  },
  {
    id: 'webui.tls',
    title: 'HTTPS du panneau web',
    fields: [
      { key: 'enabled', type: 'bool', default: false, label: 'Servir en HTTPS', help: 'Avec le certificat et la clé ci-dessous, au format PEM.' },
      { key: 'cert_path', type: 'string', default: '', label: 'Certificat (PEM)' },
      { key: 'key_path', type: 'string', default: '', label: 'Clé privée (PEM)' },
    ],
  },
  {
    id: 'rcon',
    title: 'RCON',
    intro: 'Console distante au format Source, compatible mcrcon. Le mot de passe circule en clair : à garder derrière un pare-feu.',
    fields: [
      { key: 'enabled', type: 'bool', default: false, label: 'Activer RCON' },
      { key: 'address', type: 'string', default: '127.0.0.1', label: 'Adresse d\'écoute' },
      { key: 'port', type: 'int', default: 25575, min: 1, max: 65535, label: 'Port TCP' },
      { key: 'password', type: 'string', default: '', label: 'Mot de passe', secret: true },
    ],
  },
  {
    id: 'query',
    title: 'Query',
    intro: 'Protocole Query de GameSpy 4, en lecture seule : nom, joueurs et version pour les sites de classement.',
    fields: [
      { key: 'enabled', type: 'bool', default: false, label: 'Activer Query' },
      { key: 'address', type: 'string', default: '0.0.0.0', label: 'Adresse d\'écoute' },
      { key: 'port', type: 'int', default: 0, min: 0, max: 65535, label: 'Port UDP', help: '0 : Query répond sur le port du jeu, comme PocketMine-MP. Un autre port ouvre un socket à part.' },
    ],
  },
  {
    id: 'logging',
    title: 'Journaux',
    fields: [
      { key: 'directory', type: 'string', default: 'logs', label: 'Dossier des journaux' },
      { key: 'rotation', type: 'select', default: 'daily', options: [['daily', 'Un fichier par jour'], ['hourly', 'Un fichier par heure'], ['minutely', 'Un fichier par minute'], ['never', 'Un seul fichier']], label: 'Rotation' },
      { key: 'max_files', type: 'int', default: 14, min: 0, max: 10000, label: 'Fichiers gardés', help: '0 : tous.' },
      { key: 'level', type: 'string', default: 'info,mc_rs_raknet=debug', label: 'Niveau', help: 'Format de RUST_LOG, qui prend le dessus s\'il est défini.' },
      { key: 'stdout', type: 'bool', default: true, label: 'Écrire dans la console' },
      { key: 'file', type: 'bool', default: true, label: 'Écrire dans un fichier' },
      { key: 'ansi', type: 'bool', default: true, label: 'Couleurs dans la console' },
    ],
  },
  {
    id: 'console',
    title: 'Console',
    intro: 'Console du terminal où tourne le serveur. La ligne de commande l\'emporte : --console=plain, --console=interactive, --no-banner.',
    fields: [
      { key: 'mode', type: 'select', default: 'auto', options: [['auto', 'auto : interactive dans un terminal'], ['interactive', 'interactive : logo, saisie avec complétion, barre d\'état'], ['plain', 'plain : ligne par ligne']], label: 'Mode', help: 'Hors d\'un terminal (redirection, service, conteneur sans pseudo-terminal), la console passe toujours ligne par ligne.' },
      { key: 'banner', type: 'bool', default: true, label: 'Logo au démarrage', help: 'Logo et informations du serveur en tête de la console interactive.' },
      { key: 'history_file', type: 'string', default: 'console_history.txt', label: 'Historique des commandes', help: 'Fichier relu au démarrage, dans le dossier de lancement. Vide : historique gardé en mémoire seulement.' },
    ],
  },
];
