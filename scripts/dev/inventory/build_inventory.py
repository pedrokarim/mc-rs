"""Inventaire de ce que mc-rs doit reproduire de BDS, et de ce qu'il en fait déjà.

Les listes viennent de BDS et de Mojang, jamais d'une liste écrite à la main quand une liste officielle
existe :

- `.reference/bedrock-samples` (packs vanilla de Mojang, tag de la release) : blocs, objets, entités,
  biomes, effets, enchantements (`metadata/vanilladata_modules`), recettes, tables de butin, échanges,
  règles d'apparition (`behavior_pack`) ;
- `.reference/bedrock-protocol-docs` au tag de `MINECRAFT_VERSION` : tous les paquets du protocole ;
- `crates/mc-rs-server/data/bds_available_commands.json` (via `scripts/docs-site/commands.json`) : les
  commandes que BDS annonce ;
- `crates/mc-rs-server/src/game_rules.rs` : les 39 règles de jeu que BDS envoie.

Ce que le moteur de BDS fait sans données (redstone, liquides, faim, raids…) n'a pas de liste officielle :
`dev-docs/inventaire/mecaniques.toml` le tient à la main, chaque entrée avec sa preuve.

L'état de chaque élément vient du code de mc-rs, interrogé par le test ignoré `inventory_dump`
(comportement enregistré par état de bloc, types de mobs et d'entités), de ses données, et du dernier
lancement complet du banc de parité (bloc « parity » de `dev-docs/38-PARITE-BDS.md`, et des rapports de suites
lancées seules gardés dans `dev-docs/inventaire/banc-<suite>.md`) pour « vérifié ». Les objets sont classés par
usage dans `dev-docs/inventaire/objets.toml`.

Sorties : `dev-docs/inventaire/inventaire.json` (tous les éléments), `dev-docs/40-INVENTAIRE-BDS.md`
(synthèse) et `target/inventory/inventaire.html` (vue filtrable, hors dépôt).
La page affiche aussi les chantiers en cours, déclarés par `en_cours.py` (voir ce script).

usage : python scripts/dev/inventory/build_inventory.py [--no-dump]
  --no-dump : réutilise target/inventory/mcrs.json au lieu de relancer le test Rust.
"""
import argparse
import datetime
import glob
import html
import json
import os
import re
import subprocess
import sys
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
SAMPLES = os.path.join(ROOT, ".reference", "bedrock-samples")
PROTOCOL_DOCS = os.path.join(ROOT, ".reference", "bedrock-protocol-docs")
SERVER = os.path.join(ROOT, "crates", "mc-rs-server")
DATA = os.path.join(SERVER, "data")
SRC = os.path.join(SERVER, "src")
TARGET = os.path.join(ROOT, "target", "inventory")
DUMP = os.path.join(TARGET, "mcrs.json")
MECHANICS = os.path.join(ROOT, "dev-docs", "inventaire", "mecaniques.toml")
ITEM_CLASSES = os.path.join(ROOT, "dev-docs", "inventaire", "objets.toml")
OUT_JSON = os.path.join(ROOT, "dev-docs", "inventaire", "inventaire.json")
OUT_MD = os.path.join(ROOT, "dev-docs", "40-INVENTAIRE-BDS.md")
OUT_HTML = os.path.join(TARGET, "inventaire.html")

# États, du plus avancé au moins avancé. « fait » et « vérifié » comptent comme faits.
STATUSES = ["vérifié", "fait", "partiel", "à évaluer", "absent"]
DONE = {"vérifié", "fait"}


# ── Lecture ───────────────────────────────────────────────────────────────────────────────────────


def read_lenient_json(path):
    """JSON des packs de Mojang : commentaires « // », virgules finales et caractères de contrôle."""
    text = open(path, encoding="utf-8-sig").read()
    # Retire les commentaires hors des chaînes : un motif de recette peut valoir "///".
    out, in_string, i = [], False, 0
    while i < len(text):
        c = text[i]
        if in_string:
            out.append(c)
            if c == "\\":
                out.append(text[i + 1])
                i += 1
            elif c == '"':
                in_string = False
        elif c == '"':
            in_string = True
            out.append(c)
        elif text.startswith("//", i):
            while i < len(text) and text[i] != "\n":
                i += 1
            continue
        elif text.startswith("/*", i):
            i = text.index("*/", i) + 2
            continue
        else:
            out.append(c)
        i += 1
    text = re.sub(r",(\s*[}\]])", r"\1", "".join(out))
    return json.loads(text, strict=False)


def read_json(path):
    return json.load(open(path, encoding="utf-8"))


def vanilla_data(name):
    path = os.path.join(SAMPLES, "metadata", "vanilladata_modules", f"mojang-{name}.json")
    return read_json(path)["data_items"]


def samples_version():
    return read_json(os.path.join(SAMPLES, "version.json"))["latest"]["version"]


def minecraft_version():
    text = open(os.path.join(ROOT, "crates", "mc-rs-proto", "src", "lib.rs"), encoding="utf-8").read()
    return re.search(r'MINECRAFT_VERSION: &str = "([^"]+)"', text).group(1)


def git_show(repo, ref, path):
    return subprocess.run(
        ["git", "-C", repo, "show", f"{ref}:{path}"], capture_output=True, text=True, encoding="utf-8", check=True
    ).stdout


def rust_sources():
    """Texte de chaque fichier Rust du serveur, hors tests (`tests.rs`, `test_*.rs`, modules de test en fin de
    fichier)."""
    sources = {}
    for path in glob.glob(os.path.join(SRC, "**", "*.rs"), recursive=True):
        name = os.path.basename(path)
        if name == "tests.rs" or name.startswith("test_") or name == "inventory_dump.rs":
            continue
        text = open(path, encoding="utf-8").read()
        cut = re.search(r"^#\[cfg\(test\)\]\s*\nmod tests", text, re.M)
        sources[os.path.relpath(path, ROOT).replace(os.sep, "/")] = text[: cut.start()] if cut else text
    return sources


def run_dump():
    os.makedirs(TARGET, exist_ok=True)
    env = dict(os.environ, MCRS_INVENTORY_OUT=DUMP)
    subprocess.run(
        ["cargo", "test", "-p", "mc-rs-server", "--bin", "mc-rs-server", "dump_capabilities", "--", "--ignored"],
        cwd=ROOT,
        env=env,
        check=True,
        stdout=subprocess.DEVNULL,
    )


# ── Banc de parité ────────────────────────────────────────────────────────────────────────────────


def bench():
    """Harnais du dernier lancement, avec ce qu'ils exercent : le tableau complet de la doc 38, puis les suites
    lancées seules dont le rapport est gardé dans `dev-docs/inventaire/banc-<suite>.md` (`bds-capture parity
    -only <suite> -report …`)."""
    reports = [os.path.join(ROOT, "dev-docs", "38-PARITE-BDS.md")]
    reports += sorted(glob.glob(os.path.join(ROOT, "dev-docs", "inventaire", "banc-*.md")))
    results = {}
    # Détail de chaque échec (bloc `text` sous `#### suite/harnais`) : un harnais qui groupe plusieurs objets
    # n'est retenu contre un objet que si le détail le nomme (`concerns`).
    details = {}
    for path in reports:
        doc = open(path, encoding="utf-8").read()
        block = doc[doc.index("<!-- parity:début") : doc.index("<!-- parity:fin")]
        for suite, body in re.findall(r"### Suite `([^`]+)`([\s\S]*?)(?=### Suite|$)", block):
            for name, state, gap in re.findall(r"^\| `([^`]+)` \| [^|]+ \| ([^|]+) \| (.*) \|$", body, re.M):
                results[(suite, name)] = ("réussi" in state, gap.strip())
        for suite, name, text in re.findall(r"^#### `([^`/]+)/([^`]+)`[\s\S]*?```text\n([\s\S]*?)```", block, re.M):
            details[(suite, name)] = text
    harnesses = []
    for path in sorted(glob.glob(os.path.join(ROOT, "scripts", "dev", "bds_capture", "harnesses", "*.json"))):
        spec = read_json(path)
        for h in spec.get("harnesses", []):
            passed, gap = results.get((spec["suite"], h["name"]), (None, ""))
            steps = h.get("prepare", []) + h.get("steps", [])
            commands = [s["command"] for s in steps if isinstance(s, dict) and "command" in s]
            packets = {p for c in h.get("compare", []) for p in c.get("packets", [])}
            # Paquet du client envoyé par l'étape send : la réponse du serveur est mesurée avec lui.
            packets |= {s["send"]["packet"] for s in steps if isinstance(s, dict) and "send" in s}
            # Types d'entité dont le harnais compte les AddActor (crânes tirés par le wither…).
            actors = {
                c["where"]["EntityType"]
                for c in h.get("compare", [])
                if "AddActor" in c.get("packets", []) and "EntityType" in c.get("where", {})
            }
            # Types d'entité dont le harnais compare les AddActor par `actor_type` (nuage d'une potion…).
            typed_actors = {
                c["actor_type"] for c in h.get("compare", []) if "AddActor" in c.get("packets", []) and "actor_type" in c
            }
            harnesses.append(
                {
                    "suite": spec["suite"],
                    "name": h["name"],
                    "passed": passed,
                    "gap": gap,
                    "detail": details.get((spec["suite"], h["name"]), ""),
                    "commands": commands,
                    "packets": packets,
                    "actors": actors,
                    "typed_actors": typed_actors,
                }
            )
    return harnesses


