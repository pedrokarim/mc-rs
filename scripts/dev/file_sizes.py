"""Size of the Rust source files of the workspace, to spot files that grow too large.

Counts the lines of every `.rs` file under `crates/`, without `crates/vendor/` (third-party code) and
`target/`. Files whose first line carries `@generated` are tables written by a generator: they are listed apart
and left out of the totals.

Usage, from the repository root:
    python scripts/dev/file_sizes.py             # distribution and the 25 largest files
    python scripts/dev/file_sizes.py --top 50    # the 50 largest
    python scripts/dev/file_sizes.py --min 1000  # every file of 1000 lines or more
    python scripts/dev/file_sizes.py --functions # the longest functions (rust_functions.py)
    python scripts/dev/file_sizes.py --check     # fails when a file or a function outgrows the rule
    python scripts/dev/file_sizes.py --update    # lowers the limits of file_sizes_limits.toml after a split

The rule (AGENTS.md, "Taille des fichiers et des fonctions"): a file over FILE_LIMIT lines or a function over
FUNCTION_LIMIT lines does not grow. The ones already past it are listed in file_sizes_limits.toml with their size
of the day; --check fails when one of them grows or when another one passes the limit. The list only goes down:
--update lowers an entry that shrank and removes one split under the limit, it never adds nor raises one. A long
function moved to another file keeps its entry (same name, gone from its old file, not longer).
"""

import argparse
import pathlib
import sys
import tomllib

from rust_functions import functions

ROOT = pathlib.Path(__file__).resolve().parents[2] / "crates"
LIMITS = pathlib.Path(__file__).resolve().with_name("file_sizes_limits.toml")
FILE_LIMIT = 1000
FUNCTION_LIMIT = 150
BUCKETS = [(0, 50), (50, 200), (200, 500), (500, 1000), (1000, 2000), (2000, 3000), (3000, None)]


def measure(path: pathlib.Path) -> tuple[int, bool]:
    """Line count, and whether the file is a generated table."""
    with path.open(encoding="utf-8", errors="ignore") as source:
        first = source.readline()
        return (1 if first else 0) + sum(1 for _ in source), "@generated" in first


def collect() -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    code, generated = [], []
    for path in ROOT.rglob("*.rs"):
        relative = path.relative_to(ROOT)
        if relative.parts[0] == "vendor" or "target" in relative.parts:
            continue
        lines, is_generated = measure(path)
        (generated if is_generated else code).append((lines, relative.as_posix()))
    code.sort(reverse=True)
    generated.sort(reverse=True)
    return code, generated


def measure_all() -> tuple[dict[str, int], dict[str, int]]:
    """Lines of each file past FILE_LIMIT, and of each function past FUNCTION_LIMIT (`path::name`, the longest of
    the functions of that name in the file)."""
    code, _ = collect()
    files, fns = {}, {}
    for lines, name in code:
        if lines > FILE_LIMIT:
            files[name] = lines
        for fn, _, length in functions((ROOT / name).read_text(encoding="utf-8", errors="ignore")):
            if length > FUNCTION_LIMIT:
                key = f"{name}::{fn}"
                fns[key] = max(fns.get(key, 0), length)
    return files, fns


def read_limits() -> tuple[dict[str, int], dict[str, int]]:
    if not LIMITS.exists():
        return {}, {}
    data = tomllib.loads(LIMITS.read_text(encoding="utf-8"))
    return data.get("files", {}), data.get("functions", {})


def write_limits(files: dict[str, int], fns: dict[str, int]) -> None:
    def table(name: str, entries: dict[str, int]) -> str:
        rows = "".join(f'"{key}" = {value}\n' for key, value in sorted(entries.items()))
        return f"[{name}]\n{rows}"

    LIMITS.write_text(
        "# Files over 1000 lines and functions over 150 lines that were already there, with their size: they may\n"
        "# shrink, never grow. Written by `python scripts/dev/file_sizes.py --update`, which only lowers or removes.\n"
        "# Paths are relative to crates/; a function is `path::name`.\n\n"
        + table("files", files)
        + "\n"
        + table("functions", fns),
        encoding="utf-8",
        newline="\n",
    )


