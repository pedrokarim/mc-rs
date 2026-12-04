"""Extrait la liste des commandes de BDS (paquet AvailableCommands) vers les données de mc-rs.

Entrée : un fichier JSONL produit par `bds-capture decode` sur une capture serveur → client de BDS
(une ligne par paquet). Le premier `AvailableCommands` reçu par un joueur opérateur est repris tel quel
(mêmes tables, mêmes indices, mêmes drapeaux), clés renommées en snake_case et contraintes décodées
(base64 → liste d'octets).

Sortie : `crates/mc-rs-server/data/bds_available_commands.json`, lu par `commands::catalog` au
démarrage. mc-rs renvoie ces définitions au client (en y ajoutant ses propres commandes) et s'en sert pour
analyser les commandes reçues.

    python scripts/dev/bds_commands.py <capture_s2c.jsonl> [sortie.json]

Avec `--print`, affiche les surcharges de chaque commande sous une forme lisible au lieu d'écrire.

    python scripts/dev/bds_commands.py --lang <BDS>/resource_packs/vanilla/texts/en_US.lang

écrit les textes anglais des clés `commands.*`, `chat.type.*`, `potion.*`, `enchantment.*` et des
modes de jeu dans
`crates/mc-rs-server/data/command_strings_en_us.json` : la console et RCON affichent les réponses des
commandes avec ces textes, le client les traduit lui-même.
"""

import base64
import json
import sys
from pathlib import Path

DATA_DIR = Path(__file__).resolve().parents[2] / "crates/mc-rs-server/data"
DEFAULT_OUT = DATA_DIR / "bds_available_commands.json"
LANG_OUT = DATA_DIR / "command_strings_en_us.json"
LANG_PREFIXES = (
    "commands.",
    "chat.type.",
    "potion.",
    "enchantment.",
    "createWorldScreen.gameMode.",
    "gameMode.",
)

# Identifiants des types de base (bits bas du champ Type), d'après les valeurs que BDS envoie.
BASIC_NAMES = {
    1: "int", 3: "float", 4: "value", 5: "wildcard int", 6: "operator", 7: "compare operator",
    8: "target", 10: "wildcard target", 17: "filepath", 23: "full integer range", 56: "string",
    64: "x y z", 65: "x y z (float)", 68: "message", 70: "text", 74: "json", 84: "block states",
    86: "clock time marker", 90: "command",
}


def find_packet(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            entry = json.loads(line)
            if entry.get("name") == "AvailableCommands":
                return entry["packet"]
    raise SystemExit(f"aucun AvailableCommands dans {path}")


def convert(pk):
    return {
        "enum_values": pk["EnumValues"],
        "chained_subcommand_values": pk["ChainedSubcommandValues"],
        "suffixes": pk["Suffixes"],
        "enums": [{"name": e["Type"], "values": e["ValueIndices"]} for e in pk["Enums"]],
        "chained_subcommands": [
            {"name": c["Name"], "values": [[v["Index"], v["Value"]] for v in c["Values"]]}
            for c in pk["ChainedSubcommands"]
        ],
        "commands": [
            {
                "name": c["Name"],
                "description": c["Description"],
                "flags": c["Flags"],
                "permission_level": c["PermissionLevel"],
                "aliases_offset": None if c["AliasesOffset"] == 0xFFFFFFFF else c["AliasesOffset"],
                "chained_subcommand_offsets": c["ChainedSubcommandOffsets"],
                "overloads": [
                    {
                        "chaining": o["Chaining"],
                        "parameters": [
                            {"name": p["Name"], "type": p["Type"], "optional": p["Optional"], "options": p["Options"]}
                            for p in o["Parameters"]
                        ],
                    }
                    for o in c["Overloads"]
                ],
            }
            for c in pk["Commands"]
        ],
        "soft_enums": [{"name": e["Type"], "values": e["Values"]} for e in pk["DynamicEnums"]],
        "constraints": [
            [c["EnumValueIndex"], c["EnumIndex"], list(base64.b64decode(c["Constraints"]))]
            for c in pk["Constraints"]
        ],
    }


def describe(data):
    values, enums = data["enum_values"], data["enums"]

    def type_name(t):
        if t & 0x8000000:
            return "chain:" + data["chained_subcommands"][t & 0xFFFF]["name"]
        if t & 0x1000000:
            return "postfix:" + data["suffixes"][t & 0xFFFF]
        if t & 0x4000000:
            return "soft:" + data["soft_enums"][t & 0xFFFF]["name"]
        if t & 0x200000:
            e = enums[t & 0xFFFF]
            names = [values[i] for i in e["values"]]
            return e["name"] + (str(names) if len(names) <= 8 else f"({len(names)})")
        return BASIC_NAMES.get(t & 0xFFFF, f"type{t & 0xFFFF}")

    for c in data["commands"]:
        alias = []
        if c["aliases_offset"] is not None:
            alias = [values[i] for i in enums[c["aliases_offset"]]["values"]]
        print(f"## {c['name']} (niveau {c['permission_level']}, drapeaux {c['flags']}) {alias}")
        for o in c["overloads"]:
            params = " ".join(
                ("[" if p["optional"] else "<") + p["name"] + ": " + type_name(p["type"]) + ("]" if p["optional"] else ">")
                for p in o["parameters"]
            )
            print("   " + ("(chaîne) " if o["chaining"] else "") + params)


def extract_lang(path):
    strings = {}
    with open(path, encoding="utf-8-sig") as f:
        for line in f:
            line = line.rstrip("\r\n")
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, value = line.split("=", 1)
            if not key.startswith(LANG_PREFIXES):
                continue
            # Commentaire de fin de ligne : tabulation puis `#`.
            value = value.split("\t#", 1)[0].rstrip()
            strings[key] = value
    return dict(sorted(strings.items()))


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not args:
        raise SystemExit(__doc__)
    if "--lang" in sys.argv:
        strings = extract_lang(args[0])
        LANG_OUT.write_text(json.dumps(strings, ensure_ascii=False, indent=0), encoding="utf-8")
        print(f"{len(strings)} textes, écrits dans {LANG_OUT}")
        return
    data = convert(find_packet(args[0]))
    if "--print" in sys.argv:
        describe(data)
        return
    out = Path(args[1]) if len(args) > 1 else DEFAULT_OUT
    out.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(f"{len(data['commands'])} commandes, {len(data['enums'])} énumérations, écrit dans {out}")


if __name__ == "__main__":
    main()
