"""Construit `crates/mc-rs-server/data/block_physics.json` : propriétés physiques de BDS, par état de la palette.

Source : le dump de BDS d'Allay (`.reference/Allay/data/resources/block_states.json`), rattaché à chaque état de
la palette de mc-rs par son hash réseau (`bds_palette.dump_entries`). Un bloc absent du dump (bloc plus récent)
n'a ni appui, ni collision, ni inflammabilité, ni lumière.

- `support` : appui offert par chaque face, déduit des boîtes de collision (`collisionShape`), comme PMMP
  `Block::getSupportType` (`SupportType`) le code bloc par bloc. Pour chaque face, les boîtes qui touchent le
  plan de la face sont projetées sur une grille de 16 × 16 pixels : bit 4 « pleine » (toute la face couverte),
  bit 1 « centre » (carré des pixels 7 et 8, vanilla `CENTER_SUPPORT_SHAPE`), bit 2 « bord » (anneau des deux
  pixels du bord, vanilla `RIGID_SUPPORT_SHAPE`). Un code par état : six chiffres dans l'ordre des faces de PMMP
  (bas, haut, nord, sud, ouest, est).
- `fire` : `burnOdds` (PMMP `getFlammability`) et `flameOdds` (PMMP `getFlameEncouragement`), écrits `b,f`.
- `light_dampening`, `light_emission` : lumière filtrée et émise (0 à 15), valeurs non nulles seulement.
- `collision` : états qui ont une boîte de collision (base de PMMP `isSolid`, voir `physics::is_solid`).

Format : runtime IDs en intervalles `[premier, dernier]` (inclus).

Usage :
    python scripts/dev/build_block_physics.py
    MCRS_REFERENCE=<dépôt principal>/.reference python scripts/dev/build_block_physics.py   # depuis un worktree
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bds_palette import dump_entries, load_palette  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "crates" / "mc-rs-server" / "data" / "block_physics.json"
EPS = 1e-4


def ranges(ids: list[int]) -> list[list[int]]:
    out: list[list[int]] = []
    for i in sorted(ids):
        if out and out[-1][1] == i - 1:
            out[-1][1] = i
        else:
            out.append([i, i])
    return out


# Faces de PMMP : (axe de la normale, côté positif). Axes : 0 = x, 1 = y, 2 = z.
FACES = [(1, False), (1, True), (2, False), (2, True), (0, False), (0, True)]


def face_code(boxes: list[list[float]], axis: int, positive: bool) -> int:
    """Appui offert par une face : bits 1 centre, 2 bord, 4 pleine."""
    plane = [a for a in range(3) if a != axis]
    covered = [[False] * 16 for _ in range(16)]
    for box in boxes:
        lo = box[axis]
        hi = box[axis + 3]
        touches = hi >= 1 - EPS if positive else lo <= EPS
        if not touches:
            continue
        a0, a1 = box[plane[0]], box[plane[0] + 3]
        b0, b1 = box[plane[1]], box[plane[1] + 3]
        for i in range(16):
            ca = (i + 0.5) / 16
            if not (a0 - EPS <= ca <= a1 + EPS):
                continue
            for j in range(16):
                cb = (j + 0.5) / 16
                if b0 - EPS <= cb <= b1 + EPS:
                    covered[i][j] = True
    full = all(all(row) for row in covered)
    center = all(covered[i][j] for i in (7, 8) for j in (7, 8))
    edge = all(covered[i][j] for i in range(16) for j in range(16) if i < 2 or i > 13 or j < 2 or j > 13)
    return (1 if center or full else 0) | (2 if edge or full else 0) | (4 if full else 0)


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    palette = load_palette()
    entries = dump_entries(palette)
    missing = sorted({p["name"] for p, a in zip(palette, entries) if a is None})
    if missing:
        # shortcut: blocs absents du dump d'Allay laissés sans propriétés physiques, à refaire quand Allay publiera
        # un dump de BDS de la version de la palette
        print(f"absents du dump d'Allay, sans propriétés : {missing}")
    empty = {"collisionShape": [], "burnOdds": 0, "flameOdds": 0, "lightDampening": 0, "lightEmission": 0}
    allay = [a or empty for a in entries]

    support: dict[str, list[int]] = {}
    fire: dict[str, list[int]] = {}
    dampening: dict[str, list[int]] = {}
    emission: dict[str, list[int]] = {}
    collision: list[int] = []
    for i, a in enumerate(allay):
        boxes = a["collisionShape"]
        code = "".join(str(face_code(boxes, axis, pos)) for axis, pos in FACES)
        if code != "000000":
            support.setdefault(code, []).append(i)
        if a["burnOdds"] or a["flameOdds"]:
            fire.setdefault(f"{a['burnOdds']},{a['flameOdds']}", []).append(i)
        if a["lightDampening"]:
            dampening.setdefault(str(a["lightDampening"]), []).append(i)
        if boxes:
            collision.append(i)
        if a["lightEmission"]:
            emission.setdefault(str(a["lightEmission"]), []).append(i)

    data = {
        "source": "BDS, dump d'Allay (data/resources/block_states.json), scripts/dev/build_block_physics.py",
        "state_count": len(palette),
        "support": {k: ranges(v) for k, v in sorted(support.items())},
        "fire": {k: ranges(v) for k, v in sorted(fire.items())},
        "light_dampening": {k: ranges(v) for k, v in sorted(dampening.items())},
        "light_emission": {k: ranges(v) for k, v in sorted(emission.items())},
        "collision": ranges(collision),
    }
    OUT.write_text(json.dumps(data, separators=(",", ":")) + "\n", encoding="utf-8")
    full = sum(b - a + 1 for a, b in data["support"].get("777777", []))
    print(f"{OUT} : {len(support)} codes d'appui ({full} états pleins), {len(fire)} couples feu, "
          f"{sum(len(v) for v in emission.values())} états lumineux")


main()
