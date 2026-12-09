# Console interactive

Console du terminal où tourne le serveur : logo au démarrage, journal qui défile, zone de saisie avec
complétion et aide en ligne, barre d’état. Code : crate `crates/mc-rs-console`, branchée sur mc-rs par
`crates/mc-rs-server/src/console_bridge.rs` et `crates/mc-rs-server/src/commands/console.rs`.

Les étapes 1 à 3 sont faites (9 décembre 2026), vérifiées dans `tmux` sous Linux et en mode ligne par ligne
sous Windows. Le rendu dans Windows Terminal et conhost reste à voir à l’œil. Le tableau de bord plein écran
(étape 4) et l’enveloppe pour d’autres serveurs (étape 5) ne sont pas commencés.

## Point de départ

Avant cette crate, la console avait deux morceaux : une couche `tracing_subscriber::fmt` sur `stdout`, et une
tâche qui lisait `stdin` ligne par ligne vers le canal `console_tx`. Le journal coupait en deux le texte en
cours de saisie, sans historique, sans complétion ni état du serveur à l’écran. BDS et PocketMine-MP font de
même ; PocketMine ajoute la couleur et un titre de fenêtre avec le TPS.

## L’écran

```
  ███╗   ███╗ ██████╗      ██████╗ ███████╗
  ████╗ ████║██╔════╝      ██╔══██╗██╔════╝    mc-rs 0.1.0
  ██╔████╔██║██║     █████╗██████╔╝███████╗    Bedrock 1.26.66 · protocol 2225
  ██║╚██╔╝██║██║     ╚════╝██╔══██╗╚════██║    world console-test · survival · normal
  ██║ ╚═╝ ██║╚██████╗      ██║  ██║███████║    port 19182 · RakNet + NetherNet
  ╚═╝     ╚═╝ ╚═════╝      ╚═╝  ╚═╝╚══════╝

20:27:41 INFO  Point d'apparition par défaut : (0.5, -60.0, 0.5), 289 chunks lus en 652 ms
› time set day
20:28:30 INFO  [CMD] Console: time set day
20:28:30 INFO  Set the time of 'minecraft:overworld' to 1000
╭──────────────────────────────────────────────────────────────────────────────────────────────╮
│ › gamemode creative                                                                          │
╰──────────────────────────────────────────────────────────────────────────────────────────────╯
  gamemode <gameMode: GameMode> [player: target]
  › @a          all players
    @e          all entities
    @p          nearest player
  20.0 TPS · 0/20 players · 101 MB · day 1, 07:08          Tab complete · ↑↓ history · Ctrl+C stop
```

Relevé dans `tmux` (110 colonnes), sans les couleurs : le logo passe du vert d’eau au bleu, le niveau du
journal a sa couleur, le paramètre attendu est en cyan, le reste de l’aide en gris.

Le journal s’imprime au-dessus et reste dans l’historique du terminal (défilement, sélection, copie). Seul le
bas de l’écran se redessine : le cadre de saisie, l’aide, les suggestions et la barre d’état. Une ligne envoyée
reste dans le journal, précédée de `›`, avant la réponse du serveur.

Saisie :

- complétion des noms de commande et de leurs alias, puis des valeurs selon le paramètre attendu :
  énumérations (modes de jeu, objets, entités…), joueurs connectés et sélecteurs pour une cible, première
  sous-commande d’`execute`. La suggestion choisie s’affiche en gris après le curseur ;
- Tab ou la flèche droite prend la suggestion ; les flèches haut et bas parcourent la liste quand elle est ouverte, l’historique sinon ;
  Entrée envoie la ligne, ou prend la suggestion si on l’a choisie aux flèches ; Échap ferme la liste ;
- aide sous le cadre : la surcharge en cours avec le paramètre attendu en couleur, ou l’erreur de forme avant
  l’envoi (`Unexpected "flying": expected gameMode (GameMode)`, `Unknown command: nope`). La vérification se
  limite à la forme : nombre, valeur d’une liste, trois coordonnées ; le serveur reste seul juge ;
- édition : flèches gauche et droite, Début, Fin, Ctrl+A, Ctrl+E, Ctrl+U, Ctrl+K, Ctrl+W (ou Ctrl+Retour arrière), Ctrl+L pour
  effacer l’écran. AltGr, que Windows transmet comme Ctrl+Alt, est traité comme un caractère, pour `@`, `[`
  et `]` d’un clavier AZERTY (pas encore essayé sous Windows) ;
- historique gardé dans `console_history.txt` (500 lignes), relu au démarrage ;
- Ctrl+C vide la saisie ; sur une saisie vide, il demande confirmation, et un second Ctrl+C dans les deux
  secondes envoie `stop` (même arrêt que la commande : message aux joueurs, sauvegarde).

Barre d’état, rafraîchie deux fois par seconde : TPS (vert à 19,5 et plus, jaune à 15 et plus, rouge
en dessous), joueurs, mémoire du processus, jour et heure de la partie, météo si elle n’est pas claire. Les
raccourcis s’affichent à droite quand la place le permet.

## Désactivation

L’interface ne s’ouvre que si `stdin` et `stdout` sont des terminaux, que `TERM` n’est pas `dumb` et, sous
Windows, que la console accepte les séquences ANSI. Sinon la console reste ligne par ligne, sans aucun code de
contrôle ni logo : redirection, service systemd, conteneur Docker sans `-t`, scripts du banc de parité, agents
qui lancent le serveur depuis un shell.