def passing(harnesses):
    return [h for h in harnesses if h["passed"]]


def proof(h):
    return f"banc : {h['suite']}/{h['name']}"


# ── Domaines ──────────────────────────────────────────────────────────────────────────────────────


def item(domain, ident, status, detail="", evidence=""):
    assert status in STATUSES, status
    return {"domain": domain, "id": ident, "status": status, "detail": detail, "evidence": evidence}


BDS_REFERENCE = os.path.join(ROOT, ".reference", "bds")
# Bornes de l'énumération de Mojang, pas des paquets.
PACKET_MARKERS = {"TitleSpecificPacketsStart", "TitleSpecificPacketsEnd"}

# Paquets dont BDS ne se sert pas en partie normale, comptés « fait » sur le modèle de NEVER_CREATED : chacun avec
# sa source (description du schéma Mojang, commentaire de gophertunnel, ou harnais qui provoque la situation où BDS
# emploie un autre paquet).
UNUSED_BY_BDS = {
    "Camera": "réservé à l'Education Edition (Mojang : « Used only in EDU », appareil photo) : BDS ne s'en sert pas, mc-rs non plus",
    "PhotoTransfer": "réservé à l'Education Edition (Mojang : appareil photo et album) : BDS ne s'en sert pas, mc-rs non plus",
    "LabTable": "réservé à l'Education Edition (Mojang : table de laboratoire de chimie) : BDS ne s'en sert pas, mc-rs non plus",
    "CreatePhotoPacket": "réservé à l'Education Edition (Mojang : photos du portfolio, « EDU ») : BDS ne s'en sert pas, mc-rs non plus",
    "CodeBuilderSourcePacket": "réservé à l'Education Edition (Mojang : « EDU exclusive ») : BDS ne s'en sert pas, mc-rs non plus",
    "EducationSettingsPacket": "réservé à l'Education Edition (Mojang : EducationLevelSettings) : BDS ne s'en sert pas, mc-rs non plus",
    "EduUriResourcePacket": "réservé à l'Education Edition (Mojang : Edu Shared Uri Resource) : BDS ne s'en sert pas, mc-rs non plus",
    "CodeBuilderPacket": "réservé à l'Education Edition (gophertunnel `code_builder.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "LessonProgressPacket": "réservé à l'Education Edition (gophertunnel `lesson_progress.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "AgentAction": "agent du Code Builder, Education Edition (gophertunnel `agent_action.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "AgentAnimation": "agent du Code Builder, Education Edition (gophertunnel `agent_animation.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "EditorNetworkPacket": "mode éditeur seulement (Mojang : « Editor specific ») : BDS ne s'en sert pas, mc-rs non plus",
    "ServerboundDiagnosticsPacket": "télémétrie du profileur des créateurs (Mojang : ProfilerLite et option créateur) : BDS ne s'en sert pas, mc-rs non plus",
    "PlayerVideoCapturePacket": "commande de test (Mojang : « Used by a test command ») : BDS ne s'en sert pas, mc-rs non plus",
    "SimulationTypePacket": "mode boîte à outils, pas encore pris en charge (Mojang) : BDS ne s'en sert pas, mc-rs non plus",
    "DebugInfoPacket": "informations de débogage (Mojang : affichage ImGui) : BDS ne s'en sert pas, mc-rs non plus",
    "ClientBoundDebugRendererPacket": "cube de débogage (gophertunnel `client_bound_debug_renderer.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "PurchaseReceipt": "achats du Marketplace des serveurs partenaires (gophertunnel `purchase_receipt.go`) : BDS ne s'en sert pas, mc-rs non plus",
    "SetTime": "/time set : BDS 1.26.70.3 envoie SyncWorldClocks (harnais commandes et evenements), SetTime absent des 52 suites",
    "SetPlayerGameType": "/gamemode : BDS 1.26.70.3 envoie UpdatePlayerGameType (suite joueur), SetPlayerGameType absent des 52 suites",
    "SpawnExperienceOrb": "orbes d'expérience : BDS 1.26.70.3 les crée par AddActor (minecraft:xp_orb, huit suites dont survie-vie et invocations), SpawnExperienceOrb absent des 52 suites",
    "HurtArmor": "armure abîmée : BDS 1.26.70.3 envoie PlayerArmourDamage (survie-combat/armure-brisee), HurtArmor absent des 52 suites",
}


# Packets a passing harness compares while it ignores a field that differs from BDS (doc 38, table of the ignored
# fields): partial, whatever the harness says, until the field matches.
FIELD_GAPS = {
    "CommandBlockUpdate": "édition et exécution mesurées sur bloc (command-blocks/chain), cible wagonnet non prise en charge",
    "StartGame": "DayCycleLockTime : 0 chez mc-rs, 2 ou 10 chez BDS selon les jeux de relevés, cycle du jour actif ; règle non trouvée, champ ignoré par le banc",
    "PlayerList": "Trusted du skin : vrai chez mc-rs ; BDS l'envoie faux dans 882 relevés, vrai dans reglages-serveur et absent dans administration ; règle non trouvée, à relever avec un client connecté par Xbox (le mettre à faux pourrait masquer les skins)",
    "CorrectPlayerMovePredictionPacket": "OnGround ignoré dans nage/suivre-* : mc-rs le tire du drapeau VerticalCollision, que le bot lève aussi dans l'eau et la lave ; à tirer de la simulation de mc-rs, après avoir refait ces harnais avec un bot qui ne le lève plus dans les liquides",
    "MapData": "marqueur du joueur sur une carte agrandie : X = -63 chez mc-rs, -64 chez BDS sur la carte d'échelle 1 (cartes/agrandissement) ; mc-rs garde la formule de l'échelle 0 (shortcut: dans map/mod.rs)",
}


GOPHERTUNNEL_IDS = os.path.join(ROOT, ".reference", "gophertunnel", "minecraft", "protocol", "packet", "id.go")
BDS_PACKETS = os.path.join(ROOT, "dev-docs", "inventaire", "paquets-bds.json")


def gophertunnel_ids():
    """Identifiant de chaque paquet sous son nom gophertunnel (`IDSubChunk` : 174), lu dans `id.go` : les captures
    et le banc nomment les paquets comme gophertunnel, qui n'emploie pas toujours le nom Mojang (`SubChunkPacket`,
    `LegacyTelemetryEvent`)."""
    ids = {}
    iota, offset = 0, 0
    block = open(GOPHERTUNNEL_IDS, encoding="utf-8").read()
    block = block[block.index("const (") + len("const (") : block.index("\n)")]
    for line in block.splitlines():
        line = line.split("//")[0].strip()
        if not line:
            continue
        m = re.match(r"(ID\w+|_)(?:\s*=\s*iota\s*\+\s*(\d+))?$", line)
        if not m:
            continue
        if m.group(2) is not None:
            offset = int(m.group(2))
        if m.group(1) != "_":
            ids[m.group(1)[2:]] = iota + offset
        iota += 1
    return ids


def bds_observed_packets(mojang_ids):
    """Identifiants des paquets que BDS a envoyés ou reçus : banc de parité (`paquets-bds.json`, écrit par
    `bds_packets.py`), captures et statistiques réseau de `.reference/bds`. Rend {identifiant: preuve}."""
    seen = {}
    if os.path.exists(BDS_PACKETS):
        bench = read_json(BDS_PACKETS)
        for value, e in bench["packets"].items():
            suites = e["suites"]
            seen[int(value)] = f"banc : {e['count']} paquet(s), suites {', '.join(suites[:3])}" + (
                f" et {len(suites) - 3} autre(s)" if len(suites) > 3 else ""
            )
    by_name = gophertunnel_ids()
    for name, value in mojang_ids.items():
        by_name.setdefault(name, value)
        by_name.setdefault(name.removesuffix("Packet"), value)
    for path in glob.glob(os.path.join(BDS_REFERENCE, "**", "packet-statistics.txt"), recursive=True):
        for name in re.findall(r"^\d+\s+([A-Za-z]+)Packet\b", open(path, encoding="utf-8", errors="replace").read(), re.M):
            if name in by_name:
                seen.setdefault(by_name[name], "statistiques réseau de BDS")
    for path in glob.glob(os.path.join(BDS_REFERENCE, "captures", "**", "*.jsonl"), recursive=True):
        # Le même dossier garde les captures de mc-rs, faites pour comparer (`mcrs_…`, `mc-rs-…`).
        rel = os.path.relpath(path, BDS_REFERENCE).lower()
        if path.endswith(".typed.jsonl") or "mcrs" in rel or "mc-rs" in rel:
            continue
        for line in open(path, encoding="utf-8", errors="replace"):
            m = re.search(r'"name":"([A-Za-z]+)"', line)
            if m and m.group(1) in by_name:
                seen.setdefault(by_name[m.group(1)], "captures de BDS")
    return seen


