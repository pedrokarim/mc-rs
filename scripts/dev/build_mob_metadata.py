"""Métadonnées et attributs de l'AddActor de chaque mob, relevés sur BDS.

Entrée : la capture du scénario `bds_capture/scenarios/mobs_summon.json` (monde plat, `level-type=FLAT`,
chaque mob invoqué seul puis tué), décodée avec `bds-capture decode -typed -metatypes`.
Sortie : `crates/mc-rs-server/data/mob_metadata_bds.json`, une entrée par identifiant d'entité :
`metadata`, liste de `[clé, type réseau, valeur]` ; `attributes`, liste de `[nom, min, valeur, max]`,
dans l'ordre de l'AddActor.

Le premier AddActor de chaque type pendant son étape est retenu : un adulte invoqué, sans monture ni
passager. Les clés propres à un individu (variante, couleur, taille d'un bébé) y ont la valeur de cet
exemplaire ; mc-rs les remplace par les siennes.

usage : python scripts/dev/build_mob_metadata.py <capture>_s2c.jsonl <capture>_marks.txt [version de BDS]
        python scripts/dev/build_mob_metadata.py --merge <bds_s2c.jsonl> <bds_windows.json> <version> <type>...

`--merge` relit une suite du banc de parité (`run/parity/results/<suite>/`, `bds_s2c.bin` décodé avec
`-typed -metatypes`) : pour chaque type demandé, le premier AddActor de ce type dans une fenêtre de harnais
`invocation-<nom>` remplace l'entrée du fichier, les autres entrées restent.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "crates", "mc-rs-server", "data", "mob_metadata_bds.json")

# Type Go d'une métadonnée (gophertunnel) → type réseau (`EntityDataType*`).
WIRE_TYPE = {
    "uint8": 0,
    "int16": 1,
    "int32": 2,
    "float32": 3,
    "string": 4,
    "map[string]interface {}": 5,
    "protocol.BlockPos": 6,
    "int64": 7,
    "mgl32.Vec3": 8,
}


def value(go_type, v):
    # Un compound (boîtes de collision `HitBox`) garde le NBT typé du décodage (`{"compound": {...}}`).
    return v


def entry(p):
    metadata = []
    for key in sorted(p["EntityMetadata"], key=int):
        e = p["EntityMetadata"][key]
        if not isinstance(e, dict) or "t" not in e:
            raise SystemExit("capture décodée sans -metatypes")
        metadata.append([int(key), WIRE_TYPE[e["t"]], value(e["t"], e["v"])])
    attributes = [[a["Name"], a["Min"], a["Value"], a["Max"]] for a in p["Attributes"]]
    return {"metadata": metadata, "attributes": attributes}


BABY = 1 << 11
# Clés qui changent avec l'âge : drapeaux (BABY), échelle, boîte de collision.
AGE_KEYS = (0, 38, 53, 54)


def keep_adult(entities):
    """Un type relevé sur un petit (événement `entity_spawned` tiré au hasard) garde les clés d'âge et les
    attributs de l'adulte de l'entrée précédente du fichier : mc-rs ajoute les drapeaux du modèle aux siens, un
    BABY du modèle ferait naître tous les mobs du type petits."""
    if not os.path.exists(OUT):
        return
    previous = json.load(open(OUT, encoding="utf-8"))["entities"]
    for ident, e in entities.items():
        flags = next((m[2] for m in e["metadata"] if m[0] == 0), 0)
        old = previous.get(ident)
        if not flags & BABY or old is None:
            continue
        old_flags = next((m[2] for m in old["metadata"] if m[0] == 0), 0)
        if old_flags & BABY:
            print(f"{ident} : relevé sur un petit, aucune entrée d'adulte à garder", file=sys.stderr)
            continue
        ages = {m[0]: m for m in old["metadata"] if m[0] in AGE_KEYS}
        e["metadata"] = [ages.get(m[0], m) if m[0] in AGE_KEYS else m for m in e["metadata"]]
        e["attributes"] = old["attributes"]
        print(f"{ident} : relevé sur un petit, clés d'âge de l'adulte gardées", file=sys.stderr)


def merge(capture, windows_path, version, types):
    windows = json.load(open(windows_path, encoding="utf-8"))["windows"]
    out = json.load(open(OUT, encoding="utf-8"))
    wanted = {t if ":" in t else f"minecraft:{t}" for t in types}
    found = {}
    for line in open(capture, encoding="utf-8"):
        d = json.loads(line)
        if d["name"] != "AddActor" or d["packet"]["EntityType"] not in wanted:
            continue
        ident = d["packet"]["EntityType"]
        for name, w in windows.items():
            if name.startswith("invocation-") and w[0] <= d["ms"] <= w[1] and ident not in found:
                found[ident] = entry(d["packet"])
    missing = wanted - set(found)
    if missing:
        raise SystemExit(f"aucun AddActor pour {sorted(missing)}")
    out["entities"].update(found)
    if f"BDS {version}" not in out["source"]:
        out["source"] += f" ; {', '.join(sorted(found))} : BDS {version}, suite du banc `entites`"
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        f.write("\n")
    print(f"{len(found)} entités fusionnées -> {OUT}")


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--merge":
        if len(sys.argv) < 6:
            raise SystemExit(__doc__)
        return merge(sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5:])
    if len(sys.argv) < 3:
        raise SystemExit(__doc__)
    capture, marks_path = sys.argv[1], sys.argv[2]
    version = sys.argv[3] if len(sys.argv) > 3 else "1.26.66.1"
    marks = []
    for line in open(marks_path, encoding="utf-8"):
        ms, label = line.rstrip("\n").split("\t")
        marks.append((int(ms), label))

    def phase(ms):
        current = None
        for start, label in marks:
            if ms >= start:
                current = label
        return current

    out = {
        "source": f"BDS {version}, scenarios/mobs_summon.json, scripts/dev/build_mob_metadata.py",
        "entities": {},
    }
    for line in open(capture, encoding="utf-8"):
        d = json.loads(line)
        if d["name"] != "AddActor":
            continue
        p = d["packet"]
        ident = p["EntityType"]
        if ident in out["entities"] or phase(d["ms"]) != ident.split(":", 1)[1]:
            continue
        metadata = []
        for key in sorted(p["EntityMetadata"], key=int):
            entry = p["EntityMetadata"][key]
            if not isinstance(entry, dict) or "t" not in entry:
                raise SystemExit("capture décodée sans -metatypes")
            metadata.append([int(key), WIRE_TYPE[entry["t"]], value(entry["t"], entry["v"])])
        attributes = [[a["Name"], a["Min"], a["Value"], a["Max"]] for a in p["Attributes"]]
        out["entities"][ident] = {"metadata": metadata, "attributes": attributes}
    keep_adult(out["entities"])
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        f.write("\n")
    print(f"{len(out['entities'])} entités -> {OUT}")


if __name__ == "__main__":
    sys.exit(main())
