"""Bilan des scénarios de mobs volants joués par `bds-capture scenario`, sur BDS ou sur mc-rs.

Les captures sont décodées avant (`bds-capture decode -typed -in <préfixe>_s2c.bin -out <préfixe>_s2c.jsonl`) ;
le préfixe est celui donné à `scenario -out`, qui a aussi écrit `<préfixe>_marks.txt`.

usage :
  python scripts/dev/flyers_report.py flights <préfixe>...   vols des perroquets sauvages (volants_parrot_flights.json)
  python scripts/dev/flyers_report.py track <préfixe> <type> [étiquette]   trajectoire d'un mob, tick par tick
  python scripts/dev/flyers_report.py distance <préfixe> <type>   distance au joueur (errance du vex)

`flights` découpe la trajectoire de chaque perroquet en vols : un vol commence quand les pieds quittent leur
altitude de repos de plus de 0,2 bloc et finit quand ils retrouvent une altitude stable pendant une seconde
(un silence d'une seconde entre deux paquets compte comme immobilité).
Il donne le délai entre l'apparition ou l'atterrissage et le décollage suivant, la durée et la portée des vols,
et l'altitude d'atterrissage (sur les feuilles d'un arbre ou au sol).
"""
import json
import math
import sys
from collections import defaultdict

LIFT = 0.2
STILL_MS = 1000


def load(prefix):
    marks = []
    with open(prefix + "_marks.txt", encoding="utf-8") as f:
        for line in f:
            ms, label = line.rstrip("\n").split("\t", 1)
            marks.append((int(ms), label.strip()))
    with open(prefix + "_s2c.jsonl", encoding="utf-8") as f:
        packets = [json.loads(line) for line in f]
    return marks, packets


def mark(marks, label):
    return next((ms for ms, name in marks if name == label), None)


def tracks(packets, kind):
    """Positions successives (pieds, comme dans AddActor) de chaque entité du type, et position du joueur."""
    kinds, positions = {}, {}
    out = defaultdict(list)
    player = []
    for d in packets:
        name, p = d["name"], d.get("packet") or {}
        if name == "AddActor":
            kinds[p["EntityRuntimeID"]] = p["EntityType"]
            positions[p["EntityRuntimeID"]] = list(p["Position"])
            if p["EntityType"].endswith(kind):
                out[p["EntityRuntimeID"]].append((d["ms"], list(p["Position"])))
            continue
        rid = p.get("EntityRuntimeID")
        if name == "MovePlayer" and rid == 1:
            player.append((d["ms"], list(p["Position"])))
        if name in ("MoveActorDelta", "MoveActorAbsolute") and rid in kinds:
            q = positions[rid]
            if name == "MoveActorDelta":
                for i, key in enumerate(("PositionX", "PositionY", "PositionZ")):
                    if p[key]["set"]:
                        q[i] = p[key]["val"]
            else:
                q[:] = p["Position"]
            if kinds[rid].endswith(kind):
                out[rid].append((d["ms"], list(q)))
    return out, player


def flights_of(seq):
    """Vols d'une trajectoire : (départ, fin, altitude de départ, altitude d'arrivée, portée horizontale)."""
    result = []
    rest = seq[0][1][1]
    i = 0
    while i < len(seq):
        ms, q = seq[i]
        if q[1] - rest > LIFT:
            start = i - 1 if i > 0 else i
            j = i
            # Fin : position inchangée (à 0,02 près) pendant STILL_MS.
            while j < len(seq) - 1:
                k = j
                while k < len(seq) - 1 and all(abs(seq[k + 1][1][a] - seq[j][1][a]) < 0.02 for a in range(3)):
                    k += 1
                # Sans paquet, l'entité n'a pas bougé : le silence jusqu'au paquet suivant compte comme immobilité
                # (mc-rs n'envoie rien pour un perroquet posé, BDS envoie ses rotations).
                end = seq[k + 1][0] if k < len(seq) - 1 else seq[k][0]
                if end - seq[j][0] >= STILL_MS or k == len(seq) - 1:
                    break
                j = k + 1
            a, b = seq[start][1], seq[j][1]
            result.append((seq[start][0], seq[j][0], a[1], b[1], math.hypot(b[0] - a[0], b[2] - a[2])))
            rest = b[1]
            i = j + 1
            continue
        if abs(q[1] - rest) > 0.02 and q[1] < rest:
            rest = q[1]
        i += 1
    return result


def flights(prefix):
    marks, packets = load(prefix)
    start, end = mark(marks, "start"), mark(marks, "end")
    out, _ = tracks(packets, "parrot")
    print(f"=== {prefix} : {len(out)} perroquets, {(end - start) / 1000:.0f} s")
    waits, durations, reaches, landings = [], [], [], []
    total = 0
    for rid, seq in sorted(out.items()):
        seq = [(ms, q) for ms, q in seq if ms <= end]
        spawn = seq[0]
        fl = flights_of(seq)
        total += len(fl)
        line = []
        previous_end = spawn[0]
        for t0, t1, y0, y1, reach in fl:
            waits.append((t0 - previous_end) / 1000)
            durations.append((t1 - t0) / 1000)
            reaches.append(reach)
            landings.append(round(y1, 2))
            line.append(f"{(t0 - start) / 1000:.1f}s+{(t1 - t0) / 1000:.1f}s/{reach:.1f}b->{y1:.2f}")
            previous_end = t1
        print(f"  {rid} à ({spawn[1][0]:.1f}, {spawn[1][2]:.1f}) : {len(fl)} vols  " + "  ".join(line))
    print(f"vols : {total}")
    if waits:
        ws = sorted(waits)
        print(f"attente avant un vol (s) : médiane {ws[len(ws) // 2]:.1f}, min {ws[0]:.1f}, max {ws[-1]:.1f}")
        print("  attentes : " + " ".join(f"{w:.1f}" for w in ws))
        ds = sorted(durations)
        print(f"durée (s) : médiane {ds[len(ds) // 2]:.1f}, max {ds[-1]:.1f} ; portée (blocs) : médiane "
              f"{sorted(reaches)[len(reaches) // 2]:.1f}, max {max(reaches):.1f}")
        hist = defaultdict(int)
        for y in landings:
            hist[y] += 1
        print("atterrissages (y) : " + ", ".join(f"{y}: {n}" for y, n in sorted(hist.items())))


