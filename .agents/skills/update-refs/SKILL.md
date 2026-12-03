---
name: update-refs
description: Vérifier et mettre à jour en avance rapide les dépôts git de référence de mc-rs dans .reference/ (PocketMine-MP, docs Mojang, gophertunnel, Cloudburst…). À utiliser quand l'utilisateur demande de mettre à jour les références, ou avant une montée de protocole.
---

# Mettre à jour les références

Vérifier et mettre à jour tous les dépôts git de référence dans `.reference/`.

## Étapes

1. Lister tous les sous-dossiers de `.reference/` qui sont des repos git.
2. Pour chacun :
   - `cd` dedans
   - `git fetch --tags origin` (silencieux)
   - Comparer le HEAD local avec `origin/<branche-courante>`
   - Si le local est en retard : `git pull --ff-only`
   - Si le local diverge ou a des modifications : signaler sans rien faire
3. Afficher un récapitulatif par dépôt avec :
   - Nom
   - Branche
   - Action effectuée (à jour / mis à jour avec N commits / divergence / erreur)

## Règles

- **Ne JAMAIS faire de `git pull` non-fast-forward** (pas de merge implicite).
- **Ne JAMAIS toucher au git de mc-rs** (la racine du projet) : seulement les sous-repos dans `.reference/`.
- Si un dépôt a des modifications locales (working tree dirty), ne pas pull, juste signaler.
- Si la branche locale n'a pas d'upstream, signaler sans rien faire.
- Utiliser `--ff-only` pour les pulls.

## Format de sortie attendu

```
=== Mise à jour des dépôts de référence ===

✓ BedrockData         [master]   à jour
✓ BedrockProtocol     [master]   3 commits récupérés
⚠ CloudburstProtocol  [3.0]      working tree modifié, pas de pull
✓ PocketMine-MP       [stable]   à jour
✓ bedrock-protocol-docs [main]   1 commit récupéré
✓ bedrock-rs          [main]     à jour
✓ dragonfly           [master]   à jour
✓ gophertunnel        [master]   2 commits récupérés
✓ prismarine-bedrock  [master]   à jour
✓ rak-rs              [master]   à jour

10/10 dépôts vérifiés : 3 mis à jour, 1 ignoré, 0 erreur.
```

## Implémentation

Utiliser un seul script bash compact qui itère sur les sous-dossiers `.reference/*/` et qui ne sortent que les lignes de récap (pas tout le verbose `git pull`). Exemple :

```bash
cd "$(git rev-parse --show-toplevel)"
echo "=== Mise à jour des dépôts de référence ==="
echo
updated=0; ignored=0; errored=0; total=0
for dir in .reference/*/; do
  [ -d "$dir/.git" ] || continue
  total=$((total+1))
  name=$(basename "$dir")
  pushd "$dir" > /dev/null

  branch=$(git symbolic-ref --short HEAD 2>/dev/null)
  if [ -z "$branch" ]; then
    printf "✗ %-25s [detached]  HEAD détaché, ignoré\n" "$name"
    ignored=$((ignored+1)); popd > /dev/null; continue
  fi

  if [ -n "$(git status --porcelain)" ]; then
    printf "⚠ %-25s [%s]  working tree modifié, pas de pull\n" "$name" "$branch"
    ignored=$((ignored+1)); popd > /dev/null; continue
  fi

  if ! git fetch --tags origin 2>/dev/null; then
    printf "✗ %-25s [%s]  fetch échoué\n" "$name" "$branch"
    errored=$((errored+1)); popd > /dev/null; continue
  fi

  local_sha=$(git rev-parse HEAD)
  remote_sha=$(git rev-parse "origin/$branch" 2>/dev/null)
  if [ -z "$remote_sha" ]; then
    printf "⚠ %-25s [%s]  pas de branche distante\n" "$name" "$branch"
    ignored=$((ignored+1)); popd > /dev/null; continue
  fi

  if [ "$local_sha" = "$remote_sha" ]; then
    printf "✓ %-25s [%s]  à jour\n" "$name" "$branch"
  else
    behind=$(git rev-list --count HEAD..origin/$branch 2>/dev/null)
    ahead=$(git rev-list --count origin/$branch..HEAD 2>/dev/null)
    if [ "$ahead" != "0" ]; then
      printf "⚠ %-25s [%s]  divergence (ahead=%s, behind=%s), pas de pull\n" "$name" "$branch" "$ahead" "$behind"
      ignored=$((ignored+1))
    elif git pull --ff-only --quiet origin "$branch" 2>/dev/null; then
      printf "✓ %-25s [%s]  %s commits récupérés\n" "$name" "$branch" "$behind"
      updated=$((updated+1))
    else
      printf "✗ %-25s [%s]  pull échoué\n" "$name" "$branch"
      errored=$((errored+1))
    fi
  fi
  popd > /dev/null
done
echo
echo "$total/$total dépôts vérifiés : $updated mis à jour, $ignored ignorés, $errored erreurs."
```

Lance le script avec un timeout généreux (600s) car certains repos sont gros (PocketMine-MP, dragonfly).
