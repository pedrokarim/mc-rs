#!/usr/bin/env python3
"""Suite de parité `biomes` (`bds_capture/harnesses/91-biomes.json`) et relevé des biomes que BDS génère.

    python scripts/dev/biome_suite.py [--results <dossier des résultats de la suite>]

Écrit un harnais `locate-<biome>` par biome vanilla (`/locate biome`, depuis (0, 120, 0) sur la graine du relevé des
biomes de la doc 14 ; `/execute in` pour le Nether et l'End) : succès et clé du message comparés, coordonnées
non comparées (BDS et mc-rs ne cherchent pas de la même façon).

Avec `--results` (dossier `results/biomes` d'un `bds-capture parity -only biomes`), lit les réponses de BDS et :
- ajoute un harnais `colonne-<biome>` par biome de l'Overworld que BDS trouve : téléportation au point trouvé,
  biomes de 3 × 3 colonnes espacées de 8 blocs à l'altitude que donne BDS ;
- écrit `dev-docs/inventaire/biomes-bds.json` (biome trouvé ou non par BDS, et où), que lit
  `inventory/build_inventory.py`.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VANILLA = ROOT / ".reference/bedrock-samples/metadata/vanilladata_modules/mojang-biomes.json"
SUITE = ROOT / "scripts/dev/bds_capture/harnesses/91-biomes.json"
BDS_TABLE = ROOT / "dev-docs/inventaire/biomes-bds.json"
SEED = "4817747595384169343"

NETHER = {"hell", "soulsand_valley", "crimson_forest", "warped_forest", "basalt_deltas"}
# Biomes que BDS ne trouve pas depuis l'origine (rayon de recherche plus court que celui de mc-rs) : cherchés
# depuis le point où mc-rs les trouve.
SEARCH_FROM = {"mushroom_island": (4288, 70, 3536), "frozen_peaks": (-976, 70, -3872)}
# Écarts connus, d'après la passe du 2026-12-17.
NOT_GENERATED = "Biome de BDS 1.26.70.3 absent du générateur de mc-rs (liste de paramètres de Java 1.21)."
BORDER = (
    "Point de /locate au bord du biome (premier point touché par la recherche) : une colonne du bord diffère, "
    "comme les 3 % de frontières de la doc 14."
)
KNOWN = {
    "locate-dappled_forest": NOT_GENERATED,
    "locate-ice_caves": NOT_GENERATED,
    "locate-sulfur_caves": NOT_GENERATED,
    "colonne-dappled_forest": NOT_GENERATED,
    "colonne-ice_caves": NOT_GENERATED,
    "colonne-sulfur_caves": NOT_GENERATED,
    "colonne-cherry_grove": BORDER,
    "colonne-deep_dark": BORDER,
    "colonne-dripstone_caves": BORDER,
    "colonne-frozen_river": BORDER,
    "colonne-mesa_bryce": BORDER,
    "colonne-warm_ocean": BORDER,
}


def bds_answer(results: Path, short: str) -> dict | None:
    """Réponse de BDS au harnais `locate-<short>` : trouvé (et où), pas trouvé, ou nom refusé."""
    path = results / f"bds_locate-{short}.jsonl"
    if not path.exists():
        return None
    for line in path.open(encoding="utf-8"):
        packet = json.loads(line)
        if packet["name"] != "CommandOutput":
            continue
        message = packet["packet"]["OutputMessages"][0]
        key = message["Message"]
        if key == "commands.locate.biome.success":
            return {"found": True, "at": [int(v) for v in message["Parameters"][1:4]]}
        if key == "commands.locate.biome.fail":
            return {"found": False}
        return {"found": False, "refused": key}
    return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--results", type=Path, help="dossier results/biomes d'un banc de la suite")
    args = parser.parse_args()

    names = sorted(b["name"] for b in json.loads(VANILLA.read_text(encoding="utf-8"))["data_items"])
    harnesses = []
    for full in names:
        short = full.removeprefix("minecraft:")
        dimension = "nether" if short in NETHER else "the_end" if short == "the_end" else None
        command = f"/locate biome {full}"
        if dimension:
            command = f"/execute in {dimension} run locate biome {full}"
        elif short in SEARCH_FROM:
            x, y, z = SEARCH_FROM[short]
            command = f"/execute positioned {x} {y} {z} run locate biome {full}"
        harnesses.append(
            {
                "name": f"locate-{short}",
                "domain": "biomes",
                "steps": [{"command": command}],
                "settle": "3s",
                "compare": [
                    {
                        "packets": ["CommandOutput"],
                        "fields": ["SuccessCount", "OutputMessages.*.Message", "OutputMessages.*.Success"],
                    }
                ],
            }
        )

    table = {}
    if args.results:
        for full in names:
            short = full.removeprefix("minecraft:")
            answer = bds_answer(args.results, short)
            if answer is None:
                print(f"pas de réponse de BDS pour {full}", file=sys.stderr)
                return 1
            table[full] = answer
            if not answer["found"] or short in NETHER or short == "the_end":
                continue
            x, y, z = answer["at"]
            harnesses.append(
                {
                    "name": f"colonne-{short}",
                    "domain": "biomes",
                    "description": f"Biomes autour du point où BDS trouve {full} ({x}, {y}, {z}).",
                    "steps": [{"command": f"/tp @s {x}.5 320 {z}.5"}, {"wait_chunks": 2}, {"wait": "2s"}],
                    "compare": [{"biomes": {"from": [x - 8, y, z - 8], "to": [x + 8, y, z + 8], "step": 8}}],
                }
            )
        BDS_TABLE.write_text(json.dumps(table, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
        print(f"{BDS_TABLE.relative_to(ROOT)} : {sum(a['found'] for a in table.values())} biomes trouvés par BDS")

    for h in harnesses:
        if h["name"] in KNOWN:
            h["known"] = KNOWN[h["name"]]

    suite = {
        "suite": "biomes",
        "description": (
            f"Biomes demandés par /locate biome depuis (0, 120, 0), graine {SEED} (relevé des biomes, doc 14) : "
            "présence du biome et clé du message ; Nether et End par /execute in. Les coordonnées ne sont pas "
            "comparées (BDS et mc-rs ne cherchent pas de la même façon) : les harnais colonne-* comparent les biomes "
            "autour du point que BDS trouve. Écrite par scripts/dev/biome_suite.py."
        ),
        "world": {"seed": SEED, "generator": "noise", "gamemode": "creative", "difficulty": "peaceful"},
        "setup": [
            {"console": "gamerule doDaylightCycle false"},
            {"console": "gamerule doWeatherCycle false"},
            {"console": "gamerule doMobSpawning false"},
            {"command": "/tp @s 0.5 120 0.5"},
            {"wait_chunks": 2},
        ],
        "harnesses": harnesses,
    }
    SUITE.write_text(json.dumps(suite, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(f"{SUITE.relative_to(ROOT)} : {len(harnesses)} harnais")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
