# Suites du chantier « Wither, monstres, effets et enchantements » au banc de parité : résultats

Rapport des suites `wither`, `monstres`, `fleches-joueurs`, `effets` et `armes`, lancées ensemble par
`bds-capture parity -only wither,monstres,fleches-joueurs,effets,armes`. La suite `armes` y figure pour le harnais
`lance-ruee`, qui mesure la Ruée. Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md),
« Wither, monstres, effets et enchantements » et « Armes, bouclier et capteurs ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**50 harnais, 49 réussis, 1 échoués.**

### Suite `armes`

Arbalète, trident et lance mesurés contre BDS : charge et tir de l'arbalète (flèche, fusée, Tir multiple, Perforation, Charge rapide), trident lancé et rappelé (Loyauté, Empalement, Impulsion, Canalisation), coups de lance. Plateforme de pierre bordée de verre, de nuit, butin coupé ; les zombies visés sont figés par Lenteur 255. Fichier : `harnesses/79-armes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `arbalete-charge` | combat | réussi |  |
| `arbalete-relachee-tot` | combat | **échoué** | LevelSoundEvent : 1 valeur(s) chez BDS, 2 chez mc-rs (2 écarts) |
| `arbalete-charge-rapide` | combat | réussi |  |
| `arbalete-charge-rapide-1` | combat | réussi |  |
| `arbalete-tir-multiple` | combat | réussi |  |
| `arbalete-perforation` | combat | réussi |  |
| `arbalete-fusee` | combat | réussi |  |
| `trident-lancer` | combat | réussi |  |
| `trident-loyaute` | combat | réussi |  |
| `trident-empalement` | combat | réussi |  |
| `trident-impulsion` | combat | réussi |  |
| `trident-canalisation` | combat | réussi |  |
| `lance-coup` | combat | réussi |  |
| `lance-ruee` | combat | réussi |  |
| `lance-charge` | combat | réussi |  |

### Suite `effets`

Enchantements de mouvement (Agilité aquatique, Vitesse des âmes, Furtivité rapide) et effets sans code serveur (Souffle du nautile, Mauvais présage) mesurés contre BDS : ce que le serveur envoie au joueur. Plateforme de pierre de jour, joueur en survie, armure enchantée par /enchant puis enfilée d'un clic. Fichier : `harnesses/86-effets.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `agilite-aquatique` | enchantements | réussi |  |
| `vitesse-des-ames` | enchantements | réussi |  |
| `furtivite-rapide` | enchantements | réussi |  |
| `souffle-du-nautile` | effets | réussi |  |
| `sans-souffle` | effets | réussi |  |
| `mauvais-presage-epreuve` | effets | réussi |  |
| `mauvais-presage-seul` | effets | réussi |  |

### Suite `fleches-joueurs`

Dégâts d'une flèche d'arc entre joueurs mesurés contre BDS, à trois tensions, trois tirs chacune : le second joueur tire sur le joueur debout, sans armure ni bouclier. Même plateforme que la suite bouclier ; régénération naturelle coupée pour lire les dégâts dans la santé. Fichier : `harnesses/86-fleches-joueurs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `tension-demi-1` | combat | réussi |  |
| `tension-demi-2` | combat | réussi |  |
| `tension-demi-3` | combat | réussi |  |
| `tension-pleine-1` | combat | réussi |  |
| `tension-pleine-2` | combat | réussi |  |
| `tension-pleine-3` | combat | réussi |  |
| `tension-longue-1` | combat | réussi |  |
| `tension-longue-2` | combat | réussi |  |
| `tension-longue-3` | combat | réussi |  |

### Suite `monstres`

Combat des monstres mesuré contre BDS : mèche du creeper, potions de la sorcière, tirs du pillard, coups de l'araignée, sorts de l'évocateur, coups du vex. Même plateforme et même équipement que survie-combat (armure et épée de fer), de nuit, butin coupé ; chaque mob est tué à la fin du harnais. Fichier : `harnesses/86-monstres.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `creeper-meche` | combat | réussi |  |
| `sorciere` | combat | réussi |  |
| `pillard` | combat | réussi |  |
| `araignee` | combat | réussi |  |
| `evocateur` | combat | réussi |  |
| `vex` | combat | réussi |  |
| `cavalier` | combat | réussi |  |
| `lama` | mobs | réussi |  |

### Suite `wither`

Wither mesuré contre BDS : construction par le joueur (sable des âmes et crânes), invocation, explosion de fin de charge, barre de boss, phase blindée sous la moitié de sa vie, mort et étoile du Nether. Arène de pierre refaite avant chaque harnais (l'explosion la creuse), joueur en créatif à 35 blocs. Fichier : `harnesses/86-wither.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `construction` | mobs | réussi |  |
| `construction-est` | mobs | réussi |  |
| `construction-ouest` | mobs | réussi |  |
| `construction-coin` | mobs | réussi |  |
| `construction-setblock` | mobs | réussi |  |
| `invocation` | mobs | réussi |  |
| `charge-invulnerable` | mobs | réussi |  |
| `mi-vie` | mobs | réussi |  |
| `mort` | mobs | réussi |  |
| `attaque` | mobs | réussi |  |
| `insensible` | mobs | réussi |  |

### Détail des écarts

#### `armes/arbalete-relachee-tot`

Arbalète relâchée après 0,5 s, avant la fin de la charge, puis un clic de 0,1 s : rien n'est chargé, la flèche reste dans l'inventaire. Les sons sont comparés sans leur nombre : BDS joue le son de début 1 à 3 ticks après le début de l'usage, et le clic court tombe avant ou après.

```text
LevelSoundEvent : 1 valeur(s) chez BDS, 2 chez mc-rs
LevelSoundEvent : seulement chez mc-rs : {"SoundType":"crossbow.loading.middle"}
```

<!-- parity:fin -->
