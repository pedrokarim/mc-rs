"""Blocs et biomes des chunks d'un monde Bedrock enregistré (LevelDB), dans n'importe quelle dimension, et comparaison
avec la génération de mc-rs.

Lit la base d'un monde (BDS : `worlds/<monde>/db`) avec `amulet-leveldb` (module `leveldb`) et `amulet-nbt`.
Travailler sur une COPIE de la base : l'ouvrir pendant que BDS tourne peut l'abîmer.

Clés : overworld `x z` (2 × i32 LE), Nether et End `x z dim` (3 × i32 LE), puis l'octet 47 (`SubChunkPrefix`) et
l'indice du sous-chunk (signé) pour les blocs, ou l'octet 43 (`Data3D`) pour la carte de hauteur et les biomes 3D.
Sous-chunk : version (8 ou 9), nombre de couches, indice y en version 9, puis un stockage palettisé de 4 096 cases
(index `(x << 8) | (z << 4) | y`) suivi d'une palette de composés NBT little-endian. `Data3D` : 512 octets de carte de
hauteur, puis un stockage de biomes par sous-chunk à partir du bas de la dimension (palette d'entiers i32 ;
en-tête 0xFF = copie du précédent), comme `LevelDB::deserialize3dBiomes` de PocketMine-MP.

Format écrit (le même que le test ignoré `chunk_cache::tests::dump_dimension_chunks` de mc-rs) :
`{"cx,cz": {"palette": [noms], "ids": [index dans l'ordre y, x, z], "biomes": [id par bloc à y = 8 + 16 k,
dans l'ordre k, x, z]}}`. Les noms gardent les états entre crochets avec `--states`.

Usage :
    python scripts/dev/dimension_blocks.py extract <db> <dimension> <sortie.json> [--chunks "cx,cz …"] [--states]
    python scripts/dev/dimension_blocks.py compare <bds.json> <mcrs.json> [--top 40]
`dimension` : 0 (overworld, y = -64 à 319), 1 (Nether, 0 à 127), 2 (End, 0 à 255).
"""

import argparse
import collections
import json
import struct
import sys

SUB_CHUNK_PREFIX = 47
DATA_3D = 43
BOUNDS = {0: (-64, 384), 1: (0, 128), 2: (0, 256)}


