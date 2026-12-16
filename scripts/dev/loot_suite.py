"""Tables de butin mesurées en masse : suite de banc `butin` et verdict de chaque table.

    python scripts/dev/loot_suite.py build [--tables chests/x,entities/y] [--draws N]
        écrit scripts/dev/bds_capture/harnesses/78-butin-<n>.json (suites `butin-1`, `butin-2`…) : un harnais par
        table de butin de BDS (hors blocs, couverts par le relevé des drops), TABLES_PER_SUITE tables par suite. Le
        banc garde en mémoire tous les paquets d'une suite, et BDS envoie une dizaine de mouvements par objet tombé.
    python scripts/dev/loot_suite.py build-trades [--professions librarian,farmer] [--villagers N]
        écrit scripts/dev/bds_capture/harnesses/78-echanges.json : un harnais par métier (et le marchand ambulant)
    python scripts/dev/loot_suite.py report [dossier]
        lit les verdicts des deux suites (défaut : run/parity/results/<suite>/verdicts.json) et écrit
        dev-docs/inventaire/butin.json, {table: {harness, passed, diffs}}, que lit
        scripts/dev/inventory/build_inventory.py.

Suite `echanges` : pour chaque métier, N villageois apparaissent l'un après l'autre à côté du joueur
(`/summon villager … minecraft:become_<métier>`) ; le joueur ouvre leur écran d'échange, le referme, puis le villageois
est retiré. Chaque UpdateTrade (toutes les offres du villageois, de tous les niveaux) est un tirage, comparé comme le
butin : offres, conditions, prix, enchantements, prix d'un livre enchanté selon son niveau.

Chaque harnais de `butin` tire la table N fois par `/loot spawn X Y Z loot "<table>"`, chaque tirage dans sa case d'une
grille de 24 × 24 cases au pas de 2 blocs, au-dessus d'un sol de pierre (y = 203). Le joueur reste sous ce sol, en
(0,5 ; 199 ; 0,5), hors de portée des objets. La comparaison (`parity_loot.go`) relève dans chaque tirage les objets,
leurs enchantements, leurs clés NBT, leur nombre, leur usure et le point de départ, puis compare la fréquence de
chacun entre BDS et mc-rs. Méthode et résultats : dev-docs/38-PARITE-BDS.md, « Tables de butin ».
"""

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS_DIR = ROOT / "scripts/dev/bds_capture/harnesses"
TABLES_PER_SUITE = 30
TRADES_HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/78-echanges.json"
VERDICTS = ROOT / "dev-docs/inventaire/butin.json"
TRADE_VERDICTS = ROOT / "dev-docs/inventaire/echanges.json"
DATA = ROOT / "crates/mc-rs-server/data/loot_tables"

# Tirages par table. Un tirage prend environ 5 ms sur BDS (10 commandes par tick) ; la suite entière, 212 tables,
# tient alors en quelques minutes par serveur. 300 tirages repèrent un objet de poids 1 sur 20 absent d'un côté
# (15 tirages attendus contre 0) et un écart de fréquence de 50 % sur un objet tiré une fois sur trois.
DRAWS = 300
# Coin de la grille (24 cases de 2 blocs : de -24 à 23), hauteur d'apparition.
ORIGIN = [-24, 204, -24]

# Ordre des catégories dans la suite ; une catégorie absente de la liste passe à la fin.
CATEGORIES = ["chests", "barrels", "dispensers", "pots", "spawners", "equipment", "gameplay", "entities", "root"]


def tables() -> list[str]:
    """Chemins des tables de BDS (`chests/village/village_armorer`, `empty`), d'après les données de mc-rs, que
    `build_loot_tables.py` recopie du pack vanilla de BDS."""
    out = []
    files = sorted(DATA.glob("*.json"), key=lambda p: (CATEGORIES.index(p.stem) if p.stem in CATEGORIES else 99, p.stem))
    for path in files:
        for key in json.loads(path.read_text(encoding="utf-8")):
            name = key.removeprefix("minecraft:")
            out.append(name if path.stem == "root" else f"{path.stem}/{name}")
    return out


def harness_name(table: str) -> str:
    return table.replace("/", "-").replace("_", "-")