def packets(sources, harnesses):
    version = minecraft_version()
    tag = f"v{version}"
    ids = json.loads(git_show(PROTOCOL_DOCS, tag, "json/MinecraftPacketIds.json"))
    proto = open(os.path.join(ROOT, "crates", "mc-rs-proto", "src", "packets", "mod.rs"), encoding="utf-8").read()
    module = proto[proto.index("pub mod packet_id") :]
    constants = {int(v, 0): n for n, v in re.findall(r"pub const ([A-Z0-9_]+): u32 = (0x[0-9a-fA-F]+|\d+);", module)}
    server_text = "\n".join(sources.values())
    mojang_ids = dict(zip(ids["enum"], ids["x-enum-binary-value"]))
    # Les harnais nomment les paquets comme gophertunnel (`PlayerHotBar`, `SubChunk`) : rapprochés par identifiant.
    by_name = gophertunnel_ids()
    for name, value in mojang_ids.items():
        by_name.setdefault(name, value)
    compared = {}
    for h in passing(harnesses):
        for p in h["packets"]:
            if p in by_name:
                compared.setdefault(by_name[p], h)
    observed = bds_observed_packets(mojang_ids)
    out = []
    for name, value in zip(ids["enum"], ids["x-enum-binary-value"]):
        if name in PACKET_MARKERS:
            continue
        description = ""
        # Schéma `<nom>Packet.json`, ou `<nom>.json` quand le nom Mojang finit déjà par Packet.
        for schema_name in (f"{name}Packet", name):
            try:
                description = json.loads(git_show(PROTOCOL_DOCS, tag, f"json/{schema_name}.json")).get("description", "")
                break
            except subprocess.CalledProcessError:
                continue
        lower = description.lower()
        if "server to client" in lower or "from the server" in lower or "server sends" in lower:
            direction = "envoyé par le serveur"
        elif "client to server" in lower or "from the client" in lower or "client sends" in lower:
            direction = "envoyé par le client"
        else:
            direction = ""
        constant = constants.get(value)
        used = constant is not None and re.search(rf"packet_id::{constant}\b", server_text)
        if constant is None:
            status, detail = "absent", " ; ".join(filter(None, [direction, "aucun identifiant dans mc-rs-proto"]))
        elif not used:
            status, detail = "absent", " ; ".join(filter(None, [direction, "décrit dans mc-rs-proto, jamais utilisé par le serveur"]))
        else:
            status, detail = "fait", " ; ".join(filter(None, [direction, f"utilisé par le serveur ({constant})"]))
        evidence = ""
        # Un harnais réussi prouve la parité, même pour un paquet que mc-rs ignore comme BDS (emote, enclume).
        if value in compared:
            status, evidence = "vérifié", proof(compared[value])
        if status in DONE and name in FIELD_GAPS:
            status, detail = "partiel", " ; ".join(filter(None, [detail, FIELD_GAPS[name]]))
        if status != "vérifié" and name in UNUSED_BY_BDS:
            status, detail = "fait", " ; ".join(filter(None, [direction, UNUSED_BY_BDS[name]]))
        if status == "absent":
            if value in observed:
                detail += f" ; BDS l'utilise ({observed[value]})"
            else:
                status = "à évaluer"
                detail += " ; jamais vu dans les captures de BDS (peut-être inutile en jeu normal)"
        out.append(item("Paquets", f"{name} ({value})", status, detail, evidence))
    return out, tag


def commands(harnesses, measured):
    """`measured` (table `measured_commands` de `mecaniques.toml`) : pour une commande balayée contre BDS, le harnais
    qui la prouve et le détail, pris quand ce harnais passe ; `gap` la laisse « partiel » avec sa cause."""
    data = read_json(os.path.join(ROOT, "scripts", "docs-site", "commands.json"))
    by_name = {f"{h['suite']}/{h['name']}": h for h in harnesses}
    used = {}
    for h in passing(harnesses):
        for c in h["commands"]:
            used.setdefault(c.lstrip("/").split()[0], h)
    out = []
    for c in data:
        if c["origin"] != "vanilla":
            continue
        if not c["handled"]:
            detail = measured.get(c["name"], {}).get("detail", "annoncée avec sa complétion, pas exécutée")
            out.append(item("Commandes", c["name"], "absent", detail))
            continue
        h = used.get(c["name"])
        detail = f"{c['forms']} forme(s)"
        bench = measured.get(c["name"], {})
        swept = by_name.get(bench.get("harness", ""))
        if swept and swept["passed"]:
            h, detail = swept, f"{detail} ; {bench['detail']}"
        status = "vérifié" if h else "fait"
        if bench.get("gap"):
            status, detail = "partiel", f"{detail} ; écart : {bench['gap']}"
        evidence = proof(h) if h else bench.get("evidence", "")
        out.append(item("Commandes", c["name"], status, detail, evidence))
    return out


def game_rules(mechanics, harnesses):
    text = open(os.path.join(SRC, "game_rules.rs"), encoding="utf-8").read()
    table = text[text.index("const VANILLA_RULES") :]
    table = table[: table.index("\n];")]
    names = re.findall(r'\(\s*"([A-Za-z]+)",\s*GameRuleValue::', table)
    block_rules = mechanics["command_block_rules"]
    block_tests = {h["name"]: h for h in passing(harnesses) if h["suite"] == "command-blocks"}
    rule_suite = [h for h in passing(harnesses) if h["suite"] == "survie-regles"]
    out = []
    for name in names:
        if name in block_rules:
            h = block_tests.get(block_rules[name])
            detail = "blocs de commande proches des joueurs dans le monde normal, hors wagonnets"
            out.append(item("Règles de jeu", name, "partiel", detail, proof(h) if h else "commands/blocks.rs"))
            continue
        h = next((h for h in rule_suite if any(name.lower() in c.lower() for c in h["commands"])), None)
        out.append(item("Règles de jeu", name, "vérifié" if h else "fait", "appliquée", proof(h) if h else ""))
    return out


# Entités de la liste vanilla que BDS 1.26.70.3 ne crée pas en jeu normal (définition `is_summonable` faux et aucune
# source hors Education Edition) : « fait » quand mc-rs refuse `/summon` comme BDS
# (harnais `entites/refus-*`).
NEVER_CREATED = {
    "minecraft:agent": "agent du Code Builder (Education Edition) : BDS ne le crée pas, /summon refusé",
    "minecraft:tripod_camera": "appareil photo (Education Edition) : BDS ne le crée pas, /summon refusé",
}


# Entities whose mechanic is missing, in whole or in part: (status, detail).
MISSING_MECHANIC: dict[str, tuple[str, str]] = {
    "minecraft:sulfur_cube": (
        "partiel",
        "apparition, œuf et seau comme BDS (suites entites et objets) ; à la mort du grand cube, mc-rs pose les petits à sa place, BDS les tire jusqu'à quatre blocs de lui (entites/*-sulfur_cube, position ignorée) ; sauts et comportements propres absents",
    ),
    "minecraft:vex": (
        "partiel",
        "invoqué par l'évocateur, vole et frappe ; monstres/vex échoue (18 et 19 décembre) : sur la durée du harnais, BDS touche le joueur deux fois, mc-rs une ; ne vise pas encore les villageois",
    ),
    "minecraft:ravager": (
        "partiel",
        "attaque retardée absente (delayed_attack : 0,75 s, coup à mi-course) : BDS joue attack.strong six ticks avant chaque coup, toutes les 31 ticks, mc-rs frappe comme un mob de mêlée (sons-melee/ravager)",
    ),
}


