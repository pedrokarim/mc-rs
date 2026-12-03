---
name: launch
description: Arrêter le serveur mc-rs s'il tourne, puis le relancer en release depuis run/, sans recompiler. À utiliser quand l'utilisateur demande de lancer ou de démarrer le serveur.
---

# Lancer le serveur

Le serveur tourne depuis `run/`, son dossier d'exécution ignoré par git (`server.toml`, mondes, journaux) ;
voir « Organisation du dépôt » dans `AGENTS.md`.

1. Arrêter le serveur en cours :
   `powershell -Command "Get-Process mc-rs-server -ErrorAction SilentlyContinue | Stop-Process -Force"`
2. Le lancer en tâche de fond (il ne rend pas la main), sans redirection : il écrit lui-même son journal.
   `RUST_BACKTRACE=full` donne une backtrace complète dans le rapport de crash.

   ```bash
   cd run && RUST_BACKTRACE=full RUST_LOG=info ../target/release/mc-rs-server.exe
   ```

   Sur un clone neuf, `run/` n'existe pas : le créer. Le serveur y écrit un `server.toml` par défaut, qui
   doit lire le contenu du dépôt : `[plugins] directory = "../plugins"`,
   `[resource_pack] directory = "../resource_packs"`, `[menu_forge] directory = "../menu_forge/export"`.
3. Attendre la ligne `Server listening on` dans `run/logs/server.<AAAA-MM-JJ>.log` (date du jour), puis
   afficher les 20 premières lignes de ce journal.
4. Dire à l'utilisateur que le serveur tourne et qu'il peut se connecter. S'il plante, le rapport est dans
   `run/logs/CRASH-<horodatage>.log` (emplacement et backtrace, écrit avant la fin du processus).
