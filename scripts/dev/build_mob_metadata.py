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


def main():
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
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        f.write("\n")
    print(f"{len(out['entities'])} entités -> {OUT}")


if __name__ == "__main__":
    sys.exit(main())
