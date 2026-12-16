"""Recense les paquets que BDS envoie au banc de parité, pour l'inventaire.

usage :
  python scripts/dev/inventory/bds_packets.py

Lit les relevés de BDS gardés par le banc (`run/parity/bds-cache/<suite>/<clé>.bin`, paquets envoyés par le
serveur au bot : en-tête de 16 octets, temps, identifiant, taille, puis le paquet) et écrit, pour chaque
identifiant, le nombre de paquets et les suites où il apparaît dans `dev-docs/inventaire/paquets-bds.json`.
`build_inventory.py` lit ce fichier : un paquet que mc-rs ne gère pas et que BDS envoie en jeu normal est
« absent », pas « à évaluer ».

Le cache garde un relevé par version des harnais d'une suite (la clé en dépend) : seul le plus récent de chaque suite
est lu (`saved` de son `.json`), les anciens peuvent porter des paquets que le banc ne relève plus. À relancer après
une passe du banc, puis commiter le fichier avec l'inventaire.
"""

import datetime
import glob
import json
import os
import struct
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
CACHE = os.path.join(ROOT, "run", "parity", "bds-cache")
OUT = os.path.join(ROOT, "dev-docs", "inventaire", "paquets-bds.json")
HEADER = struct.Struct("<QII")


def latest_records():
    """Relevé le plus récent de chaque suite."""
    latest = {}
    for path in glob.glob(os.path.join(CACHE, "*", "*.bin")):
        suite = os.path.basename(os.path.dirname(path))
        try:
            with open(path[: -len(".bin")] + ".json", encoding="utf-8") as f:
                saved = json.load(f).get("saved", "")
        except (OSError, ValueError):
            saved = ""
        if suite not in latest or saved > latest[suite][0]:
            latest[suite] = (saved, path)
    return sorted(path for _, path in latest.values())


def census():
    counts = {}
    for path in latest_records():
        suite = os.path.basename(os.path.dirname(path))
        data = open(path, "rb").read()
        offset = 0
        while offset + HEADER.size <= len(data):
            _, packet_id, size = HEADER.unpack_from(data, offset)
            offset += HEADER.size + size
            entry = counts.setdefault(packet_id, {"count": 0, "suites": set()})
            entry["count"] += 1
            entry["suites"].add(suite)
    return counts


def main():
    counts = census()
    if not counts:
        sys.exit(f"aucun relevé de BDS dans {CACHE} : lancer le banc d'abord")
    suites = sorted({s for e in counts.values() for s in e["suites"]})
    out = {
        "date": datetime.date.today().isoformat(),
        "source": "run/parity/bds-cache, relevé le plus récent de chaque suite, paquets envoyés par BDS au bot du banc",
        "suites": suites,
        "packets": {
            str(packet_id): {"count": e["count"], "suites": sorted(e["suites"])}
            for packet_id, e in sorted(counts.items())
        },
    }
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, indent=1)
        f.write("\n")
    print(f"{len(counts)} identifiants de paquets, {len(suites)} suites -> {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
