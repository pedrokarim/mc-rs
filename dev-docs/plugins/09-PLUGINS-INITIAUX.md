# 09 – Premiers plugins officiels

mc-rs livrera une première série de plugins écrits par le projet, désactivés par défaut : l'administrateur
choisit ceux qu'il veut. Ils servent aussi de preuve que l'API suffit : un plugin officiel qui a besoin d'un
accès interne signale un trou dans l'API, à combler dans l'API et pas par un raccourci.

Idée de Karim, le 18/12/2026 : le premier de la série est un anti-cheat. Il reste à l'imaginer en détail ;
ce qui suit pose les questions et les briques déjà présentes.

## Anti-cheat

### Briques déjà dans mc-rs

- Mouvement simulé par le serveur (`[movement] simulate_players`, chantier mouvement,
  [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md)) : le serveur calcule où le joueur
  doit être et le corrige comme BDS. C'est la base contre la vitesse, le vol et le passage à travers les blocs.
- Cassage de blocs vérifié par le serveur (durée minimale, outil, portée ;
  [`36-CASSAGE-DE-BLOCS.md`](../36-CASSAGE-DE-BLOCS.md)) : une casse trop rapide est déjà refusée.
- Inventaire tenu par le serveur : une demande de pile invalide est déjà refusée.

### Familles de triche à couvrir

| Famille | Ce que le plugin regarde | Brique |
|---|---|---|
| Vitesse, vol, saut, absence de chute | écart entre la position du client et celle simulée, au fil des ticks | mouvement simulé |
| Portée et visée (« reach », « killaura ») | distance et angle de chaque coup, cadence des coups, cibles hors du champ de vision | événements de combat |
| Cadence (« autoclicker », « fastplace ») | nombre d'actions par seconde | événements, paquets |
| Casse (« nuker », « fastbreak ») | refus déjà faits par le serveur, comptés par joueur | cassage vérifié |
| Inventaire | demandes refusées, comptées par joueur | inventaire tenu par le serveur |
| Minerais visibles à travers la roche (« xray ») | rien à détecter : le serveur masque les minerais non exposés dans les chunks envoyés | génération et envoi des chunks |
| Paquets anormaux | paquets hors séquence, valeurs impossibles | permission `network.packets` |

### Questions à trancher

- Réponse à une triche : correction seule, alerte aux opérateurs, expulsion, bannissement, et à partir de
  quels seuils (réglables par l'administrateur).
- Faux positifs : latence, joueurs sur mobile, manettes ; chaque contrôle se mesure sur des parties normales
  avant d'être actif.
- Mesure : un bot qui triche (le banc pilote déjà des bots) pour chaque famille, et des parties normales qui
  ne doivent rien déclencher.
- Masquage des minerais : il touche à l'envoi des chunks, donc à un point mesuré contre BDS ; il doit rester
  sans effet quand le plugin est désactivé.
- Besoins d'API : résultats de la simulation de mouvement, détails des coups, compteurs de refus. À ajouter
  au WIT avant d'écrire le plugin.

## Autres candidats

À compléter avec Karim. Pistes : les trois anciens exemples Lua réécrits (commandes et configuration, zone
protégée, zones de test), protection de zones, rangs et permissions, journal des actions sur les blocs avec
retour en arrière.
