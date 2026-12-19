#!/usr/bin/env python3
"""Checks the docs: every relative link and #anchor resolves, every top-level
doc is routed from AGENTS.md, status.md stays short, and the docs an agent
reads never link into docs/learn/ or docs/history/ (those are for people).

Run from anywhere: python3 scripts/check-docs.py  (exit 1 on problems)
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"
STATUS_MAX_WORDS = 350
# Folders an agent's docs must not link to (not useful as context).
OFF_ROUTE = ("learn", "history")

LINK = re.compile(r"\]\(([^)\s]+)\)")
FENCE = re.compile(r"^\s*(```|~~~)")


def files():
    yield ROOT / "AGENTS.md"
    yield ROOT / "README.md"
    yield from sorted(DOCS.rglob("*.md"))


def prose(path, keep_code=False):
    """Lines outside code fences, with inline code removed unless asked."""
    in_fence = False
    for n, line in enumerate(path.read_text().splitlines(), 1):
        if FENCE.match(line):
            in_fence = not in_fence
            continue
        if not in_fence:
            yield n, line if keep_code else re.sub(r"`[^`]*`", "", line)


def slug(heading):
    """GitHub's heading anchor."""
    s = heading.strip().lower().replace("`", "")
    s = re.sub(r"[^\w\- ]", "", s)
    return s.replace(" ", "-")


def anchors(path):
    seen, out = {}, set()
    for _, line in prose(path, keep_code=True):
        m = re.match(r"#+\s+(.*)", line)
        if m:
            base = slug(m.group(1))
            k = seen.get(base, 0)
            seen[base] = k + 1
            out.add(base if k == 0 else f"{base}-{k}")
    return out


def main():
    problems = []
    for path in files():
        rel = path.relative_to(ROOT)
        on_route = not any(part in OFF_ROUTE for part in rel.parts)
        for n, line in prose(path):
            for target in LINK.findall(line):
                if re.match(r"[a-z]+:", target):
                    continue
                file, _, anchor = target.partition("#")
                dest = (path.parent / file).resolve() if file else path
                where = f"{rel}:{n}: {target}"
                if not dest.exists():
                    problems.append(f"{where}: no such file")
                    continue
                if anchor and dest.suffix == ".md" and anchor not in anchors(dest):
                    problems.append(f"{where}: no such heading")
                dest_rel = dest.relative_to(ROOT) if dest.is_relative_to(ROOT) else dest
                if on_route and any(p in OFF_ROUTE for p in Path(dest_rel).parts):
                    if path.name != "README.md" and rel != Path("AGENTS.md"):
                        problems.append(f"{where}: agent doc links into learn/ or history/")

    agents = (ROOT / "AGENTS.md").read_text()
    for doc in sorted(DOCS.glob("*.md")):
        if f"docs/{doc.name}" not in agents:
            problems.append(f"docs/{doc.name}: not routed from AGENTS.md")

    words = len((DOCS / "status.md").read_text().split())
    if words > STATUS_MAX_WORDS:
        problems.append(f"docs/status.md: {words} words (max {STATUS_MAX_WORDS})")

    for p in problems:
        print(p)
    print(f"{len(problems)} problem(s)")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
