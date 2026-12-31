"""Command list of the site's Commands page (scripts/docs-site/commands.json).

Reads from the repository the catalog captured on BDS (`crates/mc-rs-server/data/bds_available_commands.json`),
the handlers wired in `commands/vanilla/mod.rs` and the commands of mc-rs itself (`commands/*.rs`). The English
and French descriptions of vanilla commands come from BDS language files, which the repository does not hold:
give the `texts` folder of a BDS of the same version (it holds en_US.lang and fr_FR.lang).

Usage: python scripts/docs-site/commands-data.py <bds>/resource_packs/vanilla/texts

Run it again after a BDS version bump or a new command, then `node scripts/docs-site/build.mjs`. Group names are
keys; the site labels them from its dictionaries (i18n/<lang>.mjs, commands.groups).
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SERVER = ROOT / "crates" / "mc-rs-server"
OUT = Path(__file__).resolve().parent / "commands.json"
LANGS = {"en": "en_US.lang", "fr": "fr_FR.lang"}

# Handler file -> group key.
GROUPS = {
    "blocks": "blocks", "chat": "chat", "entities": "entities", "execute": "execution", "functions": "functions",
    "player": "players", "presentation": "display", "scoreboard": "scores", "server": "server",
    "effect": "players", "enchant": "players", "give": "players", "replaceitem": "players",
    "place": "structures", "tools": "server",
    "structure": "structures", "teleport": "teleport", "world": "world",
}

# Commands of mc-rs itself: description in each language and group.
EXTRA = {
    "ability": ({"en": "Gives or removes an ability from a player (fly, mute, world builder…).",
                 "fr": "Donne ou retire une capacité à un joueur (vol, muet, constructeur…)."}, "players"),
    "ban": ({"en": "Bans a player by name.", "fr": "Bannit un joueur par son nom."}, "server"),
    "ban-ip": ({"en": "Bans an IP address, or the address of an online player.",
                "fr": "Bannit une adresse IP, ou celle d'un joueur connecté."}, "server"),
    "banlist": ({"en": "Shows the bans.", "fr": "Affiche les bannissements."}, "server"),
    "boss": ({"en": "Shows a boss bar to every player and sets it.",
              "fr": "Affiche une barre de boss à tous les joueurs et la règle."}, "display"),
    "defaultgamemode": ({"en": "Shows or changes the game mode of new players.",
                         "fr": "Affiche ou change le mode de jeu des nouveaux joueurs."}, "server"),
    "dimension": ({"en": "Sends a player to the Overworld, the Nether or the End.",
                   "fr": "Envoie un joueur dans l'Overworld, le Nether ou l'End."}, "teleport"),
    "dumpmemory": ({"en": "Shows the memory state of the server.", "fr": "Affiche l'état de la mémoire du serveur."}, "server"),
    "genbench": ({"en": "Measures chunk generation while the player explores, and lists the reports.",
                  "fr": "Mesure la génération des chunks pendant que le joueur explore, et liste les rapports."}, "server"),
    "gc": ({"en": "Explains memory management in Rust (command inherited from PocketMine-MP).",
            "fr": "Explique la gestion de la mémoire en Rust (commande héritée de PocketMine-MP)."}, "server"),
    "menu": ({"en": "Opens the main menu or a panel of the interface.",
              "fr": "Ouvre le menu principal ou un panneau de l'interface."}, "display"),
    "mf": ({"en": "Opens, lists or reloads the Menu Forge menus.", "fr": "Ouvre, liste ou recharge les menus Menu Forge."}, "display"),
    "pardon": ({"en": "Lifts the ban on a player.", "fr": "Lève le bannissement d'un joueur."}, "server"),
    "pardon-ip": ({"en": "Lifts the ban on an IP address.", "fr": "Lève le bannissement d'une adresse IP."}, "server"),
    "plugins": ({"en": "Lists the loaded plugins.", "fr": "Liste les plugins chargés."}, "server"),
    "seed": ({"en": "Shows the world seed.", "fr": "Affiche la graine du monde."}, "world"),
    "status": ({"en": "Shows the server state: players, memory, ticks.",
                "fr": "Affiche l'état du serveur : joueurs, mémoire, ticks."}, "server"),
    "timings": ({"en": "Measures the time spent in each step of the server tick.",
                 "fr": "Mesure le temps passé dans chaque étape du tick du serveur."}, "server"),
    "version": ({"en": "Shows the server and protocol versions.", "fr": "Affiche la version du serveur et du protocole."}, "server"),
}


# Commands that BDS describes in plain English, without a translation key: French text written here.
UNTRANSLATED_FR = {
    "packstack": "Affiche dans le chat la pile de packs du client ou du serveur.",
    "reloadpacketlimitconfig": "Recharge depuis le fichier la limite de paquets par joueur.",
    "sendshowstoreoffer": "Demande au joueur visé d'afficher une offre de la boutique.",
}


def lang(path: Path) -> dict:
    strings = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if "=" in line and not line.startswith("#"):
            key, value = line.split("=", 1)
            strings[key.strip()] = value.split("\t#")[0].strip()
    return strings


def usage(name: str, overload: dict) -> str:
    parts = [f"/{name}"]
    for p in overload["parameters"]:
        parts.append(f"[{p['name']}]" if p["optional"] else f"<{p['name']}>")
    return " ".join(parts)


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    texts = Path(sys.argv[1])
    strings = {code: lang(texts / file) for code, file in LANGS.items()}
    catalog = json.loads((SERVER / "data" / "bds_available_commands.json").read_text(encoding="utf-8"))
    dispatch = (SERVER / "src" / "commands" / "vanilla" / "mod.rs").read_text(encoding="utf-8")
    handlers = dict(re.findall(r'"([a-z-]+)" => (\w+)::', dispatch))
    aliases = {}
    for enum in catalog["enums"]:
        if enum["name"].endswith("Aliases"):
            values = [catalog["enum_values"][i] for i in enum["values"]]
            aliases[values[0]] = values[1:]
    commands = []
    for c in catalog["commands"]:
        name = c["name"]
        key = c["description"]
        description = {
            "en": strings["en"].get(key) or (key if name in UNTRANSLATED_FR else None),
            "fr": strings["fr"].get(key) or UNTRANSLATED_FR.get(name),
        }
        for code, text in description.items():
            if text is None:
                sys.exit(f"no description in {LANGS[code]}: {key}")
        module = handlers.get(name)
        alias_list = [a for a in aliases.get(name, []) if a != name]
        if c["aliases_offset"] is not None and not alias_list:
            enum = catalog["enums"][c["aliases_offset"]]
            alias_list = [catalog["enum_values"][i] for i in enum["values"] if catalog["enum_values"][i] != name]
        commands.append({
            "name": name,
            "aliases": alias_list,
            "description": description,
            # The shortest form reads best in a list.
            "usage": usage(name, min(c["overloads"], key=lambda o: len(o["parameters"]))) if c["overloads"] else f"/{name}",
            "forms": len(c["overloads"]),
            "group": GROUPS.get(module, "other"),
            "op": c["permission_level"] > 0,
            "origin": "vanilla",
            "handled": module is not None,
        })
    for path in sorted((SERVER / "src" / "commands").glob("*.rs")):
        src = path.read_text(encoding="utf-8")
        m = re.search(r'CommandDefinition::new\(\s*"([a-z-]+)",\s*"[^"]*"', src)
        if not m or path.name in ("catalog.rs", "tests.rs", "test_runtime.rs"):
            continue
        name = m.group(1)
        if name not in EXTRA:
            sys.exit(f"command {name} ({path.name}) has no description in EXTRA")
        u = re.search(r'usage = "([^"]+)"', src) or re.search(r'const USAGE: &str = "([^"]+)"', src)
        default = re.search(r"PermissionDefault::(\w+)", src)
        commands.append({
            "name": name,
            "aliases": [],
            "description": EXTRA[name][0],
            "usage": u.group(1) if u else f"/{name}",
            "forms": 1,
            "group": EXTRA[name][1],
            "op": default is None or default.group(1) != "True",
            "origin": "mc-rs",
            "handled": True,
        })
    missing = set(EXTRA) - {c["name"] for c in commands if c["origin"] == "mc-rs"}
    if missing:
        sys.exit(f"EXTRA commands not found in the code: {sorted(missing)}")
    commands.sort(key=lambda c: c["name"])
    OUT.write_text(json.dumps(commands, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    vanilla = [c for c in commands if c["origin"] == "vanilla"]
    print(f"{len(vanilla)} BDS commands ({sum(c['handled'] for c in vanilla)} handled), "
          f"{len(commands) - len(vanilla)} of mc-rs -> {OUT}")


if __name__ == "__main__":
    main()
