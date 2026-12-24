"""Check that the code shown in the documentation is code that compiles.

A fenced block that follows `<!-- excerpt of <path> -->` must appear in that
file, line for line (indentation aside). The file is an integration test,
so what the page shows is compiled and run by `cargo test`.
"""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
EXCERPT = re.compile(r"<!-- excerpt of (\S+) -->\n```[^\n]*\n(.*?)\n```", re.DOTALL)


def lines_of(text: str) -> list[str]:
    return [line.strip() for line in text.splitlines() if line.strip()]


def contains(haystack: list[str], needle: list[str]) -> bool:
    width = len(needle)
    return any(haystack[at:at + width] == needle for at in range(len(haystack) - width + 1))


def main() -> int:
    failures = []
    excerpts = 0
    for page in sorted((ROOT / "docs").glob("*.md")):
        for path, code in EXCERPT.findall(page.read_text()):
            source = lines_of((ROOT / path).read_text())
            # A block may show several separate pieces, divided by blank lines.
            for piece in re.split(r"\n\s*\n", code):
                excerpts += 1
                if not contains(source, lines_of(piece)):
                    failures.append(f"{page.name}: not found in {path}:\n{piece}\n")
    if excerpts == 0:
        failures.append("no excerpt found: the marker or this script is broken")
    for failure in failures:
        print(failure, file=sys.stderr)
    print(f"{excerpts} documentation excerpts checked, {len(failures)} failed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
