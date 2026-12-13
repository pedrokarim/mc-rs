"""Les chantiers en cours, affichés sur la page de l'inventaire (`target/inventory/inventaire.html`).

Une conversation qui commence un chantier déclare les éléments de l'inventaire qu'elle traite ; à la fin,
elle le dit. La page lit l'état dans `target/inventory/en-cours.js` du dépôt principal, toutes les
30 secondes, sans être refaite : un worktree écrit donc dans le même fichier que `main`.

usage :
  python scripts/dev/inventory/en_cours.py start <chantier> <motif>... [--domaine D] [--note "…"]
  python scripts/dev/inventory/en_cours.py done <chantier> [--note "…"]
  python scripts/dev/inventory/en_cours.py list

Un motif suit la syntaxe des noms de fichiers (`*`, `?`) et se compare, sans tenir compte de la casse, à
l'identifiant de l'élément (`minecraft:*_sign`, `*panneau*`). `--domaine` limite les motifs aux domaines
dont le nom contient ce texte (`Blocs`, `Mécaniques`). Un motif qui ne trouve rien est refusé. Relancer
`start` avec le même chantier ajoute des motifs.

Le fichier d'état n'est pas versionné : il dit qui travaille sur quoi en ce moment, sur ce poste.
"""
import argparse
import datetime
import fnmatch
import json
import os
import subprocess
import sys

PREFIX = "window.IN_PROGRESS = "
KEEP_FINISHED = 15


def main_root():
    """Racine du dépôt principal, même lancé depuis un worktree."""
    common = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        capture_output=True,
        text=True,
        check=True,
        cwd=os.path.dirname(os.path.abspath(__file__)),
    ).stdout.strip()
    return os.path.dirname(common)


ROOT = main_root()
STATE = os.path.join(ROOT, "target", "inventory", "en-cours.js")
INVENTORY = os.path.join(ROOT, "dev-docs", "inventaire", "inventaire.json")


def now():
    return datetime.datetime.now().isoformat(timespec="minutes")


def load():
    if not os.path.exists(STATE):
        return {"active": [], "finished": []}
    text = open(STATE, encoding="utf-8").read().strip()
    return json.loads(text[len(PREFIX) :].rstrip(";"))


def save(state):
    os.makedirs(os.path.dirname(STATE), exist_ok=True)
    body = json.dumps(state, ensure_ascii=False, indent=1)
    tmp = STATE + ".tmp"
    open(tmp, "w", encoding="utf-8", newline="\n").write(f"{PREFIX}{body};\n")
    os.replace(tmp, STATE)


def matches(entries, pattern, domain):
    pattern = pattern.lower()
    return [
        e
        for e in entries
        if (not domain or domain.lower() in e["domain"].lower()) and fnmatch.fnmatchcase(e["id"].lower(), pattern)
    ]


def start(args):
    entries = json.load(open(INVENTORY, encoding="utf-8"))["entries"]
    new = []
    for pattern in args.patterns:
        found = matches(entries, pattern, args.domaine)
        if not found:
            sys.exit(f"Le motif « {pattern} » ne trouve aucun élément de l'inventaire.")
        new.append({"pattern": pattern, "domain": args.domaine or "", "count": len(found)})
    state = load()
    current = next((c for c in state["active"] if c["name"] == args.chantier), None)
    if current is None:
        current = {"name": args.chantier, "since": now(), "note": "", "patterns": []}
        state["active"].append(current)
    known = {(p["pattern"], p["domain"]) for p in current["patterns"]}
    current["patterns"] += [p for p in new if (p["pattern"], p["domain"]) not in known]
    if args.note:
        current["note"] = args.note
    save(state)
    for p in new:
        print(f"{args.chantier} : {p['pattern']} ({p['count']} élément(s))")


def done(args):
    state = load()
    current = next((c for c in state["active"] if c["name"] == args.chantier), None)
    if current is None:
        sys.exit(f"Aucun chantier en cours ne s'appelle « {args.chantier} ».")
    state["active"].remove(current)
    current["until"] = now()
    if args.note:
        current["note"] = args.note
    state["finished"] = ([current] + state["finished"])[:KEEP_FINISHED]
    save(state)
    print(f"{args.chantier} : terminé")


def show(_args):
    state = load()
    if not state["active"]:
        print("Aucun chantier en cours.")
    for c in state["active"]:
        patterns = ", ".join(p["pattern"] + (f" ({p['domain']})" if p["domain"] else "") for p in c["patterns"])
        print(f"{c['name']} (depuis {c['since']}) : {patterns}")


def parse():
    parser = argparse.ArgumentParser(description="Chantiers en cours, affichés sur la page de l'inventaire.")
    sub = parser.add_subparsers(required=True)
    p = sub.add_parser("start")
    p.add_argument("chantier")
    p.add_argument("patterns", nargs="+")
    p.add_argument("--domaine", default="")
    p.add_argument("--note", default="")
    p.set_defaults(run=start)
    p = sub.add_parser("done")
    p.add_argument("chantier")
    p.add_argument("--note", default="")
    p.set_defaults(run=done)
    p = sub.add_parser("list")
    p.set_defaults(run=show)
    return parser.parse_args()


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    args = parse()
    args.run(args)
