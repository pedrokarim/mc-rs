"""Réaction de chaque bloc à un piston, relevée sur BDS : écrit `crates/mc-rs-server/data/piston_reactions.json`.

Relevé : `bds-capture scenario` avec un scénario qui pose, pour chaque type de bloc, un piston collant tourné vers
l'est (`facing_direction` 4) et le bloc devant lui, alimente tous les pistons (marque `power`), puis les coupe
(marque `unpower`). Le plan (`name`, `x`, `z` du piston, `y` facultatif, -60 par défaut) est un JSON à part.

    python scripts/dev/build_piston_reactions.py <capture_s2c.jsonl> <plan.json> [<capture> <plan> ...]

Plusieurs relevés se complètent : un bloc classé par un relevé suivant (posé avec un appui, ou en l'air pour le
slime et le miel qui collent au sol) remplace son classement précédent. Relevés faits pour mc-rs, dans l'ordre :
tous les blocs ; boutons, blocs muraux et plantes posés avec un appui ; slime et miel en l'air.

Lecture du block entity `PistonArm` de chaque piston :
- `State` 1 avec le bloc dans `AttachedBlocks` : poussé ; dans `BreakBlocks` : cassé ; ni l'un ni l'autre :
  remplacé (le bloc poussé prend sa place, comme l'air) ;
- pas de `State` 1 : le bloc ne bouge pas et bloque le piston ;
- au retrait (`State` 3), un bloc poussé absent de `AttachedBlocks` n'est pas tiré par le piston collant.

Un bloc qui n'est plus là au moment d'alimenter les pistons (tombé faute d'appui, refusé par `/setblock`) n'est pas
classé et garde la réaction par défaut (poussé et tiré).
"""

import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bds_palette import load_palette  # noqa: E402


def unwrap(v):
    if isinstance(v, dict) and len(v) == 1:
        k, x = next(iter(v.items()))
        if k in ("int", "byte", "short", "long", "float", "double", "string"):
            return x
        if k in ("list", "compound"):
            return unwrap(x)
    if isinstance(v, dict):
        return {k: unwrap(x) for k, x in v.items()}
    if isinstance(v, list):
        return [unwrap(x) for x in v]
    return v


def triples(flat):
    return {tuple(flat[i : i + 3]) for i in range(0, len(flat) - 2, 3)}


def classify(capture, plan_path, by_hash):
    """Classement des blocs d'un relevé : nom -> réaction (`normal` pour poussé et tiré)."""
    marks = {}
    for line in open(capture.replace("_s2c.jsonl", "_marks.txt"), encoding="utf-8"):
        ms, name = line.rstrip("\n").split("\t")
        marks[name] = int(ms)
    before = {}  # position -> nom du bloc avant `power`
    arms = {}  # position du piston -> liste de (ms, nbt)
    for line in open(capture, encoding="utf-8"):
        d = json.loads(line)
        ms, name, p = d["ms"], d["name"], d["packet"]
        if name == "UpdateBlock" and ms < marks["power"]:
            if unwrap(p["Layer"]) == 0:
                before[tuple(unwrap(p["Position"]))] = by_hash.get(unwrap(p["NewBlockRuntimeID"]))
        elif name == "UpdateSubChunkBlocks" and ms < marks["power"]:
            for e in unwrap(p.get("Blocks") or []):
                before[tuple(e["BlockPos"])] = by_hash.get(e["BlockRuntimeID"])
        elif name == "BlockActorData" and ms >= marks["power"]:
            nbt = unwrap(p["NBTData"])
            if nbt.get("id") == "PistonArm":
                arms.setdefault(tuple(unwrap(p["Position"])), []).append(nbt)

    found = {}
    for entry in json.load(open(plan_path, encoding="utf-8")):
        x, y, z, block = entry["x"], entry.get("y", -60), entry["z"], entry["name"]
        front, beyond = (x + 1, y, z), (x + 2, y, z)
        if before.get(front) != block:
            continue
        history = arms.get((x, y, z), [])
        extend = next((n for n in history if n.get("State") == 1), None)
        retract = next((n for n in history if n.get("State") == 3), None)
        if extend is None:
            found[block] = "immovable"
        elif front in triples(extend.get("BreakBlocks") or []):
            found[block] = "break"
        elif front not in triples(extend.get("AttachedBlocks") or []):
            found[block] = "replaced"
        elif retract is not None and beyond not in triples(retract.get("AttachedBlocks") or []):
            found[block] = "push_only"
        else:
            found[block] = "normal"
    return found


def main():
    args = sys.argv[1:]
    by_hash = {s["hash"] & 0xFFFFFFFF: s["name"].removeprefix("minecraft:") for s in load_palette()}
    found = {}
    for capture, plan_path in zip(args[0::2], args[1::2]):
        found.update(classify(capture, plan_path, by_hash))
    out_path = os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "mc-rs-server", "data",
        "piston_reactions.json",
    )
    reactions = {"break": [], "immovable": [], "push_only": [], "replaced": []}
    for block, reaction in sorted(found.items()):
        if reaction in reactions:
            reactions[reaction].append(block)
    data = {
        "source": "BDS 1.26.66.1, piston collant tourné vers l'est, scripts/dev/build_piston_reactions.py",
        **reactions,
    }
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, indent=1, ensure_ascii=False)
        f.write("\n")
    summary = {k: len(v) for k, v in reactions.items()}
    summary["normal"] = sum(1 for r in found.values() if r == "normal")
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
