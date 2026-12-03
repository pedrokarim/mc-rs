---
name: commit
description: Indexer toutes les modifications de mc-rs et les commiter avec le message donné par l'utilisateur. À utiliser quand l'utilisateur demande de commiter avec un message précis.
---

# Commiter

1. `git status --short` : vérifier qu'aucun fichier inattendu ne part (fichier produit par le serveur hors
   de `run/`, secret, gros binaire). En cas de doute, demander.
2. `git add -A`
3. `git commit` avec le message donné par l'utilisateur. Les messages du dépôt sont en français, au format
   `type(portée): résumé`, et ne portent aucune signature d'agent.
4. Afficher le hash et le résumé du commit.
