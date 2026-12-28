# Suites `raids` du banc de parité : résultats

Rapport des suites `raids` (présage hors village, raid complet en normal, seuil du titre de la barre, défaite, marche des
pillards), `raids-facile` et `raids-difficile` (raid complet dans chaque difficulté), `raids-joueur` (Héros du village,
mort d'un joueur pendant un raid) et `raids-redemarrage` (portée de la barre, redémarrage pendant une vague), lancées par
`bds-capture parity -only`. Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Raids ».
`scripts/dev/inventory/build_inventory.py` lit ce tableau pour l'état de la mécanique.

Le 28 décembre 2026, les trois harnais de `raids-redemarrage` ont réussi sur mc-rs 0.143.1 et BDS 1.26.70.3.
Le banc a relancé les deux serveurs pendant la première vague. Les tests unitaires couvrent le cas où le chunk
revient sans le pillard ou le villageois attendu.

Le 22 décembre 2026 au soir, en trois passes. `raids-joueur/heros` a échoué à la première (effet Héros du village absent chez
mc-rs), puis réussi après correction, rejoué seul avec BDS. Les suites `raids`, `raids-redemarrage` et `raids-joueur/mort`
n’ont pas été rejouées dans cette passe après la correction qui garde avec le raid le joueur qui a frappé un pillard. `raids-joueur` est
passée encore une fois en entier à 22 h 34 (2 harnais sur 2), avant les dernières corrections de l'apparition naturelle
(annonce des mobs, piglin zombifié, disparition des groupes montés). La ligne de
`raids-difficile` date de 15 h le même jour, avant ces corrections : la suite n'a pas été rejouée, car elle passe par le même
code que `raids` et `raids-facile` et ses tables de vagues n'ont pas changé.

L'exécutable `bds-capture.exe` du 19 décembre a été gardé pour réutiliser les relevés de BDS. Il ne lit pas le champ
`functions` ajouté depuis aux suites de commandes : les suites jouées ont été copiées dans un dossier à part (`-harnesses`). Aucune
n'emploie ce champ.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**12 harnais, 12 réussis, 0 échoués.**

### Suite `raids-difficile`

Raid complet en difficulté difficile sur BDS 1.26.70.3 : les cinq vagues du normal, puis 5 pillards, 2 vindicateurs et un évocateur, puis 6 vindicateurs, une sorcière, 2 évocateurs et deux ravageurs montés par un pillard et par un évocateur. Fichier : `harnesses/88-raids-difficile.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `raid-difficile` | raids | réussi |  |

### Suite `raids-facile`

Raid complet en difficulté facile sur BDS 1.26.70.3 : trois vagues, les trois premières du normal, puis la victoire. Fichier : `harnesses/88-raids-facile.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `raid-facile` | raids | réussi |  |

### Suite `raids-joueur`

Joueur en survie dans un raid sur BDS 1.26.70.3, en facile (trois vagues) : effet Héros du village après une victoire où le joueur a tué un pillard par vague, statistique PlayerDied pendant un raid. Fichier : `harnesses/88-raids-joueur.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `heros` | raids | réussi |  |
| `mort` | raids | réussi |  |

### Suite `raids-redemarrage`

Portée de la barre d'un raid, puis raid et golem de village gardés par un redémarrage, sur BDS 1.26.70.3. Le dernier harnais laisse le raid en cours : ses clés se lisent dans la base du monde après la passe. Fichier : `harnesses/88-raids-redemarrage.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `golem-avant` | villages | réussi |  |
| `portee` | raids | réussi |  |
| `redemarrage` | raids | réussi |  |

### Suite `raids`

Raids sur un village d'un habitant (un lit, un villageois enfermé dans du verre) sur BDS 1.26.70.3, en difficulté normale : présage de raid gagné dans le village, déclenchement à sa fin, barre du raid, vagues (composition, statistiques, cor), victoire et fête des villageois, défaite et fête des pillards. Chaque harnais finit son raid (victoire, ou défaite en tuant le villageois) pour ne pas le laisser au suivant. Fichier : `harnesses/88-raids.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `hors-village` | raids | réussi |  |
| `raid-normal` | raids | réussi |  |
| `seuil` | raids | réussi |  |
| `defaite` | raids | réussi |  |
| `marche` | raids | réussi |  |

<!-- parity:fin -->
