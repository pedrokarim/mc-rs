"""Compare un scénario de redstone joué sur BDS et sur mc-rs (`bds-capture scenario`, captures décodées en JSON
Lines par `bds-capture decode`).

Pour chaque étape (intervalle entre deux marques), garde, position par position, la suite des états reçus sur
la première couche (`UpdateBlock`, `UpdateSubChunkBlocks`), datée en ticks de jeu (50 ms par tick, arrondi) depuis le
premier changement d'une position reçue des deux serveurs ; seul le dernier état de chaque tick compte. Deux serveurs concordent sur une position quand ils envoient la même suite
d'états ; l'écart de date de chaque changement est signalé au-delà de `--tolerance` ticks (BDS reçoit les
commandes une par tick, mc-rs toutes à la fois : les dates des étapes de préparation, `--untimed`, ne sont pas
comparées).

Les runtime IDs sont des indices de la palette de mc-rs, ou des hashs d'états pour BDS
(`blockNetworkIdsAreHashes`).

Usage :
    python scripts/dev/compare_redstone_scenario.py <bds_prefixe> <mcrs_prefixe> [--tolerance 2] [--steps a,b]

où `<prefixe>_s2c.jsonl` et `<prefixe>_marks.txt` sont les fichiers produits par l'outil. Code de sortie 1 si
une position diffère.
"""

import argparse
import json
import sys

from bds_palette import load_palette


def unwrap(v):
    if isinstance(v, dict) and len(v) == 1:
        k, x = next(iter(v.items()))
        if k in ("int", "byte", "short", "long", "float", "double", "string", "list", "compound"):
            return unwrap(x)
    if isinstance(v, dict):
        return {k: unwrap(x) for k, x in v.items()}
    if isinstance(v, list):
        return [unwrap(x) for x in v]
    return v


def describe(state: dict) -> str:
    props = ",".join(
        f"{k.removeprefix('minecraft:')}={v[1] if isinstance(v, tuple) else v}"
        for k, v in sorted(state["states"].items())
    )
    return f"{state['name'].removeprefix('minecraft:')}[{props}]"


def timelines(prefix: str, states: list) -> dict:
    """Étape -> position -> liste de (tick, état)."""
    marks = []
    for line in open(prefix + "_marks.txt", encoding="utf-8"):
        ms, name = line.rstrip("\n").split("\t")
        marks.append((int(ms), name))
    events = []
    for line in open(prefix + "_s2c.jsonl", encoding="utf-8"):
        d = json.loads(line)
        p = d.get("packet") or {}
        if d["name"] == "UpdateBlock" and unwrap(p.get("Layer", 0)) == 0:
            events.append((d["ms"], tuple(unwrap(p["Position"])), unwrap(p["NewBlockRuntimeID"])))
        elif d["name"] == "UpdateSubChunkBlocks":
            for e in unwrap(p.get("Blocks") or []):
                events.append((d["ms"], tuple(e["BlockPos"]), e["BlockRuntimeID"]))
    hashed = any(rid >= len(states) for _, _, rid in events)
    palette = {s["hash"] & 0xFFFFFFFF: s for s in states} if hashed else dict(enumerate(states))
    out: dict = {}
    for i, (start, step) in enumerate(marks):
        end = marks[i + 1][0] if i + 1 < len(marks) else float("inf")
        inside = [e for e in events if start <= e[0] < end]
        if not inside:
            out[step] = {}
            continue
        first = inside[0][0]
        by_pos: dict = {}
        for ms, pos, rid in inside:
            state = palette.get(rid)
            name = describe(state) if state else f"?{rid}"
            tick = round((ms - first) / 50)
            seq = by_pos.setdefault(pos, [])
            # Le client ne voit que le dernier état d'un même tick (BDS envoie l'air puis le bloc mobile d'un
            # piston dans le même tick).
            if seq and seq[-1][0] == tick:
                seq.pop()
            if not seq or seq[-1][1] != name:
                seq.append((tick, name))
        out[step] = by_pos
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("bds")
    ap.add_argument("mcrs")
    ap.add_argument("--tolerance", type=int, default=2)
    ap.add_argument("--steps", default="")
    ap.add_argument("--untimed", default="setup", help="étapes dont les dates ne sont pas comparées")
    args = ap.parse_args()
    states = load_palette()
    ref = timelines(args.bds, states)
    got = timelines(args.mcrs, states)
    wanted = [s for s in args.steps.split(",") if s] or [s for s in ref if s in got]
    differences = 0
    late = 0
    for step in wanted:
        a, b = ref.get(step, {}), got.get(step, {})
        common = sorted(set(a) & set(b))
        print(f"== {step} : {len(common)} positions communes, {len(set(a) - set(b))} seulement BDS, "
              f"{len(set(b) - set(a))} seulement mc-rs")
        # Origine des dates : premier changement d'une position commune, sur chaque serveur (BDS peut encore
        # recevoir des commandes de l'étape précédente).
        za = min((a[p][0][0] for p in common), default=0)
        zb = min((b[p][0][0] for p in common), default=0)
        for pos in common:
            sa = [s for _, s in a[pos]]
            sb = [s for _, s in b[pos]]
            if sa != sb:
                differences += 1
                print(f"  {pos}\n    BDS   : {a[pos]}\n    mc-rs : {b[pos]}")
                continue
            if step in args.untimed.split(","):
                continue
            shifts = [(tb - zb) - (ta - za) for (ta, _), (tb, _) in zip(a[pos], b[pos])]
            if any(abs(d) > args.tolerance for d in shifts):
                late += 1
                print(f"  {pos} décalage {shifts} ticks\n    BDS   : {a[pos]}\n    mc-rs : {b[pos]}")
        for label, only, src in (("BDS", set(a) - set(b), a), ("mc-rs", set(b) - set(a), b)):
            for pos in sorted(only):
                print(f"  seulement {label} {pos} : {src[pos]}")
    print(f"{differences} position(s) aux états différents, {late} décalée(s) de plus de {args.tolerance} ticks")
    return 1 if differences else 0


if __name__ == "__main__":
    sys.exit(main())
