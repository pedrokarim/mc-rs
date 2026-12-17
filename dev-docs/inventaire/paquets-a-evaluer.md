# Paquets « à évaluer » : statuts proposés

Étape 3 du chantier « Paquets restants », relevé du 17 décembre 2026 sur BDS 1.26.70.3. L'inventaire
(`build_inventory.py`) classe « à évaluer » les 49 paquets que mc-rs n'utilise pas et qu'aucun relevé de BDS ne
contient. Pour chacun : ce qu'il est (schéma Mojang du tag `v1.26.70`), la preuve, et le statut proposé. Rien n'est
changé dans la règle de l'inventaire : Karim tranche, puis les statuts retenus vont dans `UNUSED_BY_BDS` ou dans le
code.

Preuves de la suite `paquets-a-evaluer` ([`banc-paquets-a-evaluer.md`](banc-paquets-a-evaluer.md)) : les paquets
du client y sont envoyés à BDS par une étape `send`, et les commandes vanilla qui pourraient produire un paquet
jamais vu y sont jouées. Les identifiants envoyés par BDS sont lus dans le relevé brut (`bds_s2c.bin`), fenêtre par
fenêtre, y compris ceux que gophertunnel ne décode pas.

## Mesurés par la suite

| Paquet | Ce qu'il est | Preuve | Statut proposé |
|---|---|---|---|
| SimpleEvent (64) | client : activer les commandes, débloquer un réglage de modèle de monde | `evenement-simple` : aucune réponse de BDS | vérifié (harnais réussi) |
| CommandBlockUpdate (78) | client : écran du bloc de commande | `bloc-de-commande` : BDS ne change pas le bloc, la tuile garde une commande vide (bot en survie) | vérifié ; à rejouer en créatif pour voir la commande écrite |
| AutomationClientConnect (95) | serveur : ouvrir une connexion WebSocket (`/wsserver`) | `wsserver` : BDS refuse la commande (`commands.generic.error.permissions`), comme mc-rs | fait, inutile sur un serveur dédié |
| SetDefaultGameType (105) | client : changer le mode de jeu par défaut | `mode-par-defaut` : BDS renvoie `SetDefaultGameType` puis `UpdatePlayerGameType` (mode 5, « par défaut ») au joueur ; mc-rs ne répond pas | absent, à coder |
| SetScoreboardIdentity (112) | serveur : enregistrer une identité du tableau des scores | `tableau-des-scores` : `/scoreboard players set` pour un joueur et un faux joueur, BDS n'envoie que `SetScore` | fait, pas envoyé dans ces cas |
| MapCreateLockedCopy (131) | client : copie verrouillée d'une carte | `copie-de-carte` : BDS déconnecte le bot, raison 56 (`KickedForExploit`) ; mc-rs ignore le paquet | absent : faut-il déconnecter comme BDS ? La table de cartographie passe par les demandes de pile (`cartes`, 6 sur 6) |
| StructureTemplateDataExportRequest (132) | client : demander un modèle de structure | `modele-de-structure` : après `/structure save`, BDS déconnecte le bot, raison 56 ; mc-rs ignore | même question que 131 |
| StructureTemplateDataExportResponse (133) | serveur : réponse à 132 | jamais envoyé, BDS déconnecte à la demande | fait, inutile hors éditeur |
| MultiplayerSettingsPacket (139) | client : réglages multijoueur de l'hôte | `reglages-multijoueur` : aucune réponse de BDS | vérifié (harnais réussi) |
| PacketViolationWarning (156) | client : paquet reçu mal formé | `alerte-de-paquet` : aucune réponse de BDS | vérifié ; mc-rs gagnerait à l'écrire dans son journal |
| TickingAreasLoadStatus (179) | serveur : attente du préchargement des zones | `zone-de-tick` : `/tickingarea add … true` répond seulement par `CommandOutput` | fait, pas envoyé dans ce cas |
| CameraAimAssistActorPriority (339) | serveur : priorités de l'assistance de visée | `assistance-de-visee` : BDS refuse `/aimassist` (`commands.aimassist.unsupportedCameraType`), mc-rs l'accepte et envoie `CameraAimAssist` | écart à corriger dans `/aimassist`, paquet à revoir ensuite |
| ClientCameraAimAssist (321) | client : assistance de visée activée chez lui | `visee-du-client` : aucune réponse | vérifié (harnais réussi) |
| UpdateClientOptions (323) | client : options du joueur (graphismes, filtres) | `options-du-client` : aucune réponse | vérifié (harnais réussi) |
| ClientboundPlayAudioContent (359) | serveur : contenu audio signé | `musique` : `/music play` ne produit que `LevelEventGeneric` | fait, pas envoyé par `/music` |
| ClientboundOnlineMusicPlaybackResponse (363) | serveur : lecture de musique en ligne | même relevé | fait, pas envoyé par `/music` |
| ClientboundMusicPlaybackFailure (365) | serveur : disques qui n'ont pas pu jouer | même relevé ; les disques passent par `juke-box` (26 sur 26) | fait, pas envoyé |

