# Dimensions — éléments à faire après (suivis)

Liste des éléments restants pour finir les dimensions (Nether / End), après le gros
chantier génération + forteresse + block entities (fait). Réf chantier :
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md) ·
spec génération : [`27-DIMENSIONS-GENERATION-SPEC.md`](27-DIMENSIONS-GENERATION-SPEC.md).

## Génération du Nether : état mesuré et écarts restants (2026-12-05)

Mesure : 90 chunks autour de l'origine, graine 4817747595384169343, comparés bloc à bloc avec BDS 1.26.66.1
(`scripts/dev/dimension_blocks.py`, test ignoré `chunk_cache::tests::dump_dimension_chunks`). La zone ne
contient que les biomes enfer et forêt carmin.

| Partie | Source | Identique à BDS |
|---|---|---|
| Relief (netherrack, lave, air) | `nether_terrain.rs`, relevé sur BDS | 98,04 % des classes |
| Bedrock du plancher et du plafond | `nether_terrain.rs` | 100 % |
| Biomes | `nether_biomes.rs` | 100 % des colonnes |
| Surfaces (nylium, sable des âmes…) | `nether_surface.rs` | 96,7 % du nylium carmin |
| Tous les blocs | | 88,49 % |

Écarts restants, du plus visible au moins visible :
- [ ] Décoration : `nether_decorate.rs` vient encore de Nukkit (veines de gravier, de sable des âmes et de
  magma en trop, pas de veines de blackstone, champignons géants, vignes et glowstone placés ailleurs). À
  remplacer par les `feature_rules` de BDS et le post-traitement de `NetherGenerator` (0x1481ed1f0).
- [ ] Carvers du Nether (`nether_cave_carver`) : absents ; une partie de l'air de BDS (91,6 % retrouvé)
  vient de là.
- [ ] Plaques de `nether_wart_block` des forêts carmin : 3 %. La fréquence par défaut du bruit des variantes
  (0,0625) et la hauteur où il est lu (y = 0) sont supposées.
- [ ] Surfaces « capped » (vallée des âmes, deltas de basalte) et forêt biscornue : écrites d'après le code
  de BDS, jamais comparées (aucun de ces biomes dans la zone). Relever une zone qui les contient.
- [ ] Forteresses : le générateur actuel n'est pas celui de BDS (pièces fixes à porter).
- [ ] Bastions : laissés à l'agent `structures`.

## ✅ Déjà fait
- Terrain + biomes Nether/End (calibré Bedrock via Nukkit ; densités, surfaces, ores,
  végétation, fungi, deltas, glowstone…).
- End : piliers vanilla + cristaux, chorus, carte complète (centre/anneau/îles externes).
- **Forteresse du Nether** (générateur procédural) : ponts, couloirs, salles, nether wart.
- **Sous-système block entities** : persistance LevelDB + sync client.
- **Coffres de forteresse** : butin `nether_bridge` (consommé à l'ouverture).
- **Spawners de forteresse** : tick → apparition des blazes.

## 🔜 À faire après

### A. Structures du Nether
- [ ] **Bastion remnant** — piglins, blocs dorés / gilded blackstone, ponts, coffres de
  butin (`bastion_*`). Géométrie complexe (plusieurs variantes de salles).
- [ ] **Ruined portals** — portails en ruine (Nether **et** Overworld) : cadre d'obsidienne
  partiel, crying obsidian, or, lave, netherrack, coffre de butin enterré.
- [ ] **Nether fossils** — squelettes en `bone_block` dans les soul sand valleys.

### B. Block entities — consolidation
- [ ] **Persistance du `chest_manager`** : actuellement runtime-only → les coffres
  (forteresse incluse) se **re-remplissent au redémarrage** et les modifs joueur sont
  perdues. Persister les inventaires de coffres (clé LevelDB ou via les block entities).
- [ ] **Spawner générique** : mapping `EntityIdentifier` → `MobKind` (au lieu du blaze
  codé en dur) pour réutiliser les spawners avec d'autres mobs / structures.
- [ ] (Option) **Délai par spawner** : registre runtime du compte à rebours (aujourd'hui
  approximé par proba/tick) pour coller exactement à `MinSpawnDelay`/`MaxSpawnDelay`.

### C. Mobs
- [ ] **Vérifier en jeu** le spawn des mobs du Nether (piglin, zombified piglin, ghast,
  magma cube, blaze, hoglin, strider, enderman) et de l'End.

### D. End — fin de la dimension
- [ ] **End gateways** : après la mort du dragon, anneau de gateways (r ≈ 96) → TP vers
  les îles externes + retour (`end_gateway_return`, exit `[100,50,0]`).
- [ ] **End city + end ship** : structures des îles externes (butin, elytra, shulkers).
- [ ] **end_islands seed-exact Java** (LegacyRandom + SimplexNoise vanilla) si on veut la
  parité de graine exacte (actuel : forme correcte, pas bit-identique).

### E. Polish génération (optionnel)
- [ ] Surface rules détaillées 100 % data-driven si on veut s'éloigner des passes codées.
- [ ] Lanternes / chaînes (viennent avec les structures).

---
**Règle de travail rappelée** : pour tout format binaire / NBT / wire, **recouper PMMP ou
Nukkit avant d'implémenter** — ne jamais écrire de mémoire (cf. divergence `DisplayEntity*`
du MobSpawner attrapée en re-vérifiant).