def check(update: bool) -> int:
    files, fns = measure_all()
    limit_files, limit_fns = read_limits()
    if update and not LIMITS.exists():
        write_limits(files, fns)
        print(f"{LIMITS.name} written: {len(files)} files, {len(fns)} functions")
        return 0
    failures, lowered = [], []
    for kind, current, limits, rule in (
        ("file", files, limit_files, FILE_LIMIT),
        ("function", fns, limit_fns, FUNCTION_LIMIT),
    ):
        # A function moved to another file keeps the entry it had: same name, old key gone from the code.
        gone = [key for key in limits if key not in current]
        for key, lines in sorted(current.items()):
            allowed = limits.get(key)
            if allowed is None and kind == "function":
                name = key.rsplit("::", 1)[1]
                old = next((g for g in gone if g.rsplit("::", 1)[1] == name and limits[g] >= lines), None)
                if old is not None:
                    gone.remove(old)
                    lowered.append(f"{kind} {old}: moved to {key}")
                    allowed = limits.pop(old)
                    limits[key] = allowed
            if allowed is None:
                failures.append(f"{kind} {key}: {lines} lines, over the limit of {rule}: split it")
            elif lines > allowed:
                failures.append(f"{kind} {key}: {lines} lines, {lines - allowed} more than its {allowed}: move the new code out")
            elif lines < allowed:
                lowered.append(f"{kind} {key}: {allowed} -> {lines}")
                limits[key] = lines
        for key in sorted(set(limits) - set(current)):
            lowered.append(f"{kind} {key}: under the limit, removed")
            del limits[key]
    for line in failures:
        print("FAIL " + line)
    if lowered:
        if update:
            write_limits(limit_files, limit_fns)
            print(f"{LIMITS.name} lowered:")
        else:
            print(f"Shrunk since {LIMITS.name} was written (run --update to lower it):")
        for line in lowered:
            print("  " + line)
    if not failures:
        print(f"ok: {len(files)} files over {FILE_LIMIT} lines and {len(fns)} functions over {FUNCTION_LIMIT}, none grew")
    return 1 if failures else 0


def longest_functions(count: int) -> None:
    code, _ = collect()
    rows = []
    for _, name in code:
        for fn, first, length in functions((ROOT / name).read_text(encoding="utf-8", errors="ignore")):
            rows.append((length, f"{name}:{first}", fn))
    rows.sort(reverse=True)
    over = sum(1 for length, _, _ in rows if length > FUNCTION_LIMIT)
    print(f"{len(rows)} functions, {over} over {FUNCTION_LIMIT} lines\n\nLongest functions:")
    for length, where, fn in rows[:count]:
        print(f"  {length:>6}  {fn}  ({where})")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--top", type=int, default=25, help="number of largest files or functions to list")
    parser.add_argument("--min", type=int, help="list every file with at least this many lines instead")
    parser.add_argument("--functions", action="store_true", help="list the longest functions")
    parser.add_argument("--check", action="store_true", help="fail when a file or a function outgrows the rule")
    parser.add_argument("--update", action="store_true", help="lower file_sizes_limits.toml after a split")
    args = parser.parse_args()

    if args.check or args.update:
        sys.exit(check(args.update))
    if args.functions:
        longest_functions(args.top)
        return

    code, generated = collect()
    total = sum(lines for lines, _ in code)
    print(f"{len(code)} files, {total} lines, {total // max(len(code), 1)} per file on average")
    for low, high in BUCKETS:
        count = sum(1 for lines, _ in code if lines >= low and (high is None or lines < high))
        label = f"{low}+" if high is None else f"{low}-{high - 1}"
        print(f"  {label:>10} lines: {count}")

    listed = [row for row in code if row[0] >= args.min] if args.min else code[: args.top]
    print("\nLargest files:" if not args.min else f"\nFiles of {args.min} lines or more:")
    for lines, name in listed:
        print(f"  {lines:>6}  {name}")

    if generated:
        print("\nGenerated tables (@generated, not counted above):")
        for lines, name in generated:
            print(f"  {lines:>6}  {name}")


if __name__ == "__main__":
    main()
