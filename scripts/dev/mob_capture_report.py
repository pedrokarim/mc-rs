"""Bilan des scénarios de mobs joués par `bds-capture scenario`, sur BDS ou sur mc-rs.

Les captures sont décodées avant (`bds-capture decode -typed -in <préfixe>_s2c.bin -out <préfixe>_s2c.jsonl`) ;
le préfixe est celui donné à `scenario -out`, qui a aussi écrit `<préfixe>_marks.txt`.

usage :
  python scripts/dev/mob_capture_report.py moves <préfixe>...   scénario mobs_movement.json ou mobs_step.json
  python scripts/dev/mob_capture_report.py spawn <préfixe>...   scénario mobs_spawn.json

`moves` donne, pour chaque étape, le nombre de paquets de mouvement par seconde et par mob, les types de
paquets reçus pour ce mob (« regard seul » : MoveActorDelta sans position, la tête tourne), la vitesse horizontale sur des fenêtres d'une seconde (médiane et maximum), et la
trajectoire tick par tick autour du premier déplacement (recul, chute, marche).

`spawn` regroupe les AddActor arrivés à moins d'un bloc et de 200 ms d'écart (un groupe = un tirage du
spawner, BDS fait apparaître tout un troupeau au même point), à moins de 47 blocs du joueur, et les compte par
étape (nuit, jour), par minute, par espèce et par place : surface si le point est à moins de 8 blocs sous le
joueur, grotte au-delà (le scénario place le joueur à la surface).
"""
import json
import math
import sys
from collections import Counter, defaultdict

# Mob suivi par étape du scénario mobs_movement.json / mobs_step.json.
PHASE_MOB = {
    "cow_wander": "cow",
    "kb_cow": "cow",
    "cow_fall": "cow",
    "kb_zombie": "zombie",
    "zombie_step": "zombie",
    "slab": "zombie",
    "carpet": "zombie",
    "creeper": "creeper",
    "distances": "cow",
}
TRAJECTORY_PHASES = {"kb_cow", "kb_zombie", "cow_fall", "zombie_step", "slab", "carpet"}
HERD_WINDOW_MS = 200
# mc-rs envoie l'AddActor d'un mob après son premier pas de physique : les membres d'un groupe arrivent à
# quelques dixièmes de bloc les uns des autres.
HERD_RADIUS = 1.0
SPAWN_RADIUS = 47
CAVE_DEPTH = 8


def load(prefix):
    marks = []
    with open(prefix + "_marks.txt", encoding="utf-8") as f:
        for line in f:
            ms, label = line.rstrip("\n").split("\t", 1)
            marks.append((int(ms), label.strip()))
    with open(prefix + "_s2c.jsonl", encoding="utf-8") as f:
        packets = [json.loads(line) for line in f]
    return marks, packets


def phase_at(marks, ms):
    current = None
    for m, label in marks:
        if ms >= m:
            current = label
    return current


def tracks(marks, packets):
    """Positions successives du mob suivi dans chaque étape, et paquets reçus pour lui."""
    kinds, positions = {}, {}
    out = defaultdict(list)
    counts = defaultdict(Counter)
    for d in packets:
        name, p = d["name"], d.get("packet") or {}
        phase = phase_at(marks, d["ms"])
        if name == "AddActor":
            kinds[p["EntityRuntimeID"]] = p["EntityType"].split(":")[1]
            positions[p["EntityRuntimeID"]] = list(p["Position"])
        rid = p.get("EntityRuntimeID")
        followed = phase in PHASE_MOB and kinds.get(rid) == PHASE_MOB[phase]
        if followed:
            counts[phase][name] += 1
            # Regard seul : MoveActorDelta sans position, avec un angle (tête qui tourne au repos).
            if name == "MoveActorDelta" and not any(p[k]["set"] for k in ("PositionX", "PositionY", "PositionZ")):
                counts[phase]["regard seul"] += 1
        if name in ("MoveActorDelta", "MoveActorAbsolute") and rid in kinds:
            q = positions[rid]
            if name == "MoveActorDelta":
                for i, key in enumerate(("PositionX", "PositionY", "PositionZ")):
                    if p[key]["set"]:
                        q[i] = p[key]["val"]
            else:
                q[:] = p["Position"]
            if followed:
                out[(phase, rid)].append((d["ms"], list(q)))
    return out, counts