def entities(dump, sources, harnesses):
    server_text = "\n".join(sources.values())
    # Projectiles qui ont un type propre. Les charges tirées par les mobs (`Charge`) restent « citées » : leur
    # trajet n'a pas de référence BDS (raccourci noté dans projectile/mod.rs).
    body = function_bodies(sources["crates/mc-rs-server/src/projectile/mod.rs"], ["actor_type"])
    projectiles = set(re.findall(r'Self::[A-Za-z]+ => "(minecraft:[a-z_]+)"', body))
    # Entités qui ont leur propre module (`pub const ACTOR_TYPE` : œil de l'Ender).
    for path, text in sources.items():
        if path.startswith("crates/mc-rs-server/src/projectile/"):
            projectiles |= set(re.findall(r'pub const ACTOR_TYPE: &str = "(minecraft:[a-z_]+)"', text))
    summoned = {}
    for h in passing(harnesses):
        for c in h["commands"]:
            parts = c.lstrip("/").split()
            if len(parts) > 1 and parts[0] == "summon":
                ident = parts[1] if ":" in parts[1] else f"minecraft:{parts[1]}"
                summoned.setdefault(ident, h)
    # Suite `entites` (scripts/dev/entities_suite.py) : création comparée à BDS par `/summon` (`invocation-`), par
    # la source de l'entité (`source-` : canne à pêche, tir d'un mob…) ou refus de `/summon` (`refus-`).
    entity_bench = {}
    for h in passing(harnesses):
        if h["suite"] == "entites":
            for prefix in ("invocation-", "source-", "refus-"):
                if h["name"].startswith(prefix):
                    entity_bench.setdefault((prefix, "minecraft:" + h["name"][len(prefix) :]), h)
        # Entité créée par sa source dans une autre suite, quand le harnais compte ses AddActor.
        for actor in h["actors"]:
            entity_bench.setdefault(("source-", actor), h)
    # Then the harnesses that compare an entity's AddActor by its type, for entities no harness above created.
    for h in passing(harnesses):
        for actor in h["typed_actors"]:
            entity_bench.setdefault(("source-", actor), h)
    out = []
    for e in vanilla_data("entities"):
        ident = e["name"]
        mob = dump["mobs"].get(ident)
        created = entity_bench.get(("source-", ident)) or entity_bench.get(("invocation-", ident))
        if ident in NEVER_CREATED:
            refusal = entity_bench.get(("refus-", ident))
            status = "fait" if refusal else "absent"
            out.append(item("Entités", ident, status, NEVER_CREATED[ident], proof(refusal) if refusal else ""))
            continue
        # A missing mechanic keeps the entity partial even when a harness creates it.
        if ident in MISSING_MECHANIC:
            status, detail = MISSING_MECHANIC[ident]
        elif ident in dump.get("aliases", {}):
            status, detail = "fait", f"/summon crée {dump['aliases'][ident]}, comme BDS"
        elif ident == "minecraft:player":
            status, detail = "fait", "le joueur (connexion), pas un mob : /summon player refusé comme chez BDS"
            created = entity_bench.get(("refus-", ident))
        elif mob is not None:
            if mob["ai_profile"] == "Inert":
                status, detail = "fait", "entité sans IA (objet), créée et sauvegardée"
            else:
                status, detail = "fait", f"mob, IA « {mob['ai_profile']} »"
        elif ident in dump["summon_kinds"]:
            status, detail = "fait", "entité non vivante que /summon crée"
        elif ident in projectiles:
            status, detail = "fait", "projectile lancé par le joueur (projectile/mod.rs)"
        elif created:
            status, detail = "fait", "entité créée par sa source (objet du joueur, tir d'un mob)"
        elif f'"{ident}"' in server_text:
            status, detail = "partiel", "citée dans le code, sans type d'entité propre"
        else:
            status, detail = "absent", ""
        evidence = ""
        if status == "fait" and created:
            status, evidence = "vérifié", proof(created)
        elif status == "fait" and ident in summoned:
            status, evidence = "vérifié", proof(summoned[ident])
        out.append(item("Entités", ident, status, detail, evidence))
    return out


def mass_verdicts():
    """Verdict de chaque bloc du banc `blocs-masse` et réussite de son harnais, écrits par
    `scripts/dev/block_mass_suite.py report` (la suite se lance seule, hors du bloc « parity » de la doc 38)."""
    path = os.path.join(ROOT, "dev-docs", "inventaire", "blocs-masse.json")
    if not os.path.exists(path):
        return {}
    return {f"minecraft:{name}": v for name, v in read_json(path).items()}


def mass_status(status, detail, verdict):
    """Statut d'un bloc d'après le banc `blocs-masse` : harnais réussi, vérifié ; comparaisons du bloc conformes
    dans un harnais en écart, fait ; écart du bloc, partiel avec son premier écart."""
    if verdict is None or verdict["status"] == "non joué":
        return status, detail, ""
    evidence = f"banc : blocs-masse/{verdict['harness']}"
    if verdict["status"] == "conforme":
        return ("vérifié" if verdict["harness_passed"] else "fait"), detail + " ; pose et casse conformes à BDS", evidence
    first = verdict["diffs"][0] if verdict["diffs"] else "écart"
    return "partiel", f"{detail} ; écart avec BDS : {first}", evidence


# Placement alone does not cover flow, drying or the motion of entities in a column.
FLUID_CHECKS = {
    "minecraft:flowing_water": {
        "liquides": {"source-retiree", "casse-eau", "eau-tombe-sur-lave"},
        "liquides-nether": {"eau-evaporee"},
    },
    "minecraft:flowing_lava": {
        "liquides": {"source-lave-retiree", "lave-sur-eau", "eau-tombe-sur-lave"},
        "objets-brules": {"lave-coulante"},
    },
    "minecraft:bubble_column": {"colonnes-de-bulles": None},
}


def fluid_gaps(name, harnesses):
    checks = FLUID_CHECKS.get(name, {})
    return [
        f"{h['suite']}/{h['name']}"
        for h in harnesses
        if h["passed"] is False and h["suite"] in checks
        and (checks[h["suite"]] is None or h["name"] in checks[h["suite"]])
    ]


def blocks(dump, harnesses=()):
    mass = mass_verdicts()
    out = []
    for b in vanilla_data("blocks"):
        name = b["name"]
        info = dump["blocks"].get(name)
        if info is None:
            out.append(item("Blocs", name, "absent", "absent de la palette de mc-rs"))
            continue
        if info["bds_drops"] == info["states"]:
            drops_note = "drops relevés sur BDS"
        elif info["bds_drops"]:
            drops_note = f"drops relevés sur BDS pour {info['bds_drops']}/{info['states']} états"
        else:
            drops_note = "drops repris de PMMP"
        if info["with_behavior"]:
            share = "" if info["with_behavior"] == info["states"] else f", {info['with_behavior']}/{info['states']} états"
            status, detail = "fait", f"comportement codé{share} ; {drops_note}"
        else:
            # Citer le nom ne prouve rien : la génération et les tables citent presque tous les blocs.
            where = "absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant"
            status, detail = "à évaluer", f"{where} ; {drops_note}"
        status, detail, evidence = mass_status(status, detail, mass.get(name))
        gaps = fluid_gaps(name, harnesses)
        if gaps:
            status = "partiel"
            detail = f"{drops_note}. Écarts en jeu sur " + ", ".join(gaps)
            evidence = ", ".join(filter(None, (evidence, "doc 38, Liquides et colonnes de bulles")))
        out.append(item("Blocs", name, status, detail, evidence))
    return out


def given(h):
    """Objets donnés par les `/give` d'un harnais, sans `minecraft:`."""
    out = set()
    for c in h["commands"]:
        parts = c.lstrip("/").split()
        if len(parts) > 2 and parts[0] == "give":
            out.add(parts[2].removeprefix("minecraft:"))
    return out


def item_usage(harnesses):
    """État de chaque objet classé dans `objets.toml`, d'après la suite `objets` : harnais `pile-*` (pile reçue),
    `ramassage-*` (objet jeté puis ramassé), et harnais d'usage nommés d'après la catégorie de l'objet. Un objet
    donné en appoint par un harnais d'une autre catégorie (flèches de l'arc, os du loup) n'y gagne rien. Une
    catégorie qui a sa propre suite (`suite = "sacs"` dans `objets.toml`) y prend pour usage chaque harnais qui
    donne l'objet."""
    categories = tomllib.load(open(ITEM_CLASSES, "rb"))["category"]
    suite = [h for h in harnesses if h["suite"] == "objets"]
    out = {}
    for cat in categories:
        for name in cat["items"]:
            piles = [h for h in suite if h["name"].startswith("pile-") and name in given(h)]
            if "suite" in cat:
                uses = [h for h in harnesses if h["suite"] == cat["suite"] and name in given(h)]
            elif cat["gesture"] == "ramassage":
                uses = [h for h in suite if h["name"].startswith("ramassage-") and name in given(h)]
            else:
                uses = [h for h in suite if h["name"].startswith(cat["id"] + "-") and name in given(h)]
            out["minecraft:" + name] = (cat, piles, uses)
    return out


def concerns(h, name):
    """Vrai si l'échec du harnais `h` vaut pour l'objet `name`. Un harnais `pile-*` ou `ramassage-*` groupe
    plusieurs objets : son échec ne compte que pour ceux que son détail nomme (`minecraft:<objet>`), ou pour tous
    s'il n'en nomme aucun (nom d'objet de la réponse d'une commande, nombre de paquets)."""
    if not h["name"].startswith(("pile-", "ramassage-")):
        return True
    named = {n for n in given(h) if re.search(rf"minecraft:{re.escape(n)}\b", h["detail"])}
    return name in named or not named


def item_status(name, cat, piles, uses):
    """(état, détail, preuve) d'un objet classé."""
    kind = cat["name"].lower()
    ran = piles + uses
    if not ran or any(h["passed"] is None for h in ran):
        return "à évaluer", f"{kind} : suite objets pas encore lancée", ""
    failed = [h for h in ran if not h["passed"] and concerns(h, name)]
    if failed:
        gaps = " ; ".join(f"{h['name']} : {h['gap'][:160]}" for h in failed)
        return "partiel", f"{kind}, écart avec BDS ({gaps})", ", ".join(proof(h) for h in failed)
    evidence = ", ".join(proof(h) for h in ran)
    if not uses:
        return "partiel", f"{kind} : pile identique à BDS, usage non mesuré ({cat['gesture']})", evidence
    if cat["gesture"] == "ramassage":
        return "fait", f"{kind} : pile, jet et ramassage identiques à BDS", evidence
    return "vérifié", f"{kind} : pile et usage identiques à BDS", evidence