def build(only: list[str], draws: int):
    chosen = tables()
    if only:
        missing = [t for t in only if t not in chosen]
        if missing:
            sys.exit(f"tables inconnues : {missing}")
        chosen = [t for t in chosen if t in only]
    for old in HARNESS_DIR.glob("78-butin-*.json"):
        old.unlink()
    # Lots de même taille, TABLES_PER_SUITE tables au plus.
    size = -(-len(chosen) // -(-len(chosen) // TABLES_PER_SUITE))
    for n, start in enumerate(range(0, len(chosen), size), 1):
        write_suite(f"butin-{n}", HARNESS_DIR / f"78-butin-{n}.json", chosen[start:start + size], draws)


def write_suite(name: str, path: Path, chosen: list[str], draws: int):
    lo = [ORIGIN[0] - 2, ORIGIN[1] - 1, ORIGIN[2] - 2]
    hi = [ORIGIN[0] + 2 * 24 + 1, ORIGIN[1] - 1, ORIGIN[2] + 2 * 24 + 1]
    suite = {
        "suite": name,
        "description": (
            "Tables de butin de BDS 1.26.70.3 (hors blocs) tirées en masse par /loot spawn : objets, enchantements, "
            "NBT, nombres et usure comparés en fréquence (parity_loot.go). Généré par scripts/dev/loot_suite.py."
        ),
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"wait_chunks": 2},
            {"command": f"/fill {lo[0]} {lo[1]} {lo[2]} {hi[0]} {lo[1]} {hi[2]} stone"},
            {"command": f"/fill {lo[0]} {lo[1] + 1} {lo[2]} {hi[0]} {lo[1] + 6} {hi[2]} air"},
            {"command": "/fill -2 196 -2 2 202 2 air"},
            {"command": "/fill -2 197 -2 2 197 2 stone"},
            {"command": "/tp @s 0.5 198 0.5"},
            {"wait_chunks": 2},
            {"command": "/kill @e[type=!player]"},
            {"command": "/gamemode survival"},
            {"wait": "2s"},
        ],
        "harnesses": [],
    }
    for table in chosen:
        suite["harnesses"].append({
            "name": harness_name(table),
            "domain": "butin",
            "description": f"Table {table} tirée {draws} fois par /loot spawn.",
            "steps": [
                {"command": "/kill @e[type=item]"},
                {"wait": "500ms"},
                {"loot": {"table": table, "draws": draws, "origin": ORIGIN}},
            ],
            "settle": "1s",
            "compare": [{"label": f"{table} : butin", "loot": {"draws": draws, "origin": ORIGIN}}],
        })
    path.write_text(json.dumps(suite, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"{path.relative_to(ROOT)} : {len(chosen)} tables, {draws} tirages chacune")


# Métiers de `villager_v2.json` (événement `minecraft:become_<nom>`, « sheperd » compris) ; `wandering_trader` est le
# marchand ambulant, invoqué sous son nom.
PROFESSIONS = ["librarian", "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher",
               "leatherworker", "mason", "sheperd", "toolsmith", "weaponsmith", "wandering_trader"]
# Table d'échange de chaque métier (`trading/economy_trades/` du pack de comportement), lue par l'inventaire.
TRADE_TABLES = {
    "librarian": "librarian", "armorer": "armorer", "butcher": "butcher", "cartographer": "cartographer",
    "cleric": "cleric", "farmer": "farmer", "fisherman": "fisherman", "fletcher": "fletcher",
    "leatherworker": "leather_worker", "mason": "stone_mason", "sheperd": "shepherd", "toolsmith": "tool_smith",
    "weaponsmith": "weapon_smith", "wandering_trader": "wandering_trader",
}
# Villageois par harnais : le bibliothécaire a jusqu'à quatre livres enchantés par villageois.
VILLAGERS = {"librarian": 60}
DEFAULT_VILLAGERS = 20


def build_trades(only: list[str], count: int | None):
    chosen = [p for p in PROFESSIONS if not only or p in only]
    suite = {
        "suite": "echanges",
        "description": (
            "Offres des villageois de chaque métier et du marchand ambulant sur BDS 1.26.70.3 : écran d'échange ouvert "
            "sur des villageois invoqués un à un, offres comparées en fréquence (parity_loot.go). Généré par "
            "scripts/dev/loot_suite.py."
        ),
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"console": "gamerule randomTickSpeed 0"},
            {"wait_chunks": 2},
            {"command": "/fill -4 196 -4 4 203 4 air"},
            {"command": "/fill -4 197 -4 4 197 4 stone"},
            {"command": "/fill -4 203 -4 4 203 4 stone"},
            {"command": "/tp @s 0.5 198 0.5"},
            {"wait_chunks": 2},
            {"command": "/kill @e[type=!player]"},
            {"command": "/gamemode survival"},
            {"wait": "2s"},
        ],
        "harnesses": [],
    }
    for job in chosen:
        n = count or VILLAGERS.get(job, DEFAULT_VILLAGERS)
        kind = "wandering_trader" if job == "wandering_trader" else "villager_v2"
        summon = (
            "/summon wandering_trader 2.5 198 0.5" if job == "wandering_trader"
            else f"/summon villager 2.5 198 0.5 0 0 minecraft:become_{job}"
        )
        steps = []
        for _ in range(n):
            steps += [
                {"command": summon},
                {"wait": "1s"},
                {"interact": f"minecraft:{kind}"},
                {"wait": "500ms"},
                {"close": True},
                {"command": f"/kill @e[type={kind}]"},
                {"wait": "300ms"},
            ]
        suite["harnesses"].append({
            "name": job.replace("_", "-"),
            "domain": "echanges",
            "description": f"Offres de {n} villageois ({job}), écran d'échange ouvert une fois chacun.",
            "steps": steps,
            "settle": "1s",
            "compare": [{"label": f"{job} : offres", "loot": {"draws": n, "origin": [0, 0, 0], "trades": True}}],
        })
    TRADES_HARNESS.write_text(json.dumps(suite, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"{TRADES_HARNESS.relative_to(ROOT)} : {len(chosen)} métiers")


def report(folder: Path):
    verdicts = []
    for path in sorted(folder.glob("butin-*/verdicts.json")):
        verdicts += json.loads(path.read_text(encoding="utf-8"))
    by_name = {harness_name(t): t for t in tables()}
    out = {}
    for v in verdicts:
        table = by_name.get(v["Name"])
        if table and v["Suite"].startswith("butin-"):
            # Écarts sans le libellé de la comparaison (`<table> : butin : `), repris par l'inventaire.
            # Un harnais réussi n'a pas d'écart : `Diffs` vaut null (tranche vide de Go).
            diffs = [d.split(" : butin : ", 1)[-1] for d in v["Diffs"] or []] + ([v["Error"]] if v.get("Error") else [])
            out[table] = {"harness": v["Name"], "passed": v["Pass"], "diffs": diffs}
    # Les tables d'une passe partielle s'ajoutent à celles du relevé précédent.
    old = json.loads(VERDICTS.read_text(encoding="utf-8")) if VERDICTS.exists() else {}
    merged = dict(sorted((old | out).items()))
    VERDICTS.write_text(json.dumps(merged, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    passed = sum(v["passed"] for v in merged.values())
    print(f"{VERDICTS.relative_to(ROOT)} : {passed} tables conformes sur {len(merged)} ({len(out)} lues dans cette passe)")
    trades_path = folder / "echanges" / "verdicts.json"
    if trades_path.exists():
        trades = {}
        for v in json.loads(trades_path.read_text(encoding="utf-8")):
            job = v["Name"].replace("-", "_")
            if job in TRADE_TABLES:
                diffs = [d.split(" : offres : ", 1)[-1] for d in v["Diffs"] or []] + ([v["Error"]] if v.get("Error") else [])
                trades[f"economy_trades/{TRADE_TABLES[job]}_trades"] = {
                    "harness": v["Name"], "passed": v["Pass"], "diffs": diffs}
        TRADE_VERDICTS.write_text(json.dumps(dict(sorted(trades.items())), ensure_ascii=False, indent=1) + "\n",
                                  encoding="utf-8", newline="\n")
        passed = sum(v["passed"] for v in trades.values())
        print(f"{TRADE_VERDICTS.relative_to(ROOT)} : {passed} tables d'échange conformes sur {len(trades)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    b.add_argument("--tables", default="", help="tables à garder, séparées par des virgules")
    b.add_argument("--draws", type=int, default=DRAWS)
    t = sub.add_parser("build-trades")
    t.add_argument("--professions", default="", help="métiers à garder, séparés par des virgules")
    t.add_argument("--villagers", type=int, default=None)
    r = sub.add_parser("report")
    r.add_argument("folder", nargs="?", type=Path, default=ROOT / "run/parity/results")
    r.add_argument("--fresh", action="store_true", help="ne pas garder les tables du relevé précédent")
    args = parser.parse_args()
    if args.cmd == "build":
        build([t for t in args.tables.split(",") if t], args.draws)
    elif args.cmd == "build-trades":
        build_trades([p for p in args.professions.split(",") if p], args.villagers)
    else:
        if args.fresh and VERDICTS.exists():
            VERDICTS.unlink()
        report(args.folder)


if __name__ == "__main__":
    main()
