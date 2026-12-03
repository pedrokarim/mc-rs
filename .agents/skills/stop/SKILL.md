---
name: stop
description: Arrêter le serveur mc-rs qui tourne sur la machine. À utiliser quand l'utilisateur demande d'arrêter, de couper ou de tuer le serveur.
---

# Arrêter le serveur

```bash
powershell -Command "Get-Process mc-rs-server -ErrorAction SilentlyContinue | Stop-Process -Force"
```

Confirmer : « Serveur arrêté. »