def items(dump, harnesses):
    """Objets qui ne sont pas des blocs. Les œufs d'apparition suivent leur mob ; les autres sont classés par usage
    dans `objets.toml` et mesurés par la suite `objets` du banc (`scripts/dev/items_usage_suite.py`)."""
    block_names = {b["name"] for b in vanilla_data("blocks")}
    usage = item_usage(harnesses)
    # Œufs utilisés sur le sol par la suite `entites` (harnais `oeuf-<œuf sans _spawn_egg>`).
    egg_bench = {
        h["name"].removeprefix("oeuf-"): h
        for h in passing(harnesses)
        if h["suite"] == "entites" and h["name"].startswith("oeuf-")
    }
    out = []
    for i in vanilla_data("items"):
        name = i["name"]
        if name in block_names:
            continue
        if name.endswith("_spawn_egg"):
            # Espèce que l'œuf fait sortir (`spawn_egg_list.rs`) : `evoker_spawn_egg` donne `evocation_illager`.
            mob = dump.get("eggs", {}).get(name)
            egg_proof = egg_bench.get(name.removeprefix("minecraft:").removesuffix("_spawn_egg"))
            if mob is None:
                out.append(item("Objets", name, "absent", "œuf d'apparition"))
            elif egg_proof:
                out.append(item("Objets", name, "vérifié", f"œuf d'apparition de {mob}", proof(egg_proof)))
            else:
                out.append(item("Objets", name, "fait", f"œuf d'apparition de {mob}"))
            continue
        if name in usage:
            out.append(item("Objets", name, *item_status(name.removeprefix("minecraft:"), *usage[name])))
            continue
        out.append(item("Objets", name, "à évaluer", "absent de dev-docs/inventaire/objets.toml"))
    return out


PMMP_POTIONS = os.path.join(ROOT, ".reference", "PocketMine-MP", "src", "data", "bedrock", "PotionTypeIds.php")


def potion_metas():
    """Méta de chaque type de potion du pack (`potion_type:nightvision`), d'après PMMP (`PotionTypeIds`, 0 à 42).
    Le pack écrit les noms sans souligné de PMMP (`nightvision` pour `NIGHT_VISION`) : la comparaison les ignore."""
    text = open(PMMP_POTIONS, encoding="utf-8").read()
    return {name.lower().replace("_", ""): int(meta) for name, meta in re.findall(r"const (\w+) = (\d+);", text)}


def brewing_coverage(harnesses):
    """Mélange (entrée, méta, réactif) → harnais `alambic/melanges-NN` qui passe et le brasse (brewing_suite.py)."""
    sys.path.insert(0, os.path.join(ROOT, "scripts", "dev"))
    import brewing_suite

    by_name = {h["name"]: h for h in passing(harnesses) if h["suite"] == "alambic"}
    covered = {}
    for index, group in enumerate(brewing_suite.groups(), 1):
        h = by_name.get(f"melanges-{index:02d}")
        if h:
            for item_id, meta, reagent, _ in group:
                covered[(item_id, meta, reagent)] = h
    return covered, brewing_suite.CONTAINER_INPUT_META


def brewing_recipes(rows, data, harnesses):
    """Recettes d'alchimie du pack rapprochées des mélanges relevés sur BDS (`potion_mixes`, `container_mixes`, sans
    identifiant) par entrée, réactif et sortie. Les types de potion récents, absents de PMMP (`wind_charged`,
    `freezing`…), prennent le méta de la sortie que BDS donne au même mélange, puis servent d'entrée aux suivants."""
    metas = potion_metas()
    # Le pack garde d'anciens noms de réactifs (`speckled_melon`) : renommés comme les objets d'un vieux monde.
    renamed = {}
    for schema in read_json(os.path.join(DATA, "item_id_upgrade_schema.json")):
        renamed.update(schema.get("renamedIds", {}))
    for _, _, j in rows:
        j["reagent"] = renamed.get(j["reagent"], j["reagent"])
    mixes = {}
    for m in data["potion_mixes"]:
        if m["input"]["item"] == "minecraft:potion":
            mixes[(m["input"]["meta"], m["reagent"]["item"])] = m["output"]["meta"]
    containers = {(m["input"], m["reagent"]): m["output"] for m in data["container_mixes"]}
    potion = lambda ref: ref.removeprefix("minecraft:potion_type:").replace("_", "")
    mix_rows = [r for r in rows if r[1] == "brewing_mix"]
    changed = True
    while changed:
        changed = False
        for _, _, j in mix_rows:
            source, target = potion(j["input"]), potion(j["output"])
            if source in metas and target not in metas and (metas[source], j["reagent"]) in mixes:
                metas[target] = mixes[(metas[source], j["reagent"])]
                changed = True
    covered, container_meta = brewing_coverage(harnesses)
    out = []
    for ident, label, j in rows:
        if label == "brewing_container":
            found = containers.get((j["input"], j["reagent"])) == j["output"]
            key = (j["input"], container_meta, j["reagent"])
        else:
            source, target = potion(j["input"]), potion(j["output"])
            found = source in metas and mixes.get((metas[source], j["reagent"])) == metas.get(target)
            key = ("minecraft:potion", metas.get(source), j["reagent"])
        if not found:
            out.append(item("Recettes", ident, "absent", f"{label} ; aucun mélange relevé sur BDS ne lui correspond"))
        elif key in covered:
            out.append(item("Recettes", ident, "vérifié", f"{label} ; brassé comme chez BDS", proof(covered[key])))
        else:
            out.append(item("Recettes", ident, "fait", f"{label} ; dans les mélanges relevés sur BDS"))
    return out


def recipes(harnesses):
    known = set()
    data = read_json(os.path.join(DATA, "recipes", "bds.json"))
    for key, rows in data.items():
        if isinstance(rows, list):
            known |= {r["id"] for r in rows if isinstance(r, dict) and "id" in r}
    out = []
    brewing = []
    for path in sorted(glob.glob(os.path.join(SAMPLES, "behavior_pack", "recipes", "*.json"))):
        j = read_lenient_json(path)
        kind = next(k for k in j if k.startswith("minecraft:recipe"))
        ident = j[kind]["description"]["identifier"]
        label = kind.removeprefix("minecraft:recipe_")
        if kind.startswith("minecraft:recipe_brewing"):
            brewing.append((ident, label, j[kind]))
        elif ident in known:
            out.append(item("Recettes", ident, "fait", f"{label} ; dans les recettes relevées sur BDS"))
        else:
            out.append(item("Recettes", ident, "absent", label))
    return out + brewing_recipes(brewing, data, harnesses)


def block_loot_owners():
    """Bloc de chaque table de butin nommée autrement que lui : `minecraft:loot` des blocs data-driven du pack
    (`shelf_mushroom_growth_0` et `_1` pour les deux valeurs de `growth` de `minecraft:shelf_mushroom`)."""
    owners = {}
    for path in glob.glob(os.path.join(SAMPLES, "behavior_pack", "blocks", "*.json")):
        try:
            block = read_json(path)["minecraft:block"]
        except (KeyError, ValueError):
            continue
        name = block.get("description", {}).get("identifier")
        parts = [block.get("components", {})] + [p.get("components", {}) for p in block.get("permutations", [])]
        for comps in parts:
            loot = comps.get("minecraft:loot")
            if isinstance(loot, str) and name:
                owners[loot.removeprefix("loot_tables/").removesuffix(".json")] = name
    return owners


def loot_tables(dump, harnesses=()):
    mass = mass_verdicts()
    # Tables tirées en masse par la suite `butin` (`scripts/dev/loot_suite.py report`).
    loot_path = os.path.join(ROOT, "dev-docs", "inventaire", "butin.json")
    loot = read_json(loot_path) if os.path.exists(loot_path) else {}
    owners = block_loot_owners()
    keys = set()
    for path in glob.glob(os.path.join(DATA, "loot_tables", "*.json")):
        keys |= set(read_json(path))
    base = os.path.join(SAMPLES, "behavior_pack", "loot_tables")
    out = []
    for path in sorted(glob.glob(os.path.join(base, "**", "*.json"), recursive=True)):
        rel = os.path.relpath(path, base).replace(os.sep, "/").removesuffix(".json")
        stem = rel.split("/")[-1]
        if rel.startswith("blocks/"):
            info = dump["blocks"].get(f"minecraft:{stem}") or dump["blocks"].get(owners.get(rel, ""))
            if info is None:
                out.append(item("Tables de butin", rel, "absent", "bloc absent de la palette"))
            elif info["bds_drops"]:
                out.append(item("Tables de butin", rel, "fait", "drops du bloc relevés sur BDS"))
            elif mass.get(f"minecraft:{stem}") and mass[f"minecraft:{stem}"]["status"] != "non joué":
                status, detail, evidence = mass_status(
                    "à évaluer", "table du pack vanilla ; casse relevée par le banc", mass[f"minecraft:{stem}"]
                )
                out.append(item("Tables de butin", rel, status, detail, evidence))
            else:
                out.append(item("Tables de butin", rel, "à évaluer", "drops du bloc repris de PMMP, pas relevés sur BDS"))
            continue
        tail = rel.split("/", 1)[1] if "/" in rel else rel
        if f"minecraft:{tail}" not in keys:
            out.append(item("Tables de butin", rel, "absent"))
            continue
        verdict = loot.get(rel)
        if verdict is None:
            out.append(item("Tables de butin", rel, "fait", "table du pack de BDS, tirage pas comparé"))
        elif verdict["passed"]:
            out.append(item("Tables de butin", rel, "vérifié", "tirée en masse par /loot, conforme à BDS",
                            f"banc : butin/{verdict['harness']}"))
        else:
            first = verdict["diffs"][0] if verdict["diffs"] else "écart"
            out.append(item("Tables de butin", rel, "partiel", f"écart avec BDS : {first}",
                            f"banc : butin/{verdict['harness']}"))
    return out


