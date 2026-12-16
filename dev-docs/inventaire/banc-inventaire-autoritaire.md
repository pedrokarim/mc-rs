# Suites du chantier « Inventaire autoritaire comme BDS » au banc de parité : résultats

Rapport des suites `demandes-de-pile`, `inventaire`, `postes` et `cartes`, lancées ensemble par
`bds-capture parity -only demandes-de-pile,inventaire,postes,cartes -report dev-docs/inventaire/banc-inventaire-autoritaire.md`.
Les suites `connexion` et `paquets-du-client` sont dans [`banc-paquets-connexion.md`](banc-paquets-connexion.md),
`objets` dans [`banc-objets.md`](banc-objets.md). Méthode et écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Inventaire tenu par le serveur ».

Non-régression, rejouée le 16 décembre 2026 avec ce chantier : `objets`, `etageres`, `alambic`, `objets-au-sol`,
`commandes`, `echanges` et les onze suites `survie-*`. Aucune n'a d'échec nouveau. Changent : `objets` (234 puis
239 harnais réussis sur 335 : `ramassage-04`, `ramassage-13`, `equipement-de-monture-yellow_harness`,
`arme-crossbow`, `arme-trident`), `survie-nether/retour`, `survie-redstone/plaque-bois` et
`survie-cultures/citrouille-pasteque`, qui passent.

Relevés de BDS à refaire. `survie-cultures/canne-cactus` a échoué une fois (un cactus chez BDS, trois chez mc-rs) :
la pousse aléatoire de la canne et du cactus pendant le harnais n'empêche pas la fusion des objets, et le harnais
passe à la passe suivante. Un relevé de `survie-outils` gardé n'avait que deux fers bruts sur trois dans
`minerais`, puis neuf lingots, ce qui faisait échouer `minerais`, `four` et `pioche-en-fer` ; rejouée avec
`-refresh-bds`, la suite passe 10 sur 10. Dans `cartes`, une mise à jour de la carte du harnais précédent, encore
dans l'inventaire, tombait parfois au début de la fenêtre, chez BDS ou chez mc-rs, et faisait échouer `copie` ou
`agrandissement` : le `/clear` de chaque harnais de la suite passe dans sa mise en place, suivi d'une seconde
d'attente.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**41 harnais, 40 réussis, 1 échoués.**

### Suite `postes`

Postes de travail et conteneurs ouverts par le joueur en survie, sur une plateforme de pierre en y = 199 posée avant la téléportation (BDS fait tomber le joueur, mc-rs non). Le bâton de la case 8 reste en main pour tous les clics : BDS refuse un clic dont l'objet tenu ne correspond pas à celui qu'il connaît, et aucune demande de pile ne touche cette case. Fichier : `harnesses/08-postes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `coffre-ouvre` | postes | réussi |  |
| `coffre-depose` | postes | réussi |  |
| `coffre-ferme` | postes | réussi |  |
| `crafteur-ouvre` | postes | réussi |  |
| `crafteur-case` | postes | réussi |  |
| `crafteur-ferme` | postes | réussi |  |
| `enclume-renomme` | postes | réussi |  |
| `enchantement` | postes | réussi |  |
| `meule` | postes | **échoué** | Banc : BDS refuse toutes les formes de demande essayées (statut 9, InvalidCraftResult) : identifiant 0 ou celui de la recette multiple de réparation, coût 0 à 60, avec ou sans CraftResultsDeprecated, Take ou Place, épée ou pioche enchantée par /enchant. La demande du vrai client reste à relever. ItemStackResponse : [1].Responses[0].ContainerInfo : 0 élément(s) chez BDS, 2 chez mc-rs (5 écarts) |
| `tailleur` | postes | réussi |  |
| `metier` | postes | réussi |  |
| `forge` | postes | réussi |  |
| `four` | postes | réussi |  |
| `balise` | postes | réussi |  |
| `tonneau-ouvre` | postes | réussi |  |
| `tonneau-ferme` | postes | réussi |  |
| `ender-ouvre` | postes | réussi |  |
| `ender-ferme` | postes | réussi |  |
| `shulker-ouvre` | postes | réussi |  |
| `shulker-ferme` | postes | réussi |  |

### Suite `inventaire`

Gestes dans l'inventaire et artisanat dans la grille 2 × 2, par demandes de pile (ItemStackRequest) comme le client. Fichier : `harnesses/09-inventaire.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `ouvrir-inventaire` | objets | réussi |  |
| `deplacer-pile` | objets | réussi |  |
| `partager-pile` | objets | réussi |  |
| `planches` | artisanat | réussi |  |
| `fermer-inventaire` | objets | réussi |  |

