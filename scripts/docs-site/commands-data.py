"""Liste des commandes de la page Commandes du site (scripts/docs-site/commands.json).

Lit dans le dépôt le catalogue relevé sur BDS (`crates/mc-rs-server/data/bds_available_commands.json`), les
gestionnaires branchés dans `commands/vanilla/mod.rs` et les commandes propres à mc-rs (`commands/*.rs`). Les
descriptions françaises des commandes vanilla viennent du fichier de langue de BDS, que le dépôt n'a pas :
donner le chemin de `fr_FR.lang` d'un BDS de la même version.

Usage : python scripts/docs-site/commands-data.py <bds>/resource_packs/vanilla/texts/fr_FR.lang

À relancer après une montée de version de BDS ou l'ajout d'une commande, puis `node scripts/docs-site/build.mjs`.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SERVER = ROOT / "crates" / "mc-rs-server"
OUT = Path(__file__).resolve().parent / "commands.json"

# Fichier du gestionnaire -> catégorie affichée.
GROUPS = {
    "blocks": "Blocs", "chat": "Chat", "entities": "Entités", "execute": "Exécution", "functions": "Fonctions",
    "player": "Joueurs", "presentation": "Affichage", "scoreboard": "Scores", "server": "Serveur",
    "structure": "Structures", "teleport": "Téléportation", "world": "Monde",
}

# Commandes propres à mc-rs : description en français (le code les déclare en anglais) et catégorie.
EXTRA = {
    "ability": ("Donne ou retire une capacité à un joueur (vol, muet, constructeur…).", "Joueurs"),
    "ban": ("Bannit un joueur par son nom.", "Serveur"),
    "ban-ip": ("Bannit une adresse IP, ou celle d'un joueur connecté.", "Serveur"),
    "banlist": ("Affiche les bannissements.", "Serveur"),
    "boss": ("Affiche une barre de boss à tous les joueurs et la règle.", "Affichage"),
    "defaultgamemode": ("Affiche ou change le mode de jeu des nouveaux joueurs.", "Serveur"),
    "dimension": ("Envoie un joueur dans l'Overworld, le Nether ou l'End.", "Téléportation"),
    "dumpmemory": ("Affiche l'état de la mémoire du serveur.", "Serveur"),
    "genbench": ("Mesure la génération des chunks pendant que le joueur explore, et liste les rapports.", "Serveur"),
    "gc": ("Explique la gestion de la mémoire en Rust (commande héritée de PocketMine-MP).", "Serveur"),
    "menu": ("Ouvre le menu principal ou un panneau de l'interface.", "Affichage"),
    "mf": ("Ouvre, liste ou recharge les menus Menu Forge.", "Affichage"),
    "pardon": ("Lève le bannissement d'un joueur.", "Serveur"),
    "pardon-ip": ("Lève le bannissement d'une adresse IP.", "Serveur"),
    "plugins": ("Liste les plugins chargés.", "Serveur"),
    "seed": ("Affiche la graine du monde.", "Monde"),
    "status": ("Affiche l'état du serveur : joueurs, mémoire, ticks.", "Serveur"),
    "timings": ("Mesure le temps passé dans chaque étape du tick du serveur.", "Serveur"),
    "version": ("Affiche la version du serveur et du protocole.", "Serveur"),
}


# Commandes que BDS décrit en anglais en clair, sans clé de traduction.
UNTRANSLATED = {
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
    fr = lang(Path(sys.argv[1]))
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
        description = fr.get(key) or UNTRANSLATED.get(name)
        if description is None:
            sys.exit(f"description absente de fr_FR.lang : {key}")
        module = handlers.get(name)
        alias_list = [a for a in aliases.get(name, []) if a != name]
        if c["aliases_offset"] is not None and not alias_list:
            enum = catalog["enums"][c["aliases_offset"]]
            alias_list = [catalog["enum_values"][i] for i in enum["values"] if catalog["enum_values"][i] != name]
        commands.append({
            "name": name,
            "aliases": alias_list,
            "description": description,
            # La forme la plus courte : la plus lisible dans une liste.
            "usage": usage(name, min(c["overloads"], key=lambda o: len(o["parameters"]))) if c["overloads"] else f"/{name}",
            "forms": len(c["overloads"]),
            "group": GROUPS.get(module, "Autres"),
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
            sys.exit(f"commande {name} ({path.name}) sans description française dans EXTRA")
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
        sys.exit(f"commandes de EXTRA introuvables dans le code : {sorted(missing)}")
    commands.sort(key=lambda c: c["name"])
    OUT.write_text(json.dumps(commands, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    vanilla = [c for c in commands if c["origin"] == "vanilla"]
    print(f"{len(vanilla)} commandes de BDS ({sum(c['handled'] for c in vanilla)} exécutées), "
          f"{len(commands) - len(vanilla)} de mc-rs -> {OUT}")


if __name__ == "__main__":
    main()