def trading():
    have = set(read_json(os.path.join(DATA, "trading.json")))
    base = os.path.join(SAMPLES, "behavior_pack", "trading")
    # Offres comparées à BDS par la suite `echanges` (`scripts/dev/loot_suite.py report`).
    verdicts_path = os.path.join(ROOT, "dev-docs", "inventaire", "echanges.json")
    verdicts = read_json(verdicts_path) if os.path.exists(verdicts_path) else {}
    out = []
    for path in sorted(glob.glob(os.path.join(base, "**", "*.json"), recursive=True)):
        rel = os.path.relpath(path, base).replace(os.sep, "/").removesuffix(".json")
        verdict = verdicts.get(rel)
        if rel not in have:
            out.append(item("Échanges", rel, "absent"))
        elif verdict is None:
            out.append(item("Échanges", rel, "fait"))
        elif verdict["passed"]:
            out.append(item("Échanges", rel, "vérifié", "offres de 20 villageois conformes à BDS",
                            f"banc : echanges/{verdict['harness']}"))
        else:
            first = verdict["diffs"][0] if verdict["diffs"] else "écart"
            out.append(item("Échanges", rel, "partiel", f"écart avec BDS : {first}",
                            f"banc : echanges/{verdict['harness']}"))
    return out


# Règles qui ne décrivent pas une espèce mais un groupe lancé par un événement du monde : suite du banc qui les
# mesure, et ce qu'elle vérifie.
SPAWN_EVENTS = {
    "minecraft:pillager_patrol": ("patrouilles-apparition", "patrouille lancée par `minecraft:pillager_patrols_event` "
                                  "(capitaine à bannière et suiveurs), comme BDS"),
}

# Écarts d'apparition relevés par les suites `apparition-*` et non corrigés, par espèce (doc 38, « Apparition naturelle »).
SPAWN_GAPS = {
    "minecraft:bat": "trop fréquente dans les grottes : 32 groupes contre 7 chez BDS sur quatre sites",
    "minecraft:blaze": "n'apparaît pas dans la forteresse du Nether (vallée des âmes), BDS si",
    "minecraft:cod": "trop fréquente sous la glace de l'océan gelé : 28 groupes contre 6 chez BDS",
    "minecraft:enderman": "dans l'End, BDS l'annonce souvent déjà téléporté, mc-rs là où il est créé",
    "minecraft:wither_skeleton": "n'apparaît pas dans la forteresse du Nether (vallée des âmes), BDS si",
    "minecraft:rabbit": "filtre de biome `is_snow_covered` toujours faux, à mesurer",
    "minecraft:armadillo": "champ `weight.rarity` ignoré, à mesurer",
    "minecraft:wolf": "champ `weight.rarity` ignoré, à mesurer",
}
# Groupes d'une espèce qu'il faut de chaque côté, sur les sites réussis, pour dire sa règle vérifiée.
SPAWN_MIN_GROUPS = 10


def spawn_measure(ident, harnesses):
    """État d'une règle d'après les groupes relevés (`apparition.json`, écrit par `spawn_report.py`) : vérifiée avec
    assez de groupes de l'espèce sur les sites sans écart, sinon faite, avec le nombre de groupes vus."""
    if ident in SPAWN_GAPS:
        return "partiel", f"écart avec BDS : {SPAWN_GAPS[ident]}", "dev-docs/inventaire/banc-apparition.md"
    sites = read_json(os.path.join(ROOT, "dev-docs", "inventaire", "apparition.json"))
    passed = {f"{h['suite']}/{h['name']}" for h in harnesses if h["passed"]}
    species = ident.removeprefix("minecraft:")
    seen, proofs = [0, 0], []
    for site, groups in sites.items():
        counts = [c for name, c in groups["species"].items() if species in name.split("+")]
        if site in passed and counts:
            seen = [seen[side] + sum(c[side] for c in counts) for side in (0, 1)]
            proofs.append((sum(c[0] for c in counts), site))
    if min(seen) >= SPAWN_MIN_GROUPS:
        best = ", ".join(site for _, site in sorted(proofs, reverse=True)[:3])
        detail = f"aucun écart au seuil du banc ({seen[0]} groupes chez BDS, {seen[1]} chez mc-rs)"
        return "vérifié", detail, f"banc : {best}"
    return "fait", (f"appliquée par le spawner ; trop peu de groupes pour conclure sur les sites réussis du banc "
                    f"({seen[0]} chez BDS, {seen[1]} chez mc-rs)"), ""


def spawn_rules(dump, harnesses=()):
    have = set(read_json(os.path.join(DATA, "spawn_rules.json")))
    out = []
    for path in sorted(glob.glob(os.path.join(SAMPLES, "behavior_pack", "spawn_rules", "*.json"))):
        j = read_lenient_json(path)
        ident = j["minecraft:spawn_rules"]["description"]["identifier"]
        if ident not in have:
            out.append(item("Règles d'apparition", ident, "absent", "règle absente des données"))
        elif ident in SPAWN_EVENTS:
            suite, detail = SPAWN_EVENTS[ident]
            played = [h for h in harnesses if h["suite"] == suite and h["passed"] is not None]
            if played and all(h["passed"] for h in played):
                out.append(item("Règles d'apparition", ident, "vérifié", detail, f"banc : {suite}"))
            elif played:
                failed = next(h for h in played if not h["passed"])
                out.append(item("Règles d'apparition", ident, "partiel", f"écart avec BDS : {failed['gap']}",
                                proof(failed)))
            else:
                out.append(item("Règles d'apparition", ident, "fait", detail))
        elif ident not in dump["mobs"]:
            out.append(item("Règles d'apparition", ident, "absent", "règle lue, entité inconnue du serveur"))
        else:
            out.append(item("Règles d'apparition", ident, *spawn_measure(ident, harnesses)))
    return out


# Ce qu'un biome placé comme chez BDS attend encore d'autres chantiers (surface, décor, minerais).
BIOME_LINKS = {
    "minecraft:dappled_forest": "reste au décor : terre grossière de surface et arbres",
    "minecraft:ice_caves": (
        "reste au décor : parois de calcite et de glace (surface noise_gradient) ; minerais : règles intrusive_* "
        "de 1.26.70 absentes de la passe souterraine"
    ),
    "minecraft:sulfur_caves": "reste au décor : parois de soufre et de cinabre (surface noise_gradient)",
}


def biomes(dump, harnesses):
    """Biomes : produits par un générateur de mc-rs (`generated_biomes` du relevé), et générés ou non par BDS d'après
    la suite `biomes` du banc (`/locate biome` sur une graine fixe, réponses de BDS dans
    `dev-docs/inventaire/biomes-bds.json`, écrit par `scripts/dev/biome_suite.py`). Un biome que BDS ne génère
    pas est fait quand mc-rs ne le génère pas non plus (harnais `locate-*` réussi) : il n'existe que pour le client.
    Un biome que les deux génèrent est vérifié quand les biomes autour du point trouvé par BDS sont les mêmes
    (harnais `colonne-*`)."""
    bds = read_json(os.path.join(ROOT, "dev-docs", "inventaire", "biomes-bds.json"))
    by_name = {h["name"]: h for h in harnesses if h["suite"] == "biomes"}
    generated = set(dump["generated_biomes"])
    defined = set(read_json(os.path.join(DATA, "biomes.json")))
    out = []
    for b in vanilla_data("biomes"):
        name = b["name"]
        short = name.removeprefix("minecraft:")
        answer = bds.get(name, {})
        locate, column = by_name.get(f"locate-{short}"), by_name.get(f"colonne-{short}")
        if name not in defined:
            out.append(item("Biomes", name, "absent", "inconnu de mc-rs (pas de définition dans data/biomes.json)"))
        elif not answer.get("found"):
            refused = " (absent de l'énumération de /locate)" if answer.get("refused") else ""
            if name in generated:
                out.append(item("Biomes", name, "partiel", f"généré par mc-rs ; BDS 1.26.70.3 ne le génère pas{refused}"))
            elif locate and locate["passed"]:
                detail = f"défini pour le client, BDS 1.26.70.3 ne le génère pas{refused}"
                out.append(item("Biomes", name, "fait", detail, proof(locate)))
            else:
                out.append(item("Biomes", name, "à évaluer", "défini pour le client ; ni généré par mc-rs, ni mesuré"))
        elif name not in generated:
            out.append(item("Biomes", name, "absent", "BDS 1.26.70.3 le génère hors expérience, mc-rs non"))
        elif column and column["passed"]:
            out.append(item("Biomes", name, "vérifié", "généré par mc-rs et par BDS, mêmes biomes au point trouvé par BDS", proof(column)))
        elif locate and locate["passed"]:
            # Écart connu du harnais de colonnes (frontière), sans le détail des colonnes.
            known = column["gap"].split(" biomes [")[0] if column else ""
            gap = f" ; {known[:1].lower()}{known[1:]}" if known else ""
            out.append(item("Biomes", name, "fait", f"généré par mc-rs et par BDS (/locate){gap}", proof(locate)))
        else:
            out.append(item("Biomes", name, "fait", "généré par mc-rs et par BDS"))
        if name in BIOME_LINKS:
            out[-1]["detail"] += f" ; {BIOME_LINKS[name]}"
    return out