### Suite `cartes`

Cartes en survie sur une plateforme de pierre en y = 199 : carte vide utilisée, carte donnée par /give, image demandée par le client (MapInfoRequest), copie, agrandissement et verrou à la table de cartographie, carte posée dans un cadre. Les pixels dessinés ne sont pas comparés (le terrain des deux mondes diffère, et BDS envoie des rectangles partiels) : seulement la présence d'une image, les marqueurs, les objets suivis, l'échelle, l'origine, le verrou et les identifiants des échelles englobantes. La table de cartographie reçoit des CraftRecipeOptional, comme le client : BDS se fige parfois sur un CraftRecipe pour ses recettes multiples. Fichier : `harnesses/78-cartes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `carte-vide` | cartes | réussi |  |
| `give-remplie` | cartes | réussi |  |
| `copie` | cartes | réussi |  |
| `agrandissement` | cartes | réussi |  |
| `verrou` | cartes | réussi |  |
| `cadre` | cartes | réussi |  |

### Suite `demandes-de-pile`

Demandes de pile (ItemStackRequest) courantes et refusées, comme le client les envoie : réponses du serveur (ItemStackResponse), cases renvoyées et inventaire. Fichier : `harnesses/87-demandes-de-pile.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `echanger` | objets | réussi |  |
| `partager-puis-fusionner` | objets | réussi |  |
| `curseur` | objets | réussi |  |
| `lacher` | objets | réussi |  |
| `refus-identifiant` | objets | réussi |  |
| `refus-quantite` | objets | réussi |  |
| `detruire-survie` | objets | réussi |  |
| `coffre` | postes | réussi |  |
| `creatif-prendre` | objets | réussi |  |
| `detruire-creatif` | objets | réussi |  |

### Détail des écarts

#### `postes/meule`

La pioche enchantée passe à la meule : enchantements retirés et orbes d'expérience.

Écart connu : Banc : BDS refuse toutes les formes de demande essayées (statut 9, InvalidCraftResult) : identifiant 0 ou celui de la recette multiple de réparation, coût 0 à 60, avec ou sans CraftResultsDeprecated, Take ou Place, épée ou pioche enchantée par /enchant. La demande du vrai client reste à relever.

```text
ItemStackResponse : [1].Responses[0].ContainerInfo : 0 élément(s) chez BDS, 2 chez mc-rs
ItemStackResponse : [1].Responses[0].ContainerInfo[0] : seulement chez mc-rs : {"Container":{"ContainerID":50,"DynamicContainerID":{"set":false,"val":0}},"SlotInfo":[{"Count":0,"CustomName":"","DurabilityCorrection":0,"FilteredCustomName":{"set":false,"val":""},"HotbarSlot":16,"… (230 car.)
ItemStackResponse : [1].Responses[0].ContainerInfo[1] : seulement chez mc-rs : {"Container":{"ContainerID":28,"DynamicContainerID":{"set":false,"val":0}},"SlotInfo":[{"Count":1,"CustomName":"","DurabilityCorrection":0,"FilteredCustomName":{"set":false,"val":""},"HotbarSlot":2,"S… (235 car.)
ItemStackResponse : [1].Responses[0].Status : BDS = 9, mc-rs = 0
AddActor : [0] : BDS = "0 paquet(s)", mc-rs = "1 paquet(s)"
```

<!-- parity:fin -->
