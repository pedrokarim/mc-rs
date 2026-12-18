# Suite `reculs` du banc de parité : résultats

Rapport de la suite `reculs` (reculs du joueur et corrections de mouvement du serveur), lancée seule par
`bds-capture parity -only reculs -report dev-docs/inventaire/banc-reculs.md`. Relevé et méthode :
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**5 harnais, 5 réussis, 0 échoués.**

### Suite `reculs`

Reculs du joueur et corrections de BDS (CorrectPlayerMovePrediction) : le second joueur (« Survivant2 », hors ligne) frappe le premier à mains nues depuis deux blocs à l'est, sur une plateforme de pierre. Le bot ignore le recul (étape ignore_motion) : BDS le corrige avec la trajectoire qu'il simule, ce qui la relève. Un recul que le bot suit n'est corrigé que si son entrée croise le recul d'un tick, selon le réseau : aucun harnais ne le compare. mc-rs passe par RakNet, comme dans la suite survie-deux-joueurs. Fichier : `harnesses/97-reculs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `arrivee` | joueur | réussi |  |
| `coup-ignore` | joueur | réussi |  |
| `coup-ignore-diagonal` | joueur | réussi |  |
| `coup-ignore-recul-1` | joueur | réussi |  |
| `coup-ignore-recul-2` | joueur | réussi |  |

<!-- parity:fin -->
