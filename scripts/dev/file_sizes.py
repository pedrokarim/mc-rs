"""Size of the Rust source files of the workspace, to spot files that grow too large.

Counts the lines of every `.rs` file under `crates/`, without `crates/vendor/` (third-party code) and
`target/`. Files whose first line carries `@generated` are tables written by a generator: they are listed apart
and left out of the totals.

Usage, from the repository root:
    python scripts/dev/file_sizes.py            # distribution and the 25 largest files
    python scripts/dev/file_sizes.py --top 50   # the 50 largest
    python scripts/dev/file_sizes.py --min 1000 # every file of 1000 lines or more
"""

import argparse
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2] / "crates"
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


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--top", type=int, default=25, help="number of largest files to list")
    parser.add_argument("--min", type=int, help="list every file with at least this many lines instead")
    args = parser.parse_args()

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
