# Pack de comportement genbench pour BDS

`/genbench` (ou `/mcrs:genbench`) sur BDS, pour filmer le même trajet que sur mc-rs : compte à rebours 3, 2,
1, GO, puis chrono, distance et vitesse dans la barre d'action, et un résumé dans le chat à la fin.

```
/genbench start [secondes]   départ dans 3 s ; sans durée, jusqu'à /genbench stop
/genbench stop               fin de la mesure (pendant le compte à rebours : annulation)
/genbench status             état de la mesure
```

Le pack ne compte pas les chunks. BDS ne donne aux scripts ni la génération ni la liste des chunks envoyés au
client, et `Dimension.isChunkLoaded` ne voit que les chunks simulés (`tick-distance`). Les chiffres de chunks
des deux serveurs viennent de `bds-capture genbench` ([`scripts/dev/bds_capture/README.md`](../../../scripts/dev/bds_capture/README.md)).

Installation sur un BDS 1.26.70 (script `@minecraft/server` 2.12.0, sans expérience à activer) :

1. Copier ce dossier dans `development_behavior_packs/mcrs_genbench/` du BDS.
2. Écrire dans `worlds/<monde>/world_behavior_packs.json` :
   `[{"pack_id": "7fc35580-4ffe-426d-b93e-3ae456748707", "version": [1, 0, 0]}]`
3. Relancer BDS (un `/reload` refuse les changements de paramètres d'une commande) : la ligne `Pack Stack`
   de la console doit citer `mc-rs genbench`. Avec `content-log-console-output-enabled=true`, chaque mesure
   écrit aussi une ligne `[genbench] {…}` dans la console.
