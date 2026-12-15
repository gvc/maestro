#!/usr/bin/env python3
"""Reads the output of `tmux capture-pane -e -p` and prints the screen as styled cells.

Two renderers can draw one screen with different escape sequences: one moves the cursor with tabs,
another repeats spaces, one resets a style before it sets the next. This prints each row as runs of
equal style, with tabs expanded, trailing unstyled blanks cut and style changes that paint no cell
dropped, so equal screens print equal text. A blank keeps only the looks that show on a blank:
its background, reverse video and underline.
"""
import re
import sys
import unicodedata

SGR = re.compile(r"\x1b\[([0-9;:]*)m")
CSI = re.compile(r"\x1b\[[0-9;:?]*[A-Za-ln-z]")


def apply(state, params):
    codes = params.replace(":", ";").split(";") if params else ["0"]
    i = 0
    while i < len(codes):
        c = int(codes[i] or 0)
        if c == 0:
            state.clear()
        elif c in (1, 2, 3, 4, 5, 7, 8, 9):
            state[f"a{c}"] = True
        elif c in (22, 23, 24, 25, 27, 28, 29):
            for k in ("a1", "a2") if c == 22 else (f"a{c - 20}",):
                state.pop(k, None)
        elif 30 <= c <= 37 or 90 <= c <= 97:
            state["fg"] = str(c)
        elif c == 39:
            state.pop("fg", None)
        elif 40 <= c <= 47 or 100 <= c <= 107:
            state["bg"] = str(c)
        elif c == 49:
            state.pop("bg", None)
        elif c in (38, 48):
            key = "fg" if c == 38 else "bg"
            if codes[i + 1] == "2":
                state[key] = "#%02x%02x%02x" % tuple(int(x) for x in codes[i + 2 : i + 5])
                i += 4
            else:
                state[key] = "c" + codes[i + 2]
                i += 2
        i += 1


def width(ch):
    if unicodedata.combining(ch):
        return 0
    return 2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1


def row(line, state):
    cells = []  # (char, style)
    col = 0
    pos = 0
    while pos < len(line):
        m = SGR.match(line, pos)
        if m:
            apply(state, m.group(1))
            pos = m.end()
            continue
        m = CSI.match(line, pos)
        if m:
            pos = m.end()
            continue
        ch = line[pos]
        pos += 1
        style = tuple(sorted(state.items()))
        if ch in " \t":
            # A blank shows only its background, reverse video and underline, not its text color.
            style = tuple((k, v) for k, v in style if k in ("bg", "a4", "a7", "a9"))
        if ch == "\t":
            while True:
                cells.append((" ", style))
                col += 1
                if col % 8 == 0:
                    break
            continue
        cells.append((ch, style))
        col += width(ch)
        if width(ch) == 2:
            cells.append(("", style))
    while cells and cells[-1][0] in (" ", "") and not any(k == "bg" for k, _ in cells[-1][1]):
        cells.pop()
    return cells


def show(cells):
    out = []
    run, style = "", None
    for ch, st in cells:
        if style is None or st != style:
            if run:
                out.append((style, run))
            run, style = "", st
        run += ch
    if run:
        out.append((style, run))
    parts = []
    for st, text in out:
        tag = ",".join(f"{k}={v}" if v is not True else k for k, v in st)
        parts.append(f"[{tag}]{text}" if tag else text)
    return "|".join(parts)


# tmux writes a style change only where the style changes, and a row can start in the style the
# row above ended in, so the style carries over from row to row.
carried = {}
for line in sys.stdin.read().split("\n"):
    print(show(row(line, carried)))
