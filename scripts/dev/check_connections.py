"""Lit l'enregistrement du scénario des connexions entre blocs voisins (`bds-capture connections`) et compare deux
enregistrements (BDS et mc-rs).

Pour chaque position touchée par le scénario (hors préparation du terrain), garde le dernier état reçu sur la
première couche, relatif à l'origine du scénario (événement `origin`, sinon déduite du mur de l'étape
`fence_wall`, posé en (x0, pieds, z0 - 6)). Les runtime IDs sont lus comme indices de la palette de mc-rs, ou
comme hashs d'états (BDS, `blockNetworkIdsAreHashes`).

Usage :
  python scripts/dev/check_connections.py <enregistrement.jsonl>             affiche les états finaux par étape
  python scripts/dev/check_connections.py <bds.jsonl> <mc-rs.jsonl>          compare ; code de sortie 1 si écart
"""

import json
import sys

from bds_palette import load_palette


def values(state: dict) -> dict:
    return {k: v[1] if isinstance(v, tuple) else v for k, v in state["states"].items()}


def describe(state: dict) -> str:
    props = ",".join(f"{k.removeprefix('minecraft:')}={v}" for k, v in sorted(values(state).items()))
    return f"{state['name'].removeprefix('minecraft:')}[{props}]"


def final_states(path: str) -> tuple[dict, dict]:
    """Dernier état de chaque position relative, et étape du premier changement de cette position."""
    states = load_palette()
    events = [json.loads(line) for line in open(path, encoding="utf-8")]
    blocks = [ev for ev in events if ev["kind"] == "block" and ev.get("layer", 0) == 0]
    if any(ev["runtime_id"] >= len(states) for ev in blocks):
        palette = {s["hash"] & 0xFFFFFFFF: s for s in states}
    else:
        palette = dict(enumerate(states))
    origin = next(((ev["x"], ev["y"], ev["z"]) for ev in events if ev["kind"] == "origin"), None)
    if origin is None:
        wall = next(ev for ev in blocks if ev["step"] == "fence_wall")
        origin = (wall["x"], wall["y"], wall["z"] + 6)
    final: dict = {}
    first_step: dict = {}
    for ev in blocks:
        if ev["step"] in ("spawn", "setup"):
            continue
        pos = (ev["x"] - origin[0], ev["y"] - origin[1], ev["z"] - origin[2])
        state = palette.get(ev["runtime_id"])
        final[pos] = describe(state) if state else f"?{ev['runtime_id']}"
        first_step.setdefault(pos, ev["step"])
    return final, first_step


def raw(path: str, step: str) -> None:
    """Tous les blocs et sons reçus pendant une étape, dans l'ordre."""
    states = load_palette()
    events = [json.loads(line) for line in open(path, encoding="utf-8")]
    big = any(ev["kind"] == "block" and ev["runtime_id"] >= len(states) for ev in events)
    palette = {s["hash"] & 0xFFFFFFFF: s for s in states} if big else dict(enumerate(states))
    for ev in events:
        if ev["step"] != step:
            continue
        where = f"{ev['t']:>6} ms ({ev['x']}, {ev['y']}, {ev['z']})"
        if ev["kind"] == "block":
            state = palette.get(ev["runtime_id"])
            print(f"{where} couche {ev.get('layer', 0)} {describe(state) if state else ev['runtime_id']}")
        elif ev["kind"] == "sound":
            print(f"{where} son {ev['sound']}")


def main(args: list[str]) -> int:
    if args[0] == "--raw":
        raw(args[1], args[2])
        return 0
    first, steps = final_states(args[0])
    if len(args) == 1:
        by_step: dict = {}
        for pos, step in steps.items():
            by_step.setdefault(step, []).append(pos)
        for step, positions in by_step.items():
            print(f"== {step}")
            for pos in sorted(positions):
                print(f"  {pos} {first[pos]}")
        return 0
    second, _ = final_states(args[1])
    # Une position reçue d'un seul serveur n'est pas un écart : BDS renvoie après chaque clic le bloc cliqué et
    # ses voisins, même inchangés.
    common = set(first) & set(second)
    differences = 0
    for pos in sorted(common, key=lambda p: (steps.get(p, ""), p)):
        if first[pos] != second[pos]:
            differences += 1
            print(f"{steps.get(pos, '?'):18} {pos}\n  1 : {first[pos]}\n  2 : {second[pos]}")
    print(f"{differences} écart(s) sur {len(common)} positions reçues des deux serveurs")
    for label, only in (("1", set(first) - set(second)), ("2", set(second) - set(first))):
        if only:
            print(f"reçues seulement de {label} : {len(only)} ({', '.join(sorted({first.get(p, second.get(p)) for p in only}))})")
    return 1 if differences else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
