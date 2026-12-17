# Paquets « à évaluer » au banc de parité : relevé

Étape 3 du chantier « Paquets restants ». La suite `paquets-a-evaluer` (`89-paquets-a-evaluer.json`) fait passer
à BDS 1.26.70.3 les commandes vanilla qui pourraient envoyer un paquet jamais vu dans les relevés, et lui envoie les
paquets du client que le banc ne jouait pas. Lancée par
`bds-capture parity -only paquets-a-evaluer -report dev-docs/inventaire/banc-paquets-a-evaluer.md`. Les statuts
proposés pour l'inventaire sont dans [`paquets-a-evaluer.md`](paquets-a-evaluer.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**16 harnais, 12 réussis, 4 échoués.**

### Suite `paquets-a-evaluer`

Paquets que l'inventaire classe « à évaluer » (jamais vus dans les relevés de BDS) : commandes vanilla qui pourraient les provoquer, et paquets du client envoyés à BDS pour voir ce qu'il répond. Suite de relevé de l'étape 3 du chantier « Paquets restants ». Fichier : `harnesses/89-paquets-a-evaluer.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `wsserver` | réseau | réussi |  |
| `tableau-des-scores` | réseau | réussi |  |
| `zone-de-tick` | réseau | réussi |  |
| `presages` | réseau | réussi |  |
| `dialogue` | réseau | réussi |  |
| `assistance-de-visee` | réseau | **échoué** | paquets reçus : en trop chez mc-rs : CameraAimAssist (après (début)) |
| `musique` | réseau | réussi |  |
| `bloc-de-commande` | réseau | réussi |  |
| `modele-de-structure` | réseau | **échoué** | bot déconnecté de BDS |
| `mode-par-defaut` | réseau | **échoué** | paquets reçus : absent de mc-rs : SetDefaultGameType (après (début)) (2 écarts) |
| `options-du-client` | réseau | réussi |  |
| `visee-du-client` | réseau | réussi |  |
| `reglages-multijoueur` | réseau | réussi |  |
| `evenement-simple` | réseau | réussi |  |
| `copie-de-carte` | réseau | **échoué** | bot déconnecté de BDS (2 écarts) |
| `alerte-de-paquet` | réseau | réussi |  |

### Détail des écarts

#### `paquets-a-evaluer/assistance-de-visee`

Assistance de visée activée par /aimassist (CameraAimAssist, CameraAimAssistActorPriority ?).

```text
paquets reçus : en trop chez mc-rs : CameraAimAssist (après (début))
```

#### `paquets-a-evaluer/modele-de-structure`

Structure enregistrée par /structure, puis son aperçu demandé comme le fait l'écran du bloc de structure (StructureTemplateDataRequest).

```text
bot déconnecté de BDS
```

#### `paquets-a-evaluer/mode-par-defaut`

Mode de jeu par défaut changé depuis l'écran des réglages (SetDefaultGameType).

```text
paquets reçus : absent de mc-rs : SetDefaultGameType (après (début))
paquets reçus : absent de mc-rs : UpdatePlayerGameType (après SetDefaultGameType)
```

#### `paquets-a-evaluer/copie-de-carte`

Copie verrouillée d'une carte demandée par l'ancien paquet du client (MapCreateLockedCopy).

```text
bot déconnecté de BDS
paquets reçus : absent de mc-rs : Disconnect (après (début))
```

<!-- parity:fin -->