def track(prefix, kind, label=None):
    marks, packets = load(prefix)
    out, _ = tracks(packets, kind)
    origin = mark(marks, label) if label else 0
    for rid, seq in out.items():
        print(f"--- {rid}")
        last = None
        for ms, q in seq:
            if ms < origin:
                continue
            step = math.dist(q, last) if last else 0
            print(f"{(ms - origin) / 1000:7.2f}  {q[0]:8.3f} {q[1]:8.3f} {q[2]:8.3f}  pas {step:.3f}")
            last = q


def distance(prefix, kind):
    """Éloignement de chaque mob de son point d'apparition : distance horizontale à 30, 60, 120 et 180 s après
    `start`, part du temps à plus de 16 blocs, hauteur des pieds."""
    marks, packets = load(prefix)
    start, end = mark(marks, "start") or 0, mark(marks, "end") or 1 << 62
    out, _ = tracks(packets, kind)
    at = (30, 60, 120, 180)
    sums, fars, n = [0.0] * len(at), [], 0
    for rid, seq in out.items():
        origin = seq[0][1]
        seq = [(ms, q) for ms, q in seq if ms <= end]
        row = []
        for i, t in enumerate(at):
            past = [q for ms, q in seq if ms <= start + t * 1000]
            d = math.hypot(past[-1][0] - origin[0], past[-1][2] - origin[2]) if past else 0
            sums[i] += d
            row.append(f"{d:5.1f}")
        far = total = 0
        for (t0, q), (t1, _) in zip(seq, seq[1:] + [(end, None)]):
            t0 = max(t0, start)
            if t1 <= t0:
                continue
            total += t1 - t0
            if math.hypot(q[0] - origin[0], q[2] - origin[2]) > 16:
                far += t1 - t0
        fars.append(far / max(total, 1))
        ys = [q[1] for _, q in seq]
        n += 1
        print(f"{rid} : à {'/'.join(row)} blocs ; {100 * fars[-1]:.0f} % loin ; y {min(ys):.1f} à {max(ys):.1f}")
    print("moyenne : " + " ".join(f"{t} s {v / max(n, 1):.1f}" for t, v in zip(at, sums))
          + f" ; loin {100 * sum(fars) / max(n, 1):.0f} %")


HAZARD_BINS = [0, 1, 2, 3, 5, 8, 12, 20, 30]


def hazard(prefixes):
    """Décollages par seconde de perroquet au sol, selon le temps passé au sol : premier séjour (perroquets posés au
    sol à l'apparition) et séjours qui suivent un atterrissage. Chaque perroquet est suivi jusqu'à la marque suivante
    (cycle de `/summon`). La première seconde après un atterrissage est vide par construction : un vol ne finit
    qu'après une seconde sans mouvement."""
    first = [defaultdict(float), defaultdict(int)]
    later = [defaultdict(float), defaultdict(int)]
    for prefix in prefixes:
        marks, packets = load(prefix)
        out, _ = tracks(packets, "parrot")
        for seq in out.values():
            spawn = seq[0][0]
            if seq[0][1][1] > -59.5:
                continue
            following = [ms for ms, _ in marks if ms > spawn + 1500]
            if not following:
                continue
            end = min(following) - 200
            seq = [(ms, q) for ms, q in seq if ms < end]
            start, stays = spawn, []
            for flight in flights_of(seq):
                if flight[0] >= start:
                    stays.append((start, flight[0], True))
                    start = flight[1]
            stays.append((start, end, False))
            for i, (a, b, took_off) in enumerate(stays):
                ground, taken = first if i == 0 else later
                if took_off:
                    taken[max(x for x in HAZARD_BINS if (b - a) / 1000 >= x)] += 1
                for lo, hi in zip(HAZARD_BINS, HAZARD_BINS[1:]):
                    ground[lo] += max(0, min(b, a + hi * 1000) - max(a, a + lo * 1000)) / 1000
    for title, (ground, taken) in (("après l'apparition", first), ("après un atterrissage", later)):
        print(title)
        for lo, hi in zip(HAZARD_BINS, HAZARD_BINS[1:]):
            rate = taken[lo] / ground[lo] if ground[lo] else 0
            print(f"  {lo:>2} à {hi:>2} s au sol : {ground[lo]:6.0f} s, {taken[lo]:3d} décollages, {rate:.3f} par s")


def main():
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "flights":
        for prefix in args:
            flights(prefix)
    elif cmd == "track":
        track(*args)
    elif cmd == "hazard":
        hazard(args)
    elif cmd == "distance":
        distance(*args)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
