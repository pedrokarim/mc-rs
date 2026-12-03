---
name: logs
description: Afficher les dernières lignes du journal du serveur mc-rs, sans le bruit des UnconnectedPing. À utiliser quand l'utilisateur demande les logs, le journal ou ce qui se passe sur le serveur.
---

# Lire le journal du serveur

Le serveur écrit son journal dans `run/logs/server.<AAAA-MM-JJ>.log` (un fichier par jour).

```bash
tail -n 100 run/logs/server.$(date +%Y-%m-%d).log | grep -v "UnconnectedPing" | tail -n 30
```

Si le fichier du jour n'existe pas (serveur pas lancé aujourd'hui), prendre le plus récent :

```bash
ls -t run/logs/server.*.log | head -n1 | xargs tail -n 100 | grep -v "UnconnectedPing" | tail -n 30
```

Un plantage laisse aussi `run/logs/CRASH-<horodatage>.log`.