def function_bodies(text, names):
    """Corps des fonctions `names` d'un fichier Rust (jusqu'à l'accolade fermante de même retrait)."""
    bodies = []
    for name in names:
        m = re.search(rf"^(\s*)(?:pub )?fn {name}\b", text, re.M)
        if m:
            close = re.search(rf"^{m.group(1)}\}}", text[m.end() :], re.M)
            bodies.append(text[m.start() : m.end() + (close.end() if close else len(text))])
    return "\n".join(bodies)


def kinds(domain, names, mapping, enum, sources, spec, client_side, measured, harnesses):
    """Effets et enchantements : connus du serveur, et appliqués par le code. Un type est appliqué si le code
    le lit dans l'état d'une entité ou d'un objet (`has`, `level`, `get`, `enchantment` sur ses effets ou ses
    enchantements), s'il a un bras de `match` hors des tables de définition, ou s'il apparaît dans une fonction
    d'application du fichier de définition. Donner l'effet (potion, nourriture, commande) ne compte pas.

    `measured` (tables `measured_effects` et `measured_enchantments` de `mecaniques.toml`) donne, pour un type
    mesuré contre BDS, l'état et le détail que prend le type quand son harnais passe."""
    by_name = {f"{h['suite']}/{h['name']}": h for h in harnesses}
    defining = spec["defining"]
    logic = function_bodies(sources[defining], spec["logic_functions"])
    others = {f: t for f, t in sources.items() if f != defining and f not in spec["excluded"]}
    out = []
    for name in names:
        short = name.removeprefix("minecraft:")
        variant = mapping.get(short)
        if variant is None:
            out.append(item(domain, name, "absent", "inconnu du serveur"))
            continue
        path = rf"(?:[\w:]*::)?(?:{enum}|E|Self)::{variant}\b"
        reading = re.compile(rf"\b(?:has|level|get|amplifier|enchantment|enchantment_level|level_of)\(\s*[^()]*?{path}|{path}\s*(?:\||=>)")
        files = sorted(f for f, t in others.items() if reading.search(t))
        if re.search(rf"\b{variant}\b", logic):
            files.insert(0, defining)
        if files:
            out.append(item(domain, name, "fait", "appliqué dans " + ", ".join(f.split("/src/")[-1] for f in files)))
        elif short in client_side:
            out.append(item(domain, name, "fait", "connu du serveur ; son effet est rendu par le client"))
        else:
            out.append(item(domain, name, "partiel", "connu du serveur (commande, potion, table), aucun code ne l'applique"))
        bench = measured.get(short)
        h = by_name.get(bench["harness"]) if bench else None
        if h and h["passed"]:
            out[-1] = item(domain, name, bench["status"], bench["detail"], proof(h))
    return out


EFFECTS_SPEC = {
    "defining": "crates/mc-rs-server/src/effects.rs",
    "logic_functions": ["apply_effect", "apply_interval", "tick"],
    "excluded": {"crates/mc-rs-server/src/brewing.rs"},
}
ENCHANTMENTS_SPEC = {
    "defining": "crates/mc-rs-server/src/enchantments.rs",
    "logic_functions": [],
    "excluded": {"crates/mc-rs-server/src/station/enchanting.rs"},
}


def mechanics_items(mechanics):
    out = []
    for m in mechanics.get("mechanic", []):
        out.append(item(f"Mécaniques : {m['group']}", m["name"], m["status"], m.get("detail", ""), m.get("evidence", "")))
    return out


# ── Sorties ───────────────────────────────────────────────────────────────────────────────────────


def summarize(entries):
    domains = {}
    for e in entries:
        d = domains.setdefault(e["domain"], {s: 0 for s in STATUSES})
        d[e["status"]] += 1
    return domains


def percent(counts):
    total = sum(counts.values())
    return 100 * sum(counts[s] for s in DONE) / total if total else 0


def fr(n, digits=0):
    return f"{n:,.{digits}f}".replace(",", "\u202f").replace(".", ",")


def french_spacing(line):
    """Espaces insécables de la typographie française, hors du code entre accents graves."""
    parts = line.split("`")
    for i in range(0, len(parts), 2):
        part = re.sub(r" ([:;!?%»])", "\u00a0\\1", parts[i])
        parts[i] = part.replace("« ", "«\u00a0")
    return "`".join(parts)


def write_markdown(domains, meta):
    lines = [
        "# Inventaire de BDS et état de mc-rs",
        "",
        f"Produit par `python scripts/dev/inventory/build_inventory.py` le {meta['date']}, ne pas modifier à la",
        "main. Les listes viennent de BDS et de Mojang : packs vanilla de `bedrock-samples` "
        f"{meta['samples']}, protocole au tag `{meta['protocol']}`, commandes annoncées par BDS 1.26.66.1. Les "
        "mécaniques du moteur, sans liste officielle, sont tenues dans "
        "[`inventaire/mecaniques.toml`](inventaire/mecaniques.toml). Détail de chaque élément : "
        "[`inventaire/inventaire.json`](inventaire/inventaire.json).",
        "",
        "## États",
        "",
        "- vérifié : fait, et un harnais du banc de parité qui l'exerce a réussi au dernier lancement complet ;",
        "- fait : le code le traite (requête au code ou aux données du serveur, voir le détail) ;",
        "- partiel : une partie seulement, dite dans le détail ;",
        "- à évaluer : le script ne sait pas trancher (bloc sans comportement codé, objet, paquet jamais vu chez",
        "  BDS, biome que ni BDS ni mc-rs ne génèrent) ;",
        "- absent : rien dans mc-rs.",
        "",
        "Le pourcentage compte « vérifié » et « fait » sur le total du domaine. Un domaine riche en « à évaluer »",
        "n'est pas mesuré : son pourcentage est un plancher.",
        "",
        "## Par domaine",
        "",
        "| Domaine | Total | Vérifié | Fait | Partiel | À évaluer | Absent | Fait ou vérifié |",
        "|---|---:|---:|---:|---:|---:|---:|---:|",
    ]
    for name, c in domains.items():
        total = sum(c.values())
        lines.append(
            f"| {name} | {total} | {c['vérifié']} | {c['fait']} | {c['partiel']} | {c['à évaluer']} | "
            f"{c['absent']} | {fr(percent(c))} % |"
        )
    lines += ["", "## Éléments absents ou partiels", ""]
    for name in domains:
        missing = [e for e in meta["entries"] if e["domain"] == name and e["status"] in ("absent", "partiel")]
        if not missing:
            continue
        lines.append(f"### {name}")
        lines.append("")
        for e in missing[:400]:
            detail = f" : {e['detail']}" if e["detail"] else ""
            lines.append(f"- `{e['id']}` ({e['status']}){detail}")
        if len(missing) > 400:
            lines.append(f"- … et {len(missing) - 400} de plus dans `inventaire.json`")
        lines.append("")
    open(OUT_MD, "w", encoding="utf-8", newline="\n").write("\n".join(french_spacing(line) for line in lines))


