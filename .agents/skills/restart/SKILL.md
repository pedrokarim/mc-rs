---
name: restart
description: Arrêter le serveur mc-rs, le recompiler en release, puis le relancer depuis run/. À utiliser quand l'utilisateur demande de relancer ou de redémarrer le serveur après une modification du code.
---

# Relancer le serveur

1. Arrêter le serveur en cours :
   `powershell -Command "Get-Process mc-rs-server -ErrorAction SilentlyContinue | Stop-Process -Force"`
2. Compiler : `cargo build --release`. N'afficher que les erreurs ; s'il y en a, s'arrêter là.
3. Lancer comme le skill `launch` (étapes 2 à 4) : en tâche de fond, depuis `run/`, sans redirection.

   ```bash
   cd run && RUST_BACKTRACE=full RUST_LOG=info ../target/release/mc-rs-server.exe
   ```

4. Attendre `Server listening on` dans `run/logs/server.<AAAA-MM-JJ>.log`, afficher les 20 premières
   lignes, puis dire : « Build OK, serveur relancé. Connecte-toi. »
