"""Acteurs et joueurs sauvegardés par BDS dans la base LevelDB d'un monde (lecture seule).

usage : python scripts/dev/bds_actors.py <dossier du monde> [type...]

Chaque acteur (`actorprefix` + identifiant) est affiché en SNBT, filtré par type (`minecraft:parrot`) si des
types sont donnés ; les joueurs (`player_server_*`, `~local_player`) le sont toujours. Le monde ne doit pas être
ouvert par un serveur. Dépend de `amulet-leveldb` et `amulet-nbt`.
"""
import sys

from amulet_nbt import load as _load_nbt
from amulet_nbt import utf8_escape_decoder
from leveldb import LevelDB


def load_nbt(value, little_endian):
    # Les chaînes de BDS sont en UTF-8 et peuvent contenir l'octet nul : pas de MUTF-8.
    return _load_nbt(value, compressed=False, little_endian=little_endian, string_decoder=utf8_escape_decoder)


def main():
    world, kinds = sys.argv[1], set(sys.argv[2:])
    db = LevelDB(world.rstrip("/\\") + "/db", create_if_missing=False)
    try:
        for key, value in db.iterate():
            if key.startswith(b"actorprefix"):
                tag = load_nbt(value, little_endian=True).compound
                kind = str(tag.get_string("identifier"))
                if kinds and kind not in kinds:
                    continue
                print(f"=== {kind} {key[len(b'actorprefix'):].hex()}")
                print(tag.to_snbt(indent=2))
            elif key.startswith(b"player_server_") or key == b"~local_player":
                tag = load_nbt(value, little_endian=True).compound
                print(f"=== joueur {key.decode(errors='replace')}")
                print(tag.to_snbt(indent=2))
    finally:
        db.close()


if __name__ == "__main__":
    main()