def write_html(domains, entries, meta):
    rows = "\n".join(
        f'<tr data-domain="{html.escape(e["domain"])}" data-id="{html.escape(e["id"].lower())}" data-status="{e["status"]}">'
        f"<td>{html.escape(e['domain'])}</td><td><code>{html.escape(e['id'])}</code></td>"
        f'<td><span class="s s-{["vérifié", "fait", "partiel", "à évaluer", "absent"].index(e["status"])}">'
        f"{e['status']}</span></td><td>{html.escape(e['detail'])}</td><td>{html.escape(e['evidence'])}</td></tr>"
        for e in entries
    )
    summary = "\n".join(
        f"<tr><td>{html.escape(n)}</td><td>{sum(c.values())}</td>"
        + "".join(f"<td>{c[s]}</td>" for s in STATUSES)
        + f'<td><div class="bar">'
        + "".join(
            f'<span class="s-{i}" style="width:{100 * c[s] / sum(c.values()):.2f}%"></span>' for i, s in enumerate(STATUSES)
        )
        + f"</div></td><td>{fr(percent(c))} %</td></tr>"
        for n, c in domains.items()
    )
    options = "".join(f"<option>{html.escape(n)}</option>" for n in domains)
    page = f"""<!DOCTYPE html>
<html lang="fr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Inventaire BDS de mc-rs</title>
<style>
:root {{ color-scheme: light dark; --bg: #fbfaf7; --fg: #1d1d1b; --muted: #6b6a66; --line: #dedbd3;
  --c0: #2f7d4f; --c1: #7bb36a; --c2: #d99a2b; --c3: #b9b6ad; --c4: #c2473a; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg: #171716; --fg: #ecebe6; --muted: #9c9a93; --line: #33322f;
  --c3: #5d5b55; }} }}
body {{ margin: 0 auto; max-width: 1200px; padding: 24px; font: 15px/1.45 system-ui, sans-serif; background: var(--bg);
  color: var(--fg); }}
h1 {{ font-size: 24px; margin: 0 0 4px; }} p {{ color: var(--muted); margin: 0 0 16px; }}
table {{ border-collapse: collapse; width: 100%; }} td, th {{ padding: 4px 8px; border-bottom: 1px solid var(--line);
  text-align: left; vertical-align: top; }} th {{ font-weight: 600; }}
td:nth-child(n+2):not(:nth-child(2)) {{ font-variant-numeric: tabular-nums; }}
.bar {{ display: flex; height: 10px; width: 220px; max-width: 100%; border-radius: 2px; overflow: hidden; }}
.s-0 {{ background: var(--c0); }} .s-1 {{ background: var(--c1); }} .s-2 {{ background: var(--c2); }}
.s-3 {{ background: var(--c3); }} .s-4 {{ background: var(--c4); }}
span.s {{ display: inline-block; padding: 0 6px; border-radius: 3px; color: #fff; white-space: nowrap; }}
span.s-3 {{ color: var(--fg); }}
.filters {{ display: flex; flex-wrap: wrap; gap: 8px; margin: 24px 0 8px; }}
.filters select, .filters input {{ font: inherit; padding: 4px 6px; min-width: 0; }}
.detail td {{ word-break: break-word; }} code {{ word-break: break-all; }}
.wrap {{ overflow-x: auto; overflow-y: hidden; }}
#wip {{ margin: 24px 0 0; }} #wip h2 {{ font-size: 18px; margin: 0 0 8px; }}
#wip ul {{ margin: 0; padding: 0 0 0 18px; }} #wip li {{ margin: 0 0 6px; overflow-wrap: anywhere; }}
#wip button {{ font: inherit; padding: 0; border: 0; background: none; color: inherit; font-weight: 600;
  text-decoration: underline; cursor: pointer; }}
#wip .muted, #wip .when {{ color: var(--muted); }}
span.wip {{ display: inline-block; margin: 0 0 0 6px; padding: 0 6px; border-radius: 3px; background: #2d6cb5; color: #fff;
  white-space: nowrap; }}
</style></head><body>
<h1>Inventaire de BDS et état de mc-rs</h1>
<p>{meta['date']} ; bedrock-samples {meta['samples']}, protocole {meta['protocol']} ; {len(entries)} éléments.</p>
<div class="wrap"><table>
<tr><th>Domaine</th><th>Total</th>{''.join(f'<th>{s.capitalize()}</th>' for s in STATUSES)}<th>Répartition</th><th>Fait ou vérifié</th></tr>
{summary}
</table></div>
<section id="wip"><h2>En cours</h2><div id="wip-list"></div></section>
<div class="filters">
<select id="d"><option value="">Tous les domaines</option>{options}</select>
<select id="s"><option value="">Tous les états</option>{''.join(f'<option>{s}</option>' for s in STATUSES)}<option value="wip">en cours</option></select>
<input id="q" type="search" placeholder="Chercher un identifiant ou un détail">
<span id="n"></span>
</div>
<div class="wrap"><table class="detail"><thead><tr><th>Domaine</th><th>Élément</th><th>État</th><th>Détail</th><th>Preuve</th></tr></thead>
<tbody id="t">{rows}</tbody></table></div>
<script src="en-cours.js"></script>
<script>
const rows = [...document.querySelectorAll('#t tr')];
const d = document.getElementById('d'), s = document.getElementById('s'), q = document.getElementById('q');
function apply() {{
  const text = q.value.toLowerCase(); let shown = 0;
  for (const r of rows) {{
    const status = s.value === 'wip' ? !!r.dataset.wip : !s.value || r.dataset.status === s.value;
    const ok = (!d.value || r.dataset.domain === d.value) && status && (!focus || r.dataset.wip === focus)
      && (!text || r.textContent.toLowerCase().includes(text));
    r.hidden = !ok; shown += ok;
  }}
  document.getElementById('n').textContent = shown + ' ligne(s)';
}}
for (const el of [d, s, q]) el.addEventListener('input', () => {{ focus = ''; apply(); }});
{WIP_SCRIPT}
</script></body></html>"""
    open(OUT_HTML, "w", encoding="utf-8", newline="\n").write(page)


# Chantiers en cours : la page relit `en-cours.js` (écrit par `en_cours.py`) toutes les 30 secondes.
WIP_SCRIPT = r"""
let focus = '';
function glob(p) {
  const re = p.toLowerCase().replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*').replace(/\?/g, '.');
  return new RegExp('^' + re + '$');
}
function when(iso) {
  const t = new Date(iso);
  return t.toLocaleDateString('fr-FR', { day: 'numeric', month: 'long' }) + ' à '
    + t.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
}
function paint(state) {
  for (const r of rows) {
    delete r.dataset.wip;
    r.querySelector('span.wip')?.remove();
  }
  const list = document.getElementById('wip-list');
  list.replaceChildren();
  const active = document.createElement('ul');
  for (const c of state.active) {
    let count = 0;
    for (const p of c.patterns) {
      const re = glob(p.pattern), dom = p.domain.toLowerCase();
      for (const r of rows) {
        if (r.dataset.wip || (dom && !r.dataset.domain.toLowerCase().includes(dom)) || !re.test(r.dataset.id)) continue;
        r.dataset.wip = c.name;
        const badge = document.createElement('span');
        badge.className = 'wip';
        badge.textContent = 'en cours';
        badge.title = c.name;
        r.children[2].append(badge);
        count++;
      }
    }
    const li = document.createElement('li');
    const name = document.createElement('button');
    name.textContent = c.name;
    name.title = 'Afficher ses éléments';
    name.onclick = () => { focus = c.name; d.value = ''; s.value = ''; q.value = ''; apply(); };
    li.append(name, ` : ${count} élément(s), `);
    const since = document.createElement('span');
    since.className = 'when';
    since.textContent = 'depuis le ' + when(c.since);
    li.append(since);
    if (c.note) li.append(`. ${c.note}`);
    active.append(li);
  }
  if (state.active.length) list.append(active);
  else {
    const none = document.createElement('p');
    none.textContent = 'Aucun chantier déclaré en ce moment.';
    list.append(none);
  }
  if (state.finished.length) {
    const head = document.createElement('p');
    head.className = 'muted';
    head.textContent = 'Terminés récemment :';
    const done = document.createElement('ul');
    for (const c of state.finished.slice(0, 5)) {
      const li = document.createElement('li');
      li.className = 'muted';
      li.textContent = `${c.name}, terminé le ${when(c.until)}` + (c.note ? `. ${c.note}` : '');
      done.append(li);
    }
    list.append(head, done);
  }
  apply();
}
function reload() {
  const el = document.createElement('script');
  el.src = 'en-cours.js?' + Date.now();
  el.onload = () => { paint(window.IN_PROGRESS); el.remove(); };
  el.onerror = () => { paint({ active: [], finished: [] }); el.remove(); };
  document.head.append(el);
}
paint(window.IN_PROGRESS || { active: [], finished: [] });
setInterval(reload, 30000);
"""


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--no-dump", action="store_true")
    args = parser.parse_args()
    if not args.no_dump:
        run_dump()
    dump = read_json(DUMP)
    mechanics = tomllib.load(open(MECHANICS, "rb"))
    sources = rust_sources()
    harnesses = bench()

    packet_entries, protocol_tag = packets(sources, harnesses)
    entries = (
        packet_entries
        + commands(harnesses, mechanics.get("measured_commands", {}))
        + game_rules(mechanics, harnesses)
        + entities(dump, sources, harnesses)
        + blocks(dump, harnesses)
        + items(dump, harnesses)
        + recipes(harnesses)
        + loot_tables(dump, harnesses)
        + trading()
        + spawn_rules(dump, harnesses)
        + biomes(dump, harnesses)
        + kinds(
            "Effets",
            [e["name"] for e in vanilla_data("effects")],
            dump["effects"],
            "EffectKind",
            sources,
            EFFECTS_SPEC,
            set(mechanics.get("client_side_effects", [])),
            mechanics.get("measured_effects", {}),
            harnesses,
        )
        + kinds(
            "Enchantements",
            [e["name"] for e in vanilla_data("enchantments")],
            dump["enchantments"],
            "EnchantmentKind",
            sources,
            ENCHANTMENTS_SPEC,
            set(),
            mechanics.get("measured_enchantments", {}),
            harnesses,
        )
        + mechanics_items(mechanics)
    )
    domains = summarize(entries)
    meta = {
        "date": datetime.date.today().isoformat(),
        "samples": samples_version(),
        "protocol": protocol_tag,
        "entries": entries,
    }
    os.makedirs(os.path.dirname(OUT_JSON), exist_ok=True)
    json.dump(
        {"date": meta["date"], "samples": meta["samples"], "protocol": protocol_tag, "domains": domains, "entries": entries},
        open(OUT_JSON, "w", encoding="utf-8", newline="\n"),
        ensure_ascii=False,
        indent=1,
    )
    write_markdown(domains, meta)
    write_html(domains, entries, meta)
    for name, c in domains.items():
        print(f"{name:40} {sum(c.values()):5}  {fr(percent(c), 1):>6} %  " + "  ".join(f"{s} {c[s]}" for s in STATUSES))


if __name__ == "__main__":
    sys.exit(main())
