"""Functions of a Rust source file and their length in lines, for `file_sizes.py`.

A function runs from the line of its `fn` keyword to the line of the brace that closes its body, comments
included. Strings, characters and comments are blanked first, so that a brace or a `fn` inside them counts for
nothing. A `fn` without a body (trait method, extern declaration) is not a function here.

Run alone, the file checks itself: `python scripts/dev/rust_functions.py`.
"""

import re

FN = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)")
RAW = re.compile(r'b?r(#*)"')


def blank(source: str) -> str:
    """The source with every comment, string and character literal replaced by spaces (newlines kept)."""
    out = list(source)
    i, n = 0, len(source)

    def wipe(start: int, end: int) -> None:
        for k in range(start, min(end, n)):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        c = source[i]
        if source.startswith("//", i):
            end = source.find("\n", i)
            end = n if end < 0 else end
            wipe(i, end)
            i = end
        elif source.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if source.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif source.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            wipe(i, j)
            i = j
        elif c in "br" and (raw := RAW.match(source, i)) and (i == 0 or not _ident(source[i - 1])):
            close = '"' + raw.group(1)
            end = source.find(close, raw.end())
            end = n if end < 0 else end + len(close)
            wipe(i, end)
            i = end
        elif c == '"':
            j = i + 1
            while j < n and source[j] != '"':
                j += 2 if source[j] == "\\" else 1
            wipe(i, j + 1)
            i = j + 1
        elif c == "'":
            # Character literal ('x', '\n', '\u{7f}'), or a lifetime ('a), which is left alone.
            if i + 1 < n and source[i + 1] == "\\":
                end = source.find("'", i + 2)
                end = n if end < 0 else end + 1
                wipe(i, end)
                i = end
            elif i + 2 < n and source[i + 2] == "'":
                wipe(i, i + 3)
                i += 3
            else:
                i += 1
        else:
            i += 1
    return "".join(out)


def _ident(c: str) -> bool:
    return c.isalnum() or c == "_"


def functions(source: str) -> list[tuple[str, int, int]]:
    """(name, first line, length in lines) of each function with a body, nested ones included."""
    text = blank(source)
    line_starts = [0] + [m.end() for m in re.finditer("\n", text)]

    def line_of(offset: int) -> int:
        lo, hi = 0, len(line_starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if line_starts[mid] <= offset:
                lo = mid
            else:
                hi = mid - 1
        return lo + 1

    found = []
    for match in FN.finditer(text):
        # The body is the first brace outside brackets and parentheses, unless a `;` ends the declaration first
        # (`[u8; 4]` in a signature is inside brackets).
        depth, j = 0, match.end()
        while j < len(text):
            c = text[j]
            if c in "([":
                depth += 1
            elif c in ")]":
                depth -= 1
            elif depth == 0 and c == ";":
                j = -1
                break
            elif depth == 0 and c == "{":
                break
            j += 1
        if j < 0 or j >= len(text):
            continue
        braces, k = 0, j
        while k < len(text):
            if text[k] == "{":
                braces += 1
            elif text[k] == "}":
                braces -= 1
                if braces == 0:
                    break
            k += 1
        first = line_of(match.start())
        found.append((match.group(1), first, line_of(k) - first + 1))
    return found


def _self_test() -> None:
    source = '''
/// fn doc { not counted
pub fn outer(x: [u8; 4]) -> u8 {
    let s = "fn fake() { {";
    let c = '{';
    let r = r#"}"#;
    fn inner<'a>(v: &'a str) -> &'a str {
        v
    }
    /* } */ x[0]
}
trait T {
    fn declared(&self);
}
'''
    got = {name: (first, length) for name, first, length in functions(source)}
    assert got == {"outer": (3, 9), "inner": (7, 3)}, got


if __name__ == "__main__":
    _self_test()
    print("rust_functions: ok")