def moves(prefix):
    marks, packets = load(prefix)
    out, counts = tracks(marks, packets)
    print(f"=== {prefix}")
    seen = set()
    for (phase, _rid), seq in out.items():
        if phase in seen:
            continue
        seen.add(phase)
        duration = (seq[-1][0] - seq[0][0]) / 1000 or 1
        speeds = []
        j = 0
        for i in range(len(seq)):
            while seq[i][0] - seq[j][0] > 1000:
                j += 1
            if seq[i][0] - seq[j][0] >= 900:
                a, b = seq[j][1], seq[i][1]
                speeds.append(math.hypot(b[0] - a[0], b[2] - a[2]) / ((seq[i][0] - seq[j][0]) / 1000))
        ys = [q[1] for _, q in seq]
        print(f"{phase:12s} paquets/s {len(seq) / duration:5.1f}  types {dict(counts[phase])}")
        if speeds:
            speeds.sort()
            print(
                f"{'':12s} vitesse sur 1 s : médiane {speeds[len(speeds) // 2]:.2f} max {speeds[-1]:.2f} blocs/s ;"
                f" y de {min(ys):.2f} à {max(ys):.2f}"
            )
        if phase in TRAJECTORY_PHASES:
            k = next((i for i in range(1, len(seq)) if seq[i][1] != seq[i - 1][1]), None)
            if k:
                points = seq[k - 1 : k + 14]
                origin_ms, origin = points[0]
                print(
                    f"{'':12s} "
                    + " ".join(f"({q[0] - origin[0]:+.2f},{q[1] - origin[1]:+.2f})@{t - origin_ms}" for t, q in points)
                )


def spawn(prefix):
    marks, packets = load(prefix)
    # Position du joueur au début de la première étape : dernier MovePlayer reçu avant elle (spreadplayers
    # le pose en altitude, puis à terre).
    start = marks[0][0] if marks else float("inf")
    player = None
    for d in packets:
        if d["ms"] >= start:
            break
        if d["name"] == "MovePlayer":
            player = d["packet"]["Position"]
    if player is None:
        print(f"=== {prefix} : aucun MovePlayer, position du joueur inconnue")
        return
    herds = []
    for d in packets:
        if d["name"] != "AddActor":
            continue
        p = d["packet"]
        q = p["Position"]
        if math.dist(q, player) > SPAWN_RADIUS:
            continue
        kind = p["EntityType"].split(":")[1]
        same = next(
            (
                h
                for h in reversed(herds)
                if d["ms"] - h["ms"] < HERD_WINDOW_MS and math.dist(h["pos"], q) <= HERD_RADIUS
            ),
            None,
        )
        if same is not None:
            same["n"] += 1
            continue
        herds.append(
            {
                "pos": q,
                "ms": d["ms"],
                "n": 1,
                "kind": kind,
                "dy": q[1] - player[1],
                "phase": phase_at(marks, d["ms"]),
            }
        )
    print(f"=== {prefix}")
    for phase in ("night", "day"):
        selected = [h for h in herds if h["phase"] == phase]
        if not selected:
            continue
        start = next(m for m, label in marks if label == phase)
        print(f"{phase} : {len(selected)} groupes, {sum(h['n'] for h in selected)} mobs")
        per_minute = Counter((h["ms"] - start) // 60000 for h in selected)
        print("  groupes par minute :", [per_minute[i] for i in range(10)])
        for place, group in (
            ("surface", [h for h in selected if h["dy"] > -CAVE_DEPTH]),
            ("grotte", [h for h in selected if h["dy"] <= -CAVE_DEPTH]),
        ):
            by_kind = defaultdict(lambda: [0, 0])
            for h in group:
                by_kind[h["kind"]][0] += 1
                by_kind[h["kind"]][1] += h["n"]
            detail = ", ".join(f"{k} {g}/{n}" for k, (g, n) in sorted(by_kind.items()))
            print(f"  {place} : {len(group)} groupes (espèce groupes/mobs) {detail}")


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ("moves", "spawn"):
        print(__doc__)
        return 2
    report = moves if sys.argv[1] == "moves" else spawn
    for prefix in sys.argv[2:]:
        report(prefix)
    return 0


if __name__ == "__main__":
    sys.exit(main())
