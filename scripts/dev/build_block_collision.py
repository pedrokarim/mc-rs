"""Construit `crates/mc-rs-server/data/block_collision.json` : boîtes de collision de BDS, par état de la palette.

Source : le dump de BDS d'Allay (`.reference/Allay/data/resources/block_states.json`, champ `collisionShape`),
apparié à la palette de mc-rs par hash d'état puis sans les propriétés de voisinage (`bds_palette.dump_entries`).
Une forme est une liste de boîtes `[minX, minY, minZ, maxX, maxY, maxZ]` en coordonnées du bloc. BDS donne la
forme de l'état seul : les blocs qui se relient à leurs voisins (barrières, vitres, murs) ont la forme de l'état
sans voisins.

Sert au lancer de rayon des projectiles (PMMP `Projectile::move` → `Block::calculateIntercept`).

Format : `shapes`, les formes distinctes (la première est la forme vide) ; `state_shapes`, intervalles
`[premier, dernier, indice de forme]` de runtime IDs (inclus), forme vide par défaut.

Usage :
    python scripts/dev/build_block_collision.py
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bds_palette  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "block_collision.json"


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    palette = bds_palette.load_palette()
    entries = bds_palette.dump_entries(palette)
    missing = sorted({p["name"] for p, a in zip(palette, entries) if a is None})
    if missing:
        # shortcut: blocs absents du dump d'Allay (1.26.60 : disc_press, ice_crystal, icicle, expérimentaux) laissés
        # sans collision, à refaire quand Allay publiera un dump de BDS de la version de la palette.
        print(f"absents du dump d'Allay, sans collision : {missing}")
    allay = [a or {"collisionShape": []} for a in entries]

    shapes: list[list[list[float]]] = [[]]
    index: dict[str, int] = {"[]": 0}
    state_shapes: list[list[int]] = []
    for i, a in enumerate(allay):
        key = json.dumps(a["collisionShape"])
        if key not in index:
            index[key] = len(shapes)
            shapes.append(a["collisionShape"])
        shape = index[key]
        if shape == 0:
            continue
        if state_shapes and state_shapes[-1][1] == i - 1 and state_shapes[-1][2] == shape:
            state_shapes[-1][1] = i
        else:
            state_shapes.append([i, i, shape])

    data = {
        "source": "BDS, dump d'Allay (data/resources/block_states.json), scripts/dev/build_block_collision.py",
        "state_count": len(palette),
        "shapes": shapes,
        "state_shapes": state_shapes,
    }
    OUT.write_text(json.dumps(data, separators=(",", ":")) + "\n", encoding="utf-8")
    print(f"{OUT} : {len(shapes)} formes, {len(state_shapes)} intervalles")


main()
