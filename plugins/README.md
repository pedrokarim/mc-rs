## Lua Plugins

Les plugins chargés actuellement par `mc-rs` sont des plugins `Lua`.

Chaque plugin vit dans son propre dossier sous `plugins/` :

```text
plugins/
  my-plugin/
    plugin.yml
    main.lua
    config.yml   # optionnel
```

### `plugin.yml`

Champs supportés actuellement :

- `name`
- `version`
- `main`
- `api`
- `description`
- `author` / `authors`
- `website`
- `load` (`STARTUP` ou `POSTWORLD`)
- `enabled` (extension de mc-rs, `true` par défaut) : `false` laisse le plugin de côté au démarrage sans
  retirer son dossier
- `prefix`
- `depend`
- `softdepend`
- `loadbefore`
- `commands`
- `permissions`

### Script Lua

Le champ `main` doit pointer vers un script Lua, par exemple `main.lua`.

Hooks optionnels :

- `on_load()`
- `on_enable()`
- `on_disable()`

API globale disponible :

- `register_command(name, handler)`
- `run_command(ligne)` : lance une commande du serveur (`/fill`, `/setblock`, `/give`…) au nom de l'expéditeur,
  après le gestionnaire de commande, dans l'ordre des appels ; une erreur est renvoyée à l'expéditeur. Les
  commandes d'un plugin ne peuvent pas être lancées ainsi.
- `log(message)`
- `warn(message)`
- `error_log(message)`
- `broadcast(message)` : message à tous les joueurs. Hors d'une commande (tâche programmée, événement,
  `on_enable`), il part au tick de jeu suivant.
- `schedule_after(ticks, fonction)` : appelle la fonction une fois, après ce nombre de ticks de jeu. Le jeu en
  compte 20 par seconde, comme PocketMine-MP : `schedule_after(20, f)` attend une seconde.
- `register_event(nom, fonction)` : appelle la fonction à chaque événement de ce nom (voir « Événements »
  ci-dessous). Plusieurs gestionnaires par événement sont permis.
- `save_default_config()`
- `load_config()`
- `get_data_folder()`
- `get_config_path()`
- `get_plugin_name()`

Signature d'un handler de commande :

```lua
register_command("hello", function(sender, args, raw_args, label)
  local target = args[1] or sender.name
  return "Hello, " .. target .. "!"
end)
```

Le `sender` expose :

- `sender.name`
- `sender.is_player`
- `sender.is_op`
- `sender.x`, `sender.y`, `sender.z` (position, pour un joueur seulement)

### Événements

Les noms sont ceux des classes de PocketMine-MP, avec ou sans le suffixe `Event`, sans tenir compte de la
casse : `register_event("PlayerJoin", f)` et `register_event("PlayerJoinEvent", f)` reviennent au même. Un nom
inconnu est refusé au chargement, avec la liste des noms acceptés dans le journal.

La fonction reçoit une table. Les champs modifiables (dernière colonne) sont relus après elle et
changent ce que fait le serveur ; `event.cancelled = true` annule un événement annulable.

| Événement | Quand | Champs | Modifiables |
|---|---|---|---|
| `PlayerJoin` | le joueur vient d'arriver en jeu | `player`, `xuid`, `x`, `y`, `z`, `gamemode` | aucun |
| `PlayerQuit` | le joueur quitte le serveur | `player`, `xuid`, `reason` | aucun |
| `PlayerChat` | avant l'envoi d'un message de chat | `player`, `message`, `cancelled` | `message`, `cancelled` |
| `BlockBreak` | avant qu'un joueur casse un bloc | `player`, `x`, `y`, `z`, `block`, `xp`, `cancelled` | `xp`, `cancelled` |
| `BlockPlace` | avant qu'un joueur pose un bloc | `player`, `x`, `y`, `z`, `block`, `replaced`, `cancelled` | `cancelled` |
| `PlayerDeath` | à la mort du joueur, avant les drops | `player`, `message`, `keep_inventory`, `keep_xp`, `xp` | `keep_inventory`, `keep_xp`, `xp` |
| `PlayerRespawn` | à la réapparition | `player`, `x`, `y`, `z` | `x`, `y`, `z` |

`block` et `replaced` sont des identifiants de bloc (`minecraft:stone`). `message` de `PlayerDeath` est la clé
de traduction du message de mort (`death.attack.generic`). Un bloc dont la casse ou la pose est annulée revient
chez le joueur tel qu'il était.

Comme dans PocketMine-MP, les plugins sont appelés dans leur ordre de chargement (`depend`, `loadbefore`) et
chacun voit les modifications des précédents ; un événement annulé n'est plus passé aux plugins suivants. Une
erreur Lua dans un gestionnaire est écrite dans le journal et n'arrête pas le serveur.

```lua
register_event("PlayerChat", function(event)
  if string.find(event.message, "motinterdit", 1, true) then
    event.cancelled = true
  end
end)
```

Limite : un événement provoqué par une commande qu'un plugin lance lui-même (`run_command` dans une commande
du plugin) n'est pas passé aux plugins.

### Exemples

- `plugins/example-lua/` : commande, configuration, hooks.
- `plugins/event-guard/` : événements. Message d'accueil, mots refusés dans le chat, zone où l'on ne casse ni ne
  pose de bloc, inventaire gardé à la mort, réglés dans `config.yml`. Laissé de côté au démarrage
  (`enabled: false` dans son `plugin.yml`) : passer à `true` pour l'essayer.
- `plugins/test-zones/` : `/testzone <zone>` construit devant le joueur un terrain de test (zone `drops` :
  minerais, plantes, cultures mûres, blocs multiples, outils donnés), `/testzone clear` l'efface,
  `/testzone list` liste les zones. Une zone = une entrée du tableau `ZONES` de `main.lua`. Se désactive
  par `enabled: false` dans son `plugin.yml`, se retire en supprimant le dossier.

Les blocs des commandes acceptent leurs états, syntaxe de Bedrock : `minecraft:wheat["growth"=7]` ou
`minecraft:wheat[growth=7]`.