def words_size(bits: int) -> int:
    if bits == 0:
        return 0
    per_word = 32 // bits
    return 4 * ((4096 + per_word - 1) // per_word)


def unpack_indices(data: bytes, pos: int, bits: int) -> list[int]:
    if bits == 0:
        return [0] * 4096
    per_word = 32 // bits
    count = (4096 + per_word - 1) // per_word
    words = struct.unpack_from(f"<{count}I", data, pos)
    mask = (1 << bits) - 1
    return [(words[i // per_word] >> ((i % per_word) * bits)) & mask for i in range(4096)]


def describe(tag, states: bool) -> str:
    name = str(tag.compound["name"].py_str).removeprefix("minecraft:")
    if not states:
        return name
    parts = []
    for key, value in tag.compound["states"].items():
        parts.append(f"{key}={value.py_data}")
    parts.sort()
    return f"{name}[{','.join(parts)}]" if parts else name


def read_storage(data: bytes, pos: int, states: bool) -> tuple[list[str], int]:
    import amulet_nbt

    bits = data[pos] >> 1
    pos += 1
    indices = unpack_indices(data, pos, bits)
    pos += words_size(bits)
    size = 1 if bits == 0 else struct.unpack_from("<i", data, pos)[0]
    if bits != 0:
        pos += 4
    palette = []
    for _ in range(size):
        context = amulet_nbt.ReadContext()
        tag = amulet_nbt.load(data[pos:], compressed=False, little_endian=True, read_context=context)
        pos += context.offset
        palette.append(describe(tag, states))
    return [palette[i] for i in indices], pos


def chunk_key(cx: int, cz: int, dim: int) -> bytes:
    if dim == 0:
        return struct.pack("<ii", cx, cz)
    return struct.pack("<iii", cx, cz, dim)


def read_biomes(data: bytes, sections: int) -> list[list[int]]:
    """Biomes 3D de `Data3D` : `sections` stockages de 4 096 identifiants à partir du bas de la dimension."""
    pos = 512
    result = []
    previous = None
    for _ in range(sections):
        if pos >= len(data):
            break
        bits = data[pos] >> 1
        pos += 1
        if bits == 127:
            decoded = previous
        else:
            indices = unpack_indices(data, pos, bits)
            pos += words_size(bits)
            size = 1 if bits == 0 else struct.unpack_from("<i", data, pos)[0]
            if bits != 0:
                pos += 4
            palette = list(struct.unpack_from(f"<{size}i", data, pos))
            pos += 4 * size
            decoded = [palette[i] for i in indices]
        previous = decoded
        result.append(decoded)
    return result


def extract(db_path: str, dim: int, out: str, chunks, states: bool) -> None:
    from leveldb import LevelDB

    min_y, height = BOUNDS[dim]
    key_len = 8 if dim == 0 else 12
    db = LevelDB(db_path, create_if_missing=False)
    if chunks is None:
        found = set()
        for key, _ in db.iterate():
            if len(key) == key_len + 2 and key[key_len] == SUB_CHUNK_PREFIX:
                if dim == 0 or struct.unpack_from("<i", key, 8)[0] == dim:
                    found.add(struct.unpack_from("<ii", key, 0))
        chunks = sorted(found)
    result = {}
    for cx, cz in chunks:
        base = chunk_key(cx, cz, dim)
        cells = ["?"] * (height * 256)
        present = False
        for section in range(min_y >> 4, (min_y + height) >> 4):
            try:
                data = db.get(base + bytes([SUB_CHUNK_PREFIX, section & 0xFF]))
            except KeyError:
                continue
            present = True
            version, layers = data[0], data[1]
            pos = 3 if version == 9 else 2
            blocks = ["air"] * 4096 if layers == 0 else read_storage(data, pos, states)[0]
            for i, name in enumerate(blocks):
                y = section * 16 + (i & 15) - min_y
                x, z = i >> 8, (i >> 4) & 15
                cells[y * 256 + x * 16 + z] = name
        if not present:
            continue
        # Sous-chunks absents entre deux présents : de l'air (BDS n'écrit pas les sous-chunks vides).
        cells = ["air" if c == "?" else c for c in cells]
        palette = sorted(set(cells))
        index = {name: i for i, name in enumerate(palette)}
        biomes = []
        try:
            sections = read_biomes(db.get(base + bytes([DATA_3D])), height // 16)
            for k, section in enumerate(sections):
                for x in range(16):
                    for z in range(16):
                        biomes.append(section[(x << 8) | (z << 4) | 8])
        except KeyError:
            pass
        result[f"{cx},{cz}"] = {"palette": palette, "ids": [index[c] for c in cells], "biomes": biomes}
    with open(out, "w", encoding="utf-8") as f:
        json.dump(result, f)
    print(f"{len(result)} chunks écrits dans {out}")


def load(path: str) -> dict:
    return json.load(open(path, encoding="utf-8"))


def compare(bds_path: str, mcrs_path: str, top: int) -> None:
    bds, mcrs = load(bds_path), load(mcrs_path)
    keys = sorted(bds.keys() & mcrs.keys())
    pairs = collections.Counter()
    biome_pairs = collections.Counter()
    for key in keys:
        a, b = bds[key], mcrs[key]
        pa, pb = a["palette"], b["palette"]
        pairs.update(zip((pa[i] for i in a["ids"]), (pb[i] for i in b["ids"])))
        biome_pairs.update(zip(a.get("biomes", []), b.get("biomes", [])))
    total = sum(pairs.values())
    same = sum(v for (x, y), v in pairs.items() if x == y)
    print(f"{len(keys)} chunks communs, {total} blocs")
    print(f"blocs identiques : {100 * same / max(1, total):.2f} %")
    solid = lambda n: n not in ("air", "lava", "flowing_lava", "water", "flowing_water")
    cls = sum(v for (x, y), v in pairs.items() if solid(x) == solid(y) and (solid(x) or x == y))
    print(f"classes (solide, air, lave) identiques : {100 * cls / max(1, total):.2f} %")
    by_bds = collections.Counter()
    by_mcrs = collections.Counter()
    for (x, y), v in pairs.items():
        by_bds[x] += v
        by_mcrs[y] += v
    print("\nbloc : BDS, mc-rs, au même endroit (% des blocs de BDS)")
    for name, count in by_bds.most_common(top):
        hit = pairs.get((name, name), 0)
        print(f"  {name:40} {count:9} {by_mcrs.get(name, 0):9} {100 * hit / count:6.1f} %")
    missing = [(n, c) for n, c in by_mcrs.most_common() if n not in by_bds]
    if missing:
        print("absents chez BDS :", missing[:top])
    if biome_pairs:
        bt = sum(biome_pairs.values())
        bs = sum(v for (x, y), v in biome_pairs.items() if x == y)
        print(f"\nbiomes identiques : {100 * bs / bt:.2f} % de {bt} colonnes-sections")
        print("écarts :", biome_pairs.most_common(12)[:12] if bs < bt else "aucun")


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    p_extract = sub.add_parser("extract")
    p_extract.add_argument("db")
    p_extract.add_argument("dimension", type=int)
    p_extract.add_argument("out")
    p_extract.add_argument("--chunks")
    p_extract.add_argument("--states", action="store_true")
    p_compare = sub.add_parser("compare")
    p_compare.add_argument("bds")
    p_compare.add_argument("mcrs")
    p_compare.add_argument("--top", type=int, default=40)
    args = parser.parse_args()
    if args.command == "extract":
        chunks = None
        if args.chunks:
            chunks = [tuple(int(v) for v in c.split(",")) for c in args.chunks.split()]
        extract(args.db, args.dimension, args.out, chunks, args.states)
    else:
        compare(args.bds, args.mcrs, args.top)


if __name__ == "__main__":
    main()
