"""Tables d'échange des villageois, écrites dans `crates/mc-rs-server/data/trading.json`.

BDS 1.26.70.3 range ses tables d'échange dans une archive (`behavior_packs/vanilla_*/__brarchive`) ; le dépôt
bedrock-samples de Mojang, au tag de la même version (`v1.26.70.3`), en donne la copie lisible :
`behavior_pack/trading/<métier>_trades.json` (ancien villageois) et `trading/economy_trades/*.json` (villageois
actuel et marchand ambulant). Clé : chemin relatif sans `.json` (`economy_trades/librarian_trades`).

Usage : `python scripts/dev/build_trading.py [--samples .reference/bedrock-samples]`.
"""

import argparse
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "trading.json"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--samples", type=Path, default=ROOT / ".reference" / "bedrock-samples")
    args = parser.parse_args()
    tag = subprocess.run(
        ["git", "-C", str(args.samples), "describe", "--tags", "--exact-match"], capture_output=True, text=True
    ).stdout.strip()
    print(f"bedrock-samples : {tag or 'hors tag'}")
    base = args.samples / "behavior_pack" / "trading"
    tables = {}
    for path in sorted(base.rglob("*.json")):
        text = re.sub(r"^\s*//.*$", "", path.read_text(encoding="utf-8-sig"), flags=re.M)
        tables[path.relative_to(base).as_posix().removesuffix(".json")] = json.loads(text)
    # Ordre des clés du fichier existant gardé, tables nouvelles à la suite : le diff ne montre que les changements.
    old = json.loads(OUT.read_text(encoding="utf-8")) if OUT.exists() else {}
    ordered = {k: tables[k] for k in old if k in tables} | {k: v for k, v in tables.items() if k not in old}
    OUT.write_text(json.dumps(ordered, ensure_ascii=False, separators=(",", ":")), encoding="utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)} : {len(tables)} tables, nouvelles : {sorted(set(tables) - set(old))}")


if __name__ == "__main__":
    main()
