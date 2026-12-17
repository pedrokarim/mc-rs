# Suite `biomes` du banc de parité : résultats

Rapport de la suite `biomes` (biomes générés, `/locate biome` et biomes autour du point trouvé), écrite par
`scripts/dev/biome_suite.py` et lancée seule (`bds-capture parity -only biomes`). Les réponses de BDS sont relevées
dans `biomes-bds.json`, que `scripts/dev/inventory/build_inventory.py` lit avec ce tableau pour l'état des biomes de
l'inventaire. Méthode : [`14-WORLD-GENERATION.md`](../14-WORLD-GENERATION.md), « Parité avec BDS ».

Le 17 décembre 2026, la suite a tourné en deux passes (les 90 harnais `locate-*`, puis les 57 `colonne-*`, chacune
sous 10 minutes), fusionnées ici dans l'ordre de la suite.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**147 harnais, 141 réussis, 6 échoués.**

### Suite `biomes`

Biomes demandés par /locate biome depuis (0, 120, 0), graine 4817747595384169343 (relevé des biomes, doc 14) : présence du biome et clé du message ; Nether et End par /execute in. Les coordonnées ne sont pas comparées (BDS et mc-rs ne cherchent pas de la même façon) : les harnais colonne-* comparent les biomes autour du point que BDS trouve. Écrite par scripts/dev/biome_suite.py. Fichier : `harnesses/91-biomes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `locate-bamboo_jungle` | biomes | réussi |  |
| `locate-bamboo_jungle_hills` | biomes | réussi |  |
| `locate-basalt_deltas` | biomes | réussi |  |
| `locate-beach` | biomes | réussi |  |
| `locate-birch_forest` | biomes | réussi |  |
| `locate-birch_forest_hills` | biomes | réussi |  |
| `locate-birch_forest_hills_mutated` | biomes | réussi |  |
| `locate-birch_forest_mutated` | biomes | réussi |  |
| `locate-cherry_grove` | biomes | réussi |  |
| `locate-cold_beach` | biomes | réussi |  |
| `locate-cold_ocean` | biomes | réussi |  |
| `locate-cold_taiga` | biomes | réussi |  |
| `locate-cold_taiga_hills` | biomes | réussi |  |
| `locate-cold_taiga_mutated` | biomes | réussi |  |
| `locate-crimson_forest` | biomes | réussi |  |
| `locate-dappled_forest` | biomes | réussi |  |
| `locate-deep_cold_ocean` | biomes | réussi |  |
| `locate-deep_dark` | biomes | réussi |  |
| `locate-deep_frozen_ocean` | biomes | réussi |  |
| `locate-deep_lukewarm_ocean` | biomes | réussi |  |
| `locate-deep_ocean` | biomes | réussi |  |
| `locate-deep_warm_ocean` | biomes | réussi |  |
| `locate-desert` | biomes | réussi |  |
| `locate-desert_hills` | biomes | réussi |  |
| `locate-desert_mutated` | biomes | réussi |  |
| `locate-dripstone_caves` | biomes | réussi |  |
| `locate-extreme_hills` | biomes | réussi |  |
| `locate-extreme_hills_edge` | biomes | réussi |  |
| `locate-extreme_hills_mutated` | biomes | réussi |  |
| `locate-extreme_hills_plus_trees` | biomes | réussi |  |
| `locate-extreme_hills_plus_trees_mutated` | biomes | réussi |  |
| `locate-flower_forest` | biomes | réussi |  |
| `locate-forest` | biomes | réussi |  |
| `locate-forest_hills` | biomes | réussi |  |
| `locate-frozen_ocean` | biomes | réussi |  |
| `locate-frozen_peaks` | biomes | réussi |  |
| `locate-frozen_river` | biomes | réussi |  |
| `locate-grove` | biomes | réussi |  |
| `locate-hell` | biomes | réussi |  |
| `locate-ice_caves` | biomes | réussi |  |
| `locate-ice_mountains` | biomes | réussi |  |
| `locate-ice_plains` | biomes | réussi |  |
| `locate-ice_plains_spikes` | biomes | réussi |  |
| `locate-jagged_peaks` | biomes | réussi |  |
| `locate-jungle` | biomes | réussi |  |
| `locate-jungle_edge` | biomes | réussi |  |
| `locate-jungle_edge_mutated` | biomes | réussi |  |
| `locate-jungle_hills` | biomes | réussi |  |
| `locate-jungle_mutated` | biomes | réussi |  |
| `locate-legacy_frozen_ocean` | biomes | réussi |  |
| `locate-lukewarm_ocean` | biomes | réussi |  |
| `locate-lush_caves` | biomes | réussi |  |
| `locate-mangrove_swamp` | biomes | réussi |  |
| `locate-meadow` | biomes | réussi |  |
| `locate-mega_taiga` | biomes | réussi |  |
| `locate-mega_taiga_hills` | biomes | réussi |  |
| `locate-mesa` | biomes | réussi |  |
| `locate-mesa_bryce` | biomes | réussi |  |
| `locate-mesa_plateau` | biomes | réussi |  |
| `locate-mesa_plateau_mutated` | biomes | réussi |  |
| `locate-mesa_plateau_stone` | biomes | réussi |  |
| `locate-mesa_plateau_stone_mutated` | biomes | réussi |  |
| `locate-mushroom_island` | biomes | réussi |  |
| `locate-mushroom_island_shore` | biomes | réussi |  |
| `locate-ocean` | biomes | réussi |  |
| `locate-pale_garden` | biomes | réussi |  |
| `locate-plains` | biomes | réussi |  |
| `locate-redwood_taiga_hills_mutated` | biomes | réussi |  |
| `locate-redwood_taiga_mutated` | biomes | réussi |  |
| `locate-river` | biomes | réussi |  |
| `locate-roofed_forest` | biomes | réussi |  |
| `locate-roofed_forest_mutated` | biomes | réussi |  |
| `locate-savanna` | biomes | réussi |  |
| `locate-savanna_mutated` | biomes | réussi |  |
| `locate-savanna_plateau` | biomes | réussi |  |
| `locate-savanna_plateau_mutated` | biomes | réussi |  |
| `locate-snowy_slopes` | biomes | réussi |  |
| `locate-soulsand_valley` | biomes | réussi |  |
| `locate-stone_beach` | biomes | réussi |  |
| `locate-stony_peaks` | biomes | réussi |  |
| `locate-sulfur_caves` | biomes | réussi |  |
| `locate-sunflower_plains` | biomes | réussi |  |
| `locate-swampland` | biomes | réussi |  |
| `locate-swampland_mutated` | biomes | réussi |  |
| `locate-taiga` | biomes | réussi |  |
| `locate-taiga_hills` | biomes | réussi |  |
| `locate-taiga_mutated` | biomes | réussi |  |
| `locate-the_end` | biomes | réussi |  |
| `locate-warm_ocean` | biomes | réussi |  |
| `locate-warped_forest` | biomes | réussi |  |
| `colonne-bamboo_jungle` | biomes | réussi |  |
| `colonne-beach` | biomes | réussi |  |
| `colonne-birch_forest` | biomes | réussi |  |
| `colonne-birch_forest_mutated` | biomes | réussi |  |
| `colonne-cherry_grove` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [-552 106 536] → [-536 106 552] : [0] : BDS = "-552 106 536 192", mc-rs = "-552 106 536 36" |
| `colonne-cold_beach` | biomes | réussi |  |
| `colonne-cold_ocean` | biomes | réussi |  |
| `colonne-cold_taiga` | biomes | réussi |  |
| `colonne-dappled_forest` | biomes | réussi |  |
| `colonne-deep_cold_ocean` | biomes | réussi |  |
| `colonne-deep_dark` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [-1752 -59 728] → [-1736 -59 744] : [4] : BDS = "-1744 -59 736 190", mc-rs = "-1744 -59 736 186" |
| `colonne-deep_frozen_ocean` | biomes | réussi |  |
| `colonne-deep_lukewarm_ocean` | biomes | réussi |  |
| `colonne-deep_ocean` | biomes | réussi |  |
| `colonne-desert` | biomes | réussi |  |
| `colonne-dripstone_caves` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [-248 -11 -120] → [-232 -11 -104] : [3] : BDS = "-240 -11 -120 7", mc-rs = "-240 -11 -120 188" |
| `colonne-extreme_hills` | biomes | réussi |  |
| `colonne-extreme_hills_mutated` | biomes | réussi |  |
| `colonne-extreme_hills_plus_trees` | biomes | réussi |  |
| `colonne-flower_forest` | biomes | réussi |  |
| `colonne-forest` | biomes | réussi |  |
| `colonne-frozen_ocean` | biomes | réussi |  |
| `colonne-frozen_peaks` | biomes | réussi |  |
| `colonne-frozen_river` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [152 63 2008] → [168 63 2024] : [4] : BDS = "160 63 2016 11", mc-rs = "160 63 2016 7" |
| `colonne-grove` | biomes | réussi |  |
| `colonne-ice_caves` | biomes | réussi |  |
| `colonne-ice_plains` | biomes | réussi |  |
| `colonne-ice_plains_spikes` | biomes | réussi |  |
| `colonne-jagged_peaks` | biomes | réussi |  |
| `colonne-jungle` | biomes | réussi |  |
| `colonne-jungle_edge` | biomes | réussi |  |
| `colonne-lukewarm_ocean` | biomes | réussi |  |
| `colonne-lush_caves` | biomes | réussi |  |
| `colonne-mangrove_swamp` | biomes | réussi |  |
| `colonne-meadow` | biomes | réussi |  |
| `colonne-mega_taiga` | biomes | réussi |  |
| `colonne-mesa` | biomes | réussi |  |
| `colonne-mesa_bryce` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [-232 67 -2472] → [-216 67 -2456] : [8] : BDS = "-216 67 -2456 2", mc-rs = "-216 67 -2456 165" |
| `colonne-mesa_plateau_stone` | biomes | réussi |  |
| `colonne-mushroom_island` | biomes | réussi |  |
| `colonne-ocean` | biomes | réussi |  |
| `colonne-pale_garden` | biomes | réussi |  |
| `colonne-plains` | biomes | réussi |  |
| `colonne-redwood_taiga_mutated` | biomes | réussi |  |
| `colonne-river` | biomes | réussi |  |
| `colonne-roofed_forest` | biomes | réussi |  |
| `colonne-savanna` | biomes | réussi |  |
| `colonne-savanna_mutated` | biomes | réussi |  |
| `colonne-savanna_plateau` | biomes | réussi |  |
| `colonne-snowy_slopes` | biomes | réussi |  |
| `colonne-stone_beach` | biomes | réussi |  |
| `colonne-stony_peaks` | biomes | réussi |  |
| `colonne-sulfur_caves` | biomes | réussi |  |
| `colonne-sunflower_plains` | biomes | réussi |  |
| `colonne-swampland` | biomes | réussi |  |
| `colonne-taiga` | biomes | réussi |  |
| `colonne-warm_ocean` | biomes | **échoué** | Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14. biomes [-104 63 -1128] → [-88 63 -1112] : [5] : BDS = "-96 63 -1112 42", mc-rs = "-96 63 -1112 40" (2 écarts) |

### Détail des écarts

#### `biomes/colonne-cherry_grove`

Biomes autour du point où BDS trouve minecraft:cherry_grove (-544, 106, 544).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [-552 106 536] → [-536 106 552] : [0] : BDS = "-552 106 536 192", mc-rs = "-552 106 536 36"
```