- `[console] mode` dans `server.toml` : `auto` (défaut), `interactive` ou `plain` ; en ligne de commande,
  `--console=auto|interactive|plain` l’emporte. Un mode `interactive` impossible donne un avertissement avec
  la raison, puis la console ligne par ligne ;
- `[console] banner = false` ou `--no-banner` : pas de logo ;
- `[console] history_file` : fichier de l’historique, vide pour le garder en mémoire seulement ;
- `NO_COLOR` et `[logging] ansi = false` coupent les couleurs.

Le fichier de journal ne change pas : la couche fichier reste indépendante de la console.

## La crate

`mc-rs-console` ne dépend pas de mc-rs. Le serveur :

- démarre la console avec `Console::start(options, submit, interrupt)` : `submit` reçoit chaque ligne tapée
  (mc-rs l’envoie dans `console_tx`, comme les commandes du webui), `interrupt` le Ctrl+C confirmé ;
- lui envoie son journal par `ConsoleHandle::tracing_layer()` (ou `ConsoleHandle::log` pour un serveur qui
  n’utilise pas `tracing`) ;
- décrit ses commandes avec `set_commands(Vec<CommandSpec>)` ;
- branche l’état par `attach_host`, avec le trait :

```rust
pub trait ConsoleHost: Send + 'static {
    /// Morceaux de la barre d'état ; `None` : garder les précédents.
    fn status(&self) -> Option<Vec<StatusItem>>;
    /// Valeurs du moment pour un paramètre (joueurs connectés pour une cible…).
    fn suggest(&self, kind: &ParamKind) -> Option<Vec<String>>;
}
```

Côté mc-rs, les commandes viennent du catalogue qu’un opérateur reçoit dans `AvailableCommands`
(`commands::catalog::build_catalog`) : les 82 commandes vanilla relevées sur BDS et celles de mc-rs et des
plugins. Les descriptions vanilla sont des clés de traduction, rendues en anglais par
`data/command_strings_en_us.json` (fichier de langue de BDS). L’état vient de l’instantané que la boucle
principale met à jour pour le webui (`ServerSnapshot`).

## Choix techniques

- Crossterm seul pour la console inline : la zone du bas fait une dizaine de lignes, composées par
  `inline/view.rs` et écrites par `inline/screen.rs`. Ratatui servira au tableau de bord plein écran.
- Aucune ligne de la zone ne dépasse la largeur du terminal moins une colonne : aucune ne passe à la ligne, et
  la zone se redessine en remontant d’un nombre de lignes connu. Le journal, lui, s’imprime tel quel et le
  terminal le replie.
- Un thread `mc-rs-console` possède le terminal ; la boucle de jeu n’y écrit jamais. Le journal lui arrive par
  une file bornée (8 192 entrées) : au-delà, les entrées sont comptées et signalées, le serveur n’attend jamais
  le terminal. Une écriture bloquée (sélection de texte dans conhost en mode d’édition rapide) n’arrête que
  l’affichage.
- Sortie : `ShutdownGuard` rend le terminal à la fin de `main`, y compris sur une sortie anticipée (port déjà
  pris). Un panic du thread principal le rend aussi ; un panic dans une tâche tokio passe par le journal et
  laisse la console en place. Si le terminal a disparu (fenêtre fermée, session tuée), l’arrêt n’attend le
  thread de la console que deux secondes.
- Saisie : éditeur maison. Reedline et Rustyline prennent le terminal pendant la lecture d’une ligne et ne
  partagent pas l’écran avec une zone dessinée à côté.

## Limites connues

- Rendu sous Windows (Windows Terminal, conhost) pas encore vu à l’œil ; seule la détection et le mode ligne
  par ligne y sont vérifiés.
- Redimensionnement : la zone suppose que le terminal replie les lignes (`shortcut:` dans `inline/screen.rs`).
- Seule la première sous-commande d’`execute` est proposée (`shortcut:` dans `commands/console.rs`).
- Pas de recherche dans l’historique (Ctrl+R).
- Le chien de garde (`watchdog.rs`) écrit ses rapports de gel sur `stderr`, par-dessus la zone.

## Étapes

1. Crate, mode ligne par ligne, détection du terminal : fait.
2. Console inline : logo, journal au-dessus, saisie, barre d’état, historique : fait.
3. Complétion et aide en ligne, listes de valeurs : fait, sauf Ctrl+R.
4. Tableau de bord plein écran (Ratatui) : joueurs avec actions au clavier, TPS et durée du tick en courbe,
   mémoire, chunks, entités par dimension, journal filtrable par niveau et par module, plugins.
5. Binaire d’enveloppe (`mcrs-console -- php PocketMine-MP.phar`, ou `bedrock_server`) : lance le serveur en
   sous-processus, lit sa sortie et écrit sur son entrée. Logo, journal coloré, historique et saisie propre ;
   complétion limitée aux noms de commande et aux joueurs lus dans le journal, sauf si le serveur expose ses
   commandes (un plugin PocketMine pourrait les écrire en JSON au démarrage).

## À trancher

- Si la crate reste dans ce dépôt ou part dans un dépôt à elle à l’étape 5.
- La langue de l’interface : anglais pour l’instant, comme le journal du serveur.
- L’ouverture du tableau de bord : touche F2, commande `/dashboard`, ou les deux.
