"""Table des tuiles neuves envoyées par BDS après un `/setblock` : `crates/mc-rs-server/data/command_tiles_bds.json`.

Lit les captures de BDS de la suite `blocs-tuiles` (chaque bloc de la palette posé par `/setblock` à son état par
défaut, voir `block_mass_suite.py`) : pour chaque bloc, le premier BlockActorData reçu dans sa case, sans la
position, `position` à faux quand BDS l'omet, et `again` (drapeaux de l'UpdateBlock) quand BDS renvoie le bloc et
la tuile au tick suivant, avec `again_nbt` si la tuile renvoyée diffère (juke-box). Lits, panneaux et étagères sont exclus : leur tuile vient de `block::bed`, `block::sign` et `block::shelf`.

  python scripts/dev/build_command_tiles.py [dossier des résultats de blocs-tuiles]
"""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "scripts/dev/bds_capture/harnesses/74-blocs-tuiles.json"
OUT = ROOT / "crates/mc-rs-server/data/command_tiles_bds.json"
DEFAULT_RESULTS = ROOT / "run/parity/results/blocs-tuiles"
OWN_TILES = ("bed", "_sign", "_shelf")


def setblock_cells(harness):
    """Case (x, z) → bloc, lue dans les étapes `/setblock x y z bloc` du harnais."""
    cells = {}
    for step in harness["steps"]:
        command = step.get("command", "")
        if command.startswith("/setblock "):
            _, x, _, z, block = command.split()[:5]
            cells[(int(x), int(z))] = block
    return cells


def main():
    results = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_RESULTS
    suite = json.loads(HARNESS.read_text(encoding="utf-8"))
    table = {}
    for harness in suite["harnesses"]:
        cells = setblock_cells(harness)
        capture = results / f"bds_{harness['name']}.jsonl"
        tiles, resent, positions, sent, first, again = {}, {}, {}, {}, {}, {}
        for line in capture.read_text(encoding="utf-8").splitlines():
            packet = json.loads(line)
            body = packet.get("packet")
            if body is None:
                continue
            position = body.get("Position")
            if not position:
                continue
            block = cells.get((position[0], position[2]))
            if block is None:
                continue
            if packet["name"] == "BlockActorData":
                nbt = dict(body["NBTData"]["compound"])
                positions.setdefault(block, "x" in nbt)
                for key in ("x", "y", "z"):
                    nbt.pop(key, None)
                if block in tiles:
                    resent.setdefault(block, {"compound": nbt})
                tiles.setdefault(block, {"compound": nbt})
            elif packet["name"] == "UpdateBlock":
                # Le premier UpdateBlock est la pose ; un second, au tick suivant, est le renvoi (drapeaux 19 pour le
                # feu de camp, 3 pour le lutrin et le juke-box).
                # Un bloc qui tombe faute d'appui (cadre, bannière murale) ou qui change d'état (coffre de l'épreuve)
                # n'est pas un renvoi : seul compte le même bloc, renvoyé tel quel.
                sent[block] = sent.get(block, 0) + 1
                name = body.get("NewBlockRuntimeID", "")
                if sent[block] == 2 and name.split("[")[0] == f"minecraft:{block}":
                    if first.get(block) == name:
                        again[block] = body.get("Flags")
                elif sent[block] == 1:
                    first[block] = name
        for block, nbt in tiles.items():
            if any(part in block for part in OWN_TILES):
                continue
            entry = {"nbt": nbt}
            if not positions.get(block, True):
                entry["position"] = False
            if block in again:
                entry["again"] = again[block]
                if resent.get(block, nbt) != nbt:
                    entry["again_nbt"] = resent[block]
            table[f"minecraft:{block}"] = entry
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(dict(sorted(table.items())), ensure_ascii=False, indent=1) + "\n")
    print(f"{OUT.relative_to(ROOT)} : {len(table)} blocs, {sum('again' in e for e in table.values())} renvoyés")


if __name__ == "__main__":
    main()
