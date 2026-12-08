#!/usr/bin/env python3
"""Restore H1 (ab, "father") word links in baruch.sqlite from KJV.bt8.

KJV.bt8 stores one signed number per tagged KJV token: positive is Greek,
negative is Hebrew, 0 is untagged. The original importer also treated -1 as
untagged, so every H1 token was dropped from verse_words. Those tokens are
the untagged gaps between neighbouring verse_words spans, so this script
inserts an H1 row over each gap and renumbers `i` in the touched verses.

A gap holding several H1 tokens ("thy fathers, nor thy fathers' fathers") is
split after each father word. The run fails without writing if any verse does
not line up with KJV.bt8, so it is safe to re-run on an already fixed file.

After running, rebuild the Word Study index (see data/README.md).
"""

from __future__ import annotations

import argparse
import re
import sqlite3
import struct
import sys
from collections import defaultdict
from pathlib import Path

VERSES = 31102
FATHER = re.compile(r"\b(?:fore)?fathers?(?:'s|')?", re.IGNORECASE)
EDGE = " \t,.;:!?"


def load_bt8(path: Path) -> list[tuple[int, ...]]:
    data = path.read_bytes()
    offs = struct.unpack(f"<{VERSES}I", data[: VERSES * 4])
    payload = data[VERSES * 4 :]
    out = []
    for i, start in enumerate(offs):
        end = offs[i + 1] if i + 1 < VERSES else len(payload)
        out.append(struct.unpack(f"<{(end - start) // 2}h", payload[start:end]))
    return out


def code(n: int) -> str:
    return f"G{n}" if n > 0 else f"H{-n}"


def trimmed(text: str, start: int, end: int) -> tuple[int, int]:
    while start < end and text[start] in EDGE:
        start += 1
    while end > start and text[end - 1] in EDGE:
        end -= 1
    return start, end


def split_gap(text: str, start: int, end: int, n: int) -> list[tuple[int, int]] | None:
    if n == 1:
        s, e = trimmed(text, start, end)
        return [(s, e)] if e > s else None
    ends = [m.end() for m in FATHER.finditer(text, start, end)]
    if len(ends) != n:
        return None
    pieces = []
    for cut in ends:
        s, e = trimmed(text, start, cut)
        if e <= s:
            return None
        pieces.append((s, e))
        start = cut
    return pieces


def plan(conn: sqlite3.Connection, bt8: list[tuple[int, ...]]):
    verses = conn.execute(
        "SELECT book, chapter, verse, text FROM verses ORDER BY book, chapter, verse"
    ).fetchall()
    if len(verses) != VERSES:
        sys.exit(f"expected {VERSES} verses, found {len(verses)}")
    rows = defaultdict(list)
    for book, chapter, verse, start, end, strongs in conn.execute(
        "SELECT book, chapter, verse, start, end_pos, strongs FROM verse_words"
        " ORDER BY book, chapter, verse, i"
    ):
        rows[(book, chapter, verse)].append((start, end, strongs))

    inserts: dict[tuple[int, int, int], list[tuple[int, int, str]]] = {}
    failures = []
    for (book, chapter, verse, text), nums in zip(verses, bt8):
        key = (book, chapter, verse)
        spans = rows[key]
        stored = [c for _, _, s in spans for c in s.split()]
        if "H1" in stored:
            sys.exit(f"{key} already has H1; this file looks fixed")
        expected = [code(n) for n in nums if n not in (0, -1)]
        if stored != expected:
            sys.exit(f"{key}: verse_words do not match KJV.bt8")
        if -1 not in nums:
            continue

        # Which verse_words row each tagged token landed in.
        owner: list[int | None] = []
        row, used = 0, 0
        for n in nums:
            if n in (0, -1):
                owner.append(None)
                continue
            while used >= len(spans[row][2].split()):
                row, used = row + 1, 0
            owner.append(row)
            used += 1
        # Each row as [start, end, [(token index, code)]].
        out = [[s, e, []] for s, e, _ in spans]
        for t, r in enumerate(owner):
            if r is not None:
                out[r][2].append((t, code(nums[t])))

        body_end = text.find(" {")
        body_end = len(text) if body_end < 0 else body_end
        j = 0
        while j < len(nums):
            if owner[j] is not None:
                j += 1
                continue
            k = j
            while k < len(nums) and owner[k] is None:
                k += 1
            run = list(range(j, k))
            j = k
            if all(nums[t] == 0 for t in run):
                continue
            if any(nums[t] == 0 for t in run):
                failures.append((key, "gap mixes H1 and untagged tokens"))
                continue
            prev = owner[run[0] - 1] if run[0] > 0 else None
            # Empty tokens after the gap were appended to the row before it.
            tail = []
            while k < len(nums) and owner[k] is not None and owner[k] == prev:
                tail.append(k)
                k += 1
            start = spans[prev][1] if prev is not None else 0
            end = spans[owner[k]][0] if k < len(nums) else body_end
            s, e = trimmed(text, start, end)
            if e <= s:
                # An H1 token with no English joins its neighbour, as other
                # empty tokens do ("forefathers", "fatherless").
                host = out[prev] if prev is not None else out[owner[k]]
                host[2] += [(t, "H1") for t in run]
                continue
            pieces = split_gap(text, start, end, len(run))
            if pieces is None:
                failures.append((key, repr(text[start:end])))
                continue
            new = [[ps, pe, [(t, "H1")]] for (ps, pe), t in zip(pieces, run)]
            if prev is not None:
                new[-1][2] += [c for c in out[prev][2] if c[0] in tail]
                out[prev][2] = [c for c in out[prev][2] if c[0] not in tail]
            out += new
        rebuilt = [
            (s, e, " ".join(c for _, c in sorted(codes)))
            for s, e, codes in sorted(out)
        ]
        if rebuilt != spans:
            inserts[key] = rebuilt
    return inserts, failures


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bt8", type=Path, required=True, help="path to KJV.bt8")
    ap.add_argument("--db", type=Path, default=Path("data/baruch.sqlite"))
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    conn = sqlite3.connect(args.db)
    inserts, failures = plan(conn, load_bt8(args.bt8))
    for key, why in failures:
        print(f"unplaced H1 at {key}: {why}", file=sys.stderr)
    if failures:
        sys.exit(f"{len(failures)} H1 tokens could not be placed")
    added = sum(s.split().count("H1") for v in inserts.values() for *_, s in v)
    print(f"{added} H1 links in {len(inserts)} verses")
    if args.dry_run:
        return
    with conn:
        for (book, chapter, verse), spans in inserts.items():
            conn.execute(
                "DELETE FROM verse_words WHERE book = ? AND chapter = ? AND verse = ?",
                (book, chapter, verse),
            )
            conn.executemany(
                "INSERT INTO verse_words (book, chapter, verse, i, start, end_pos, strongs)"
                " VALUES (?, ?, ?, ?, ?, ?, ?)",
                [
                    (book, chapter, verse, i, s, e, strongs)
                    for i, (s, e, strongs) in enumerate(spans)
                ],
            )
    conn.execute("VACUUM")


if __name__ == "__main__":
    main()