`dialogue` montre que `/dialogue open` produit `NpcDialogue` chez les deux serveurs. `NPCRequest` (98) est la
réponse du client à cet écran : le bot ne l'envoie pas, il reste à évaluer avec une étape `send`.

## Mouvement et chunks : chantier à part

Cadrage dans [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

| Paquet | Ce qu'il est | Statut proposé |
|---|---|---|
| ServerPlayerPostMovePosition (16) | serveur : position du joueur à la fin du mouvement | absent, avec la simulation du mouvement |
| MotionPredictionHints (157) | serveur : élan d'une entité avec l'état « au sol » | absent, idem |
| MovementEffect (318) | serveur : effets de mouvement (planeur, monture) | absent, idem |
| ClientMovementPredictionSyncPacket (322) | client : état de prédiction du joueur | absent, idem ; le bot ne l'envoie pas |
| SubChunkRequestPacket (175) | client : demande de sous-chunks | absent, chargement à la demande (BDS en reçoit 15 210 dans les relevés) |
| ClientCacheBlobStatusPacket (135) | client : blobs que le client a déjà | fait, cache de blobs coupé comme BDS au banc |
| ClientCacheMissResponsePacket (136) | serveur : blobs manquants | fait, idem |

## Hors du jeu vanilla sur un serveur dédié

Paquets de l'API de scripts, de l'éditeur, des tests, du marché ou des fonctions de la plateforme Xbox, qu'un
monde vanilla sans pack de comportements ne fait pas partir. Statut proposé : « fait, inutile en jeu vanilla »,
comme les entrées actuelles de `UNUSED_BY_BDS`, sauf avis contraire de Karim.

| Paquet | Ce qu'il est |
|---|---|
| KeepAlive (0) | réservé, jamais envoyé |
| AddBehaviorTree (89) | ancien arbre de comportement, sans usage |
| SubclientLogin (94) | écran partagé des consoles |
| ShowProfile (104) | ouvrir le profil Xbox d'un joueur (plugins) |
| Ping (115) | mesure réseau de l'éditeur |
| ScriptCustomEvent (117) | ancien événement de scripts |
| ScriptMessagePacket (177) | message de l'API de scripts |
| DimensionDataPacket (180) | dimensions définies par données (expérimental) |
| ChangeMobProperty (182) | propriété d'entité changée par l'éditeur |
| ToastRequest (186) | notification de l'API de scripts |
| ServerStats (192) | statistiques de performance du serveur |
| GameTestRequestPacket (194) | lancer un GameTest |
| GameTestResultsPacket (195) | résultat d'un GameTest |
| RefreshEntitlementsPacket (305) | droits du marché |
| ClientboundCloseScreen (310) | fermer un écran de l'API de scripts |
| PlayerUpdateEntityOverridesPacket (325) | surcharges d'entité de l'API de scripts |
| SendPartyDestinationCookie (349) | groupes Xbox |
| PartyDestinationCookieResponse (350) | groupes Xbox |
| ClientboundMatchmakingState (353) | recherche de partie |
| VirtualContainerOpen (366) | conteneur virtuel de l'API de scripts |

## À relever encore

- FeatureRegistryPacket (191) : décorations envoyées quand le client génère les chunks. Le banc coupe cette
  génération (`client-side-chunk-generation-enabled=false`), alors qu'elle est active par défaut : un relevé avec
  le réglage par défaut dira si BDS l'envoie.
- AwardAchievementPacket (309) : succès Xbox. BDS les coupe quand les commandes sont permises, comme au banc ; à
  relever avec les commandes interdites.
- PlayerSkin (93) : changement de skin en jeu, relayé aux autres joueurs. À mesurer avec deux bots et une étape
  `send`.
- StructureBlockUpdate (90) : écran du bloc de structure, même méthode que `bloc-de-commande`, en créatif.
- NPCRequest (98) : réponse à l'écran de `/dialogue`.
