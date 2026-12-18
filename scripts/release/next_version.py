"""Version of MC-RS, raised at every push to GitHub (rule: dev-docs/43-VERSIONS.md).

    python scripts/release/next_version.py            version the next push gets, from the commits of
                                                      origin/main..main and the version of Cargo.toml
    python scripts/release/next_version.py --apply    write that version into Cargo.toml and Cargo.lock
    python scripts/release/next_version.py history    replay the rule over every past push of main, read
                                                      from GitHub's activity API (needs `gh`)

Rule: a push with at least one `feat` commit (or a breaking change) raises the minor and resets the patch;
any other push raises the patch. The major stays 0 until Karim declares 1.0.
"""

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "pedrokarim/mc-rs"
SUBJECT = re.compile(r"([a-zA-Z]+)(\([^)]*\))?(!)?:")


def git(*args: str) -> str:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, encoding="utf-8",
                          check=True).stdout


def raises_minor(revision_range: str) -> bool | None:
    """True if the commits of the range raise the minor, False if only the patch, None if the range is empty."""
    log = git("log", "--format=%s%x1f%b%x1e", revision_range)
    commits = [entry.strip() for entry in log.split("\x1e") if entry.strip()]
    if not commits:
        return None
    for commit in commits:
        subject, _, body = commit.partition("\x1f")
        match = SUBJECT.match(subject)
        if match and (match.group(1).lower() == "feat" or match.group(3)):
            return True
        if "BREAKING CHANGE" in body:
            return True
    return False


def bump(version: str, minor: bool) -> str:
    major, minor_number, patch = (int(part) for part in version.split("."))
    return f"{major}.{minor_number + 1}.0" if minor else f"{major}.{minor_number}.{patch + 1}"


def cargo_version() -> str:
    with (ROOT / "Cargo.toml").open("rb") as f:
        return tomllib.load(f)["workspace"]["package"]["version"]


def next_version() -> str:
    minor = raises_minor("origin/main..main")
    if minor is None:
        sys.exit("main has no commit ahead of origin/main: nothing to push.")
    return bump(cargo_version(), minor)


def apply(version: str) -> None:
    manifest = ROOT / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    new_text, count = re.subn(r'(\[workspace\.package\][^\[]*?\nversion = ")[^"]+(")', rf"\g<1>{version}\g<2>",
                              text, count=1, flags=re.S)
    if count != 1:
        sys.exit("version of [workspace.package] not found in Cargo.toml")
    manifest.write_text(new_text, encoding="utf-8")
    # Refreshes the workspace crates in Cargo.lock without touching any dependency.
    subprocess.run(["cargo", "update", "--workspace", "--offline"], cwd=ROOT, check=True)


def history() -> None:
    raw = subprocess.run(
        ["gh", "api", "--paginate", f"repos/{REPOSITORY}/activity?per_page=100&activity_type=push"],
        capture_output=True, text=True, encoding="utf-8", check=True).stdout
    pushes = sorted(
        (event["timestamp"], event["after"])
        for page in re.findall(r"\[.*?\](?=\[|\s*$)", raw, re.S) for event in json.loads(page)
        if event["ref"] == "refs/heads/main")
    version, previous = None, None
    for timestamp, sha in pushes:
        minor = raises_minor(sha if previous is None else f"{previous}..{sha}")
        previous = sha
        if minor is None:
            continue
        version = "0.1.0" if version is None else bump(version, minor)
        print(f"{timestamp}  {sha[:8]}  {version}")
    print(f"{len(pushes)} pushes, current version {version}")


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    command = sys.argv[1] if len(sys.argv) > 1 else ""
    if command == "":
        print(next_version())
    elif command == "--apply":
        version = next_version()
        apply(version)
        print(version)
    elif command == "history":
        history()
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
