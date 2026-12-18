# Suite « perroquet-suivi » au banc de parité : résultats

Rapport de la suite `perroquet-suivi` (`harnesses/90-perroquet-suivi.json`), lancée seule par
`bds-capture parity -only perroquet-suivi`. Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md),
« Perroquet ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 5 réussis, 1 échoués.**

### Suite `perroquet-suivi`

Perroquet apprivoisé qui suit son propriétaire téléporté loin de lui (follow_owner, navigation.fly), puis monte sur son épaule. Fichier : `harnesses/90-perroquet-suivi.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `est-8` |  | réussi |  |
| `est-12` |  | **échoué** | BDS n’a pas posé le perroquet sur l’épaule en 30 s dans trois relevés sur cinq (18 décembre) : ses vols de `follow_owner` s’arrêtent vers 6 blocs du joueur et reprennent aussitôt, quand mc-rs s’arrête sous 5 blocs en un seul vol (15 à 22 s), voir 19-MOB-SYSTEM-ETAT-DES-LIEUX.md, « Perroquet, vex et allay ». montée sur l’épaule : BDS aucun lien en 29 s ; mc-rs premier lien à 15.71 s |
| `nord-8` |  | réussi |  |
| `ouest-10` |  | réussi |  |
| `sud-6` |  | réussi |  |
| `est-20` |  | réussi |  |

### Détail des écarts

#### `perroquet-suivi/est-12`

Joueur téléporté à 13 blocs à l’est.

Écart connu : BDS n’a pas posé le perroquet sur l’épaule en 30 s dans trois relevés sur cinq (18 décembre) : ses vols de `follow_owner` s’arrêtent vers 6 blocs du joueur et reprennent aussitôt, quand mc-rs s’arrête sous 5 blocs en un seul vol (15 à 22 s), voir 19-MOB-SYSTEM-ETAT-DES-LIEUX.md, « Perroquet, vex et allay ».

```text
montée sur l’épaule : BDS aucun lien en 29 s ; mc-rs premier lien à 15.71 s
```

<!-- parity:fin -->