#### `biomes/colonne-deep_dark`

Biomes autour du point où BDS trouve minecraft:deep_dark (-1744, -59, 736).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [-1752 -59 728] → [-1736 -59 744] : [4] : BDS = "-1744 -59 736 190", mc-rs = "-1744 -59 736 186"
```

#### `biomes/colonne-dripstone_caves`

Biomes autour du point où BDS trouve minecraft:dripstone_caves (-240, -11, -112).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [-248 -11 -120] → [-232 -11 -104] : [3] : BDS = "-240 -11 -120 7", mc-rs = "-240 -11 -120 188"
```

#### `biomes/colonne-frozen_river`

Biomes autour du point où BDS trouve minecraft:frozen_river (160, 63, 2016).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [152 63 2008] → [168 63 2024] : [4] : BDS = "160 63 2016 11", mc-rs = "160 63 2016 7"
```

#### `biomes/colonne-mesa_bryce`

Biomes autour du point où BDS trouve minecraft:mesa_bryce (-224, 67, -2464).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [-232 67 -2472] → [-216 67 -2456] : [8] : BDS = "-216 67 -2456 2", mc-rs = "-216 67 -2456 165"
```

#### `biomes/colonne-warm_ocean`

Biomes autour du point où BDS trouve minecraft:warm_ocean (-96, 63, -1120).

Écart connu : Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, comme les 3 % de frontières de la doc 14.

```text
biomes [-104 63 -1128] → [-88 63 -1112] : [5] : BDS = "-96 63 -1112 42", mc-rs = "-96 63 -1112 40"
biomes [-104 63 -1128] → [-88 63 -1112] : [8] : BDS = "-88 63 -1112 43", mc-rs = "-88 63 -1112 40"
```

<!-- parity:fin -->
