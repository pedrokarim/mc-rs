# Suite `villages-restes` du banc de parité : résultats

Rapport de la suite `villages-restes` (noyé de jour et de nuit devant un villageois au sec, prix d'un villageois
guéri, poursuite d'un villageois par un noyé et par un zombie), lancée seule par `bds-capture parity -only villages-restes`. Méthode et écarts commentés :
[`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](../19-MOB-SYSTEM-ETAT-DES-LIEUX.md), « Zombification et guérison des villageois ».

Le 22 décembre 2026, `noye-jour`, `noye-nuit`, `poursuite-noye` et `poursuite-zombie` ont été lancés ensemble. Les lignes de
`guerison-prix` et `guerison-heros` viennent de leurs passes du 18 décembre : ils durent plus de cinq minutes chacun, et le
code de la guérison et des prix n'a pas changé. Pour `guerison-heros`, le banc compare l'écran ; les prix des offres, lus dans
les deux captures, sont les mêmes (32 chairs putréfiées à 9, 22 verrues du Nether à 4).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 6 réussis, 0 échoués.**

### Suite `villages-restes`

Restes des villages sur BDS 1.26.70.3 : cibles du noyé selon l'heure, prix d'un villageois guéri. Monde plat en créatif. Fichier : `harnesses/88-villages-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `noye-jour` | villages | réussi |  |
| `noye-nuit` | villages | réussi |  |
| `guerison-prix` | villages | réussi |  |
| `guerison-heros` | villages | réussi |  |
| `poursuite-noye` | villages | réussi |  |
| `poursuite-zombie` | villages | réussi |  |

<!-- parity:fin -->
