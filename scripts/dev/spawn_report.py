"""Rapport des suites `apparition-*` pour l'inventaire, à partir de leurs relevés mis de côté.

    python scripts/dev/spawn_report.py <dossier du premier tour> [<dossier de la reprise>…]

Chaque dossier contient `<suite>/verdicts.json` et les journaux du banc (`*.log`). Un harnais rejoué remplace le
précédent. Écrit `dev-docs/inventaire/banc-apparition.md` (tableau lu par `inventory/build_inventory.py`) et
`dev-docs/inventaire/apparition.json` : pour chaque site, les groupes de chaque espèce [BDS, mc-rs].
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "dev-docs/inventaire"
SUITES = ["apparition-nuit", "apparition-jour", "apparition-jour-2", "apparition-grottes", "apparition-dimensions"]
TOTAL = re.compile(r"\[apparition\] BDS (\d+) groupes en \d+ s, mc-rs (\d+) en")
SPECIES = re.compile(r"\[apparition\]   (\S+) : BDS (\d+) \(.*?\), mc-rs (\d+) \(")
VERDICT = re.compile(r"(?:réussi|ÉCHEC) +(apparition-[a-z0-9-]+)/(\S+)")


def read_log(path):
    """Groupes par espèce de chaque harnais : le journal donne les relevés puis les verdicts, dans le même ordre."""
    sites, names = [], []
    for line in path.read_text(encoding="utf-8").splitlines():
        if m := TOTAL.search(line):
            sites.append({"total": [int(m[1]), int(m[2])], "species": {}})
        elif m := SPECIES.search(line):
            sites[-1]["species"][m[1]] = [int(m[2]), int(m[3])]
        elif m := VERDICT.search(line):
            names.append((m[1], m[2]))
    if len(sites) != len(names):
        raise SystemExit(f"{path} : {len(sites)} relevés pour {len(names)} verdicts")
    return dict(zip(names, sites))


def main(rounds):
    groups, verdicts = {}, {}
    for number, folder in enumerate(rounds):
        for log in sorted(folder.glob("apparition-*.log")):
            groups.update(read_log(log))
        for path in sorted(folder.glob("apparition-*/verdicts.json")):
            for v in json.loads(path.read_text(encoding="utf-8")):
                verdicts[(v["Suite"], v["Name"])] = {**v, "round": number}
    lines = []
    for suite in SUITES:
        rows = [v for (s, _), v in verdicts.items() if s == suite]
        lines += [f"### Suite `{suite}`", "", f"Fichier : `harnesses/87-{suite}.json`.", "",
                  "| Harnais | Domaine | Résultat | Écart |", "|---|---|---|---|"]
        for v in rows:
            gap = " ; ".join(d.removeprefix("apparitions : ") for d in v["Diffs"] or []) or v["Error"]
            state = "réussi" if v["Pass"] else "échoué"
            lines.append(f"| `{v['Name']}` | {v['Domain']} | {state} | {gap} |")
        lines.append("")
    done = sum(v["Pass"] for v in verdicts.values())
    report = OUT / "banc-apparition.md"
    text = report.read_text(encoding="utf-8")
    start = text.index("<!-- parity:début")
    start = text.index("\n", start) + 1
    end = text.index("<!-- parity:fin")
    head = f"\n**{len(verdicts)} harnais, {done} réussis, {len(verdicts) - done} échoués.**\n\n"
    report.write_text(text[:start] + head + "\n".join(lines) + "\n" + text[end:], encoding="utf-8", newline="\n")
    data = {f"{s}/{n}": g for (s, n), g in sorted(groups.items())}
    body = ",\n".join(f"  {json.dumps(k)}: {json.dumps(v)}" for k, v in data.items())
    (OUT / "apparition.json").write_text("{\n" + body + "\n}\n", encoding="utf-8", newline="\n")
    print(f"{done}/{len(verdicts)} réussis")


if __name__ == "__main__":
    main([Path(p) for p in sys.argv[1:]])
