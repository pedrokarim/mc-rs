"""NBT de Bedrock en trois variantes, en lecture et en écriture.

- réseau : longueurs en VarUInt32, `int` et `long` en VarInt zigzag, longueurs de liste et de tableau en VarInt
  zigzag (format de `canonical_block_states.nbt`, `vanilla_items.nbt` et `creative_items.nbt`, comme dragonfly) ;
- little-endian : longueurs sur 16 bits, entiers à taille fixe (`data_driven_blocks.nbt`) ;
- big-endian : celui de Java, lu dans les fichiers de CloudburstData (compressés en gzip).

Une valeur est un couple `(type, valeur)` : `("int", 3)`, `("string", "x")`, `("compound", {clé: valeur})` dont
l'ordre des clés est celui du fichier et sera celui de l'écriture, `("list", (tag des éléments, [valeurs]))`,
`("byte_array", bytes)`, `("int_array", [int])`, `("long_array", [int])`.
"""

import struct

TAGS = {
    "byte": 1, "short": 2, "int": 3, "long": 4, "float": 5, "double": 6, "byte_array": 7, "string": 8,
    "list": 9, "compound": 10, "int_array": 11, "long_array": 12,
}
KINDS = {tag: kind for kind, tag in TAGS.items()}


class _Reader:
    """Lecteur commun ; les sous-classes donnent l'ordre des octets et l'encodage des longueurs."""

    def __init__(self, data: bytes):
        self.data = data
        self.pos = 0

    def at_end(self) -> bool:
        return self.pos >= len(self.data)

    def byte(self) -> int:
        b = self.data[self.pos]
        self.pos += 1
        return b

    def fixed(self, fmt: str):
        value = struct.unpack_from(self.ORDER + fmt, self.data, self.pos)[0]
        self.pos += struct.calcsize(self.ORDER + fmt)
        return value

    def raw(self, n: int) -> bytes:
        out = self.data[self.pos : self.pos + n]
        self.pos += n
        return out

    def string(self) -> str:
        return self.raw(self.string_length()).decode("utf-8")

    def payload(self, tag: int):
        kind = KINDS.get(tag)
        if kind == "byte":
            return kind, self.fixed("b")
        if kind == "short":
            return kind, self.fixed("h")
        if kind == "int":
            return kind, self.int32()
        if kind == "long":
            return kind, self.int64()
        if kind == "float":
            return kind, self.fixed("f")
        if kind == "double":
            return kind, self.fixed("d")
        if kind == "byte_array":
            return kind, self.raw(self.length())
        if kind == "string":
            return kind, self.string()
        if kind == "list":
            element = self.byte()
            return kind, (element, [self.payload(element) for _ in range(self.length())])
        if kind == "compound":
            out = {}
            while (child := self.byte()) != 0:
                name = self.string()
                out[name] = self.payload(child)
            return kind, out
        if kind == "int_array":
            return kind, [self.int32() for _ in range(self.length())]
        if kind == "long_array":
            return kind, [self.int64() for _ in range(self.length())]
        raise ValueError(f"tag NBT {tag} inconnu")

    def root(self) -> tuple[str, tuple]:
        """Lit un tag racine nommé : `(nom, (type, valeur))`."""
        tag = self.byte()
        name = self.string()
        return name, self.payload(tag)


class NetworkReader(_Reader):
    ORDER = "<"

    def varuint(self) -> int:
        shift = result = 0
        while True:
            b = self.byte()
            result |= (b & 0x7F) << shift
            if not b & 0x80:
                return result
            shift += 7

    def varint(self) -> int:
        n = self.varuint()
        return (n >> 1) ^ -(n & 1)

    def string_length(self) -> int:
        return self.varuint()

    def length(self) -> int:
        return self.varint()

    def int32(self) -> int:
        return self.varint()

    def int64(self) -> int:
        return self.varint()


class LittleEndianReader(_Reader):
    ORDER = "<"

    def string_length(self) -> int:
        return self.fixed("H")

    def length(self) -> int:
        return self.fixed("i")

    def int32(self) -> int:
        return self.fixed("i")

    def int64(self) -> int:
        return self.fixed("q")


class BigEndianReader(LittleEndianReader):
    ORDER = ">"


def read_network_roots(data: bytes) -> list[tuple]:
    """Tags racine concaténés d'un fichier NBT réseau (une palette de dragonfly, par exemple)."""
    reader = NetworkReader(data)
    roots = []
    while not reader.at_end():
        roots.append(reader.root()[1])
    return roots


class _Writer:
    def __init__(self):
        self.out = bytearray()

    def fixed(self, fmt: str, value):
        self.out += struct.pack(self.ORDER + fmt, value)

    def string(self, value: str):
        encoded = value.encode("utf-8")
        self.string_length(len(encoded))
        self.out += encoded

    def payload(self, value: tuple):
        kind, val = value
        if kind == "byte":
            self.fixed("b", val)
        elif kind == "short":
            self.fixed("h", val)
        elif kind == "int":
            self.int32(val)
        elif kind == "long":
            self.int64(val)
        elif kind == "float":
            self.fixed("f", val)
        elif kind == "double":
            self.fixed("d", val)
        elif kind == "byte_array":
            self.length(len(val))
            self.out += bytes(val)
        elif kind == "string":
            self.string(val)
        elif kind == "list":
            element, items = val
            self.out.append(element)
            self.length(len(items))
            for item in items:
                self.payload(item)
        elif kind == "compound":
            for name, child in val.items():
                self.out.append(TAGS[child[0]])
                self.string(name)
                self.payload(child)
            self.out.append(0)
        elif kind in ("int_array", "long_array"):
            self.length(len(val))
            for item in val:
                self.int32(item) if kind == "int_array" else self.int64(item)
        else:
            raise ValueError(f"type NBT {kind} inconnu")

    def root(self, name: str, value: tuple) -> "_Writer":
        self.out.append(TAGS[value[0]])
        self.string(name)
        self.payload(value)
        return self


class NetworkWriter(_Writer):
    ORDER = "<"

    def varuint(self, n: int):
        while True:
            b = n & 0x7F
            n >>= 7
            if n:
                self.out.append(b | 0x80)
            else:
                self.out.append(b)
                return

    def varint(self, v: int):
        self.varuint(((v << 1) ^ (v >> 63)) & 0xFFFFFFFFFFFFFFFF)

    def string_length(self, n: int):
        self.varuint(n)

    def length(self, n: int):
        self.varint(n)

    def int32(self, v: int):
        self.varint(v)

    def int64(self, v: int):
        self.varint(v)


class LittleEndianWriter(_Writer):
    ORDER = "<"

    def string_length(self, n: int):
        self.fixed("H", n)

    def length(self, n: int):
        self.fixed("i", n)

    def int32(self, v: int):
        self.fixed("i", v)

    def int64(self, v: int):
        self.fixed("q", v)


def encode_network(value: tuple, name: str = "") -> bytes:
    return bytes(NetworkWriter().root(name, value).out)


def encode_little_endian(value: tuple, name: str = "") -> bytes:
    return bytes(LittleEndianWriter().root(name, value).out)
