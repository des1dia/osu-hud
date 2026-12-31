#!/usr/bin/env python3
"""Prints the licenses of every library inside osu-hud.exe: tools/licenses.py > THIRD-PARTY.txt"""
import json, os, re, subprocess, sys

TARGET = "x86_64-pc-windows-gnu"
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


def run(*a):
    return subprocess.run(["cargo", *a], check=True, capture_output=True, text=True).stdout


used = {tuple(l.split()[:2]) for l in run("tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "--no-dedupe").splitlines() if l.strip()}
packages = json.loads(run("metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]
packages = sorted((p for p in packages if (p["name"], "v" + p["version"]) in used and p["name"] != "osu-hud"), key=lambda p: p["name"])


def texts(p):
    """License files: next to Cargo.toml, or deeper for the C and C++ code that a crate brings along."""
    top = os.path.dirname(p["manifest_path"])
    name = re.compile(r"(licen[cs]e|copying|notice|copyright|unlicense|ofl|ufl)", re.I)
    out = []
    for d, dirs, files in os.walk(top):
        if d[len(top):].count(os.sep) > 4:
            dirs[:] = []
        dirs[:] = sorted(x for x in dirs if x not in ("target", ".git", "node_modules"))
        for f in sorted(files):
            if name.search(f) and os.path.splitext(f)[1].lower() in ("", ".txt", ".md", ".mit", ".apache"):
                t = open(os.path.join(d, f), encoding="utf-8", errors="replace").read().strip()
                if len(t) > 60 and t not in out:
                    out.append(t)
    # One of several licenses is enough. MIT is the shortest.
    if len(out) > 1 and re.search(r"MIT", p["license"] or "") and " OR " in (p["license"] or "").replace("/", " OR ") and " AND " not in p["license"]:
        mit = [t for t in out if "Permission is hereby granted, free of charge" in t]
        out = mit or out
    return out


groups, missing = {}, []
for p in packages:
    l = texts(p)
    who = ", ".join(a.split(" <")[0] for a in p["authors"]) or f"the authors of {p['name']}"
    if not l and "MIT" in (p["license"] or ""):
        l = [f"MIT License\n\nCopyright (c) {who}\n\n{MIT}"]
    elif not l:
        missing.append(p)
    for t in l:
        groups.setdefault(re.sub(r"\s+", " ", t), (t, []))[1].append(f"{p['name']} {p['version']}")

print("Libraries inside osu! HUD\n")
for p in packages:
    print(f"  {p['name']} {p['version']}: {p['license'] or 'see below'}" + (f", {p['repository']}" if p["repository"] else ""))
for t, names in groups.values():
    print("\n" + "=" * 100 + "\n" + ", ".join(names) + "\n" + "=" * 100 + "\n\n" + t)
if missing:
    print("\n" + "=" * 100 + "\nThese libraries come without the text of their license. It is at spdx.org/licenses, the source is at the links above.\n" + "=" * 100 + "\n")
    for p in missing:
        print(f"  {p['name']} {p['version']}: {p['license']}, {', '.join(p['authors'])}")
print(f"{len(packages)} libraries, {len(groups)} texts, {len(missing)} without a text: {[p['name'] for p in missing]}", file=sys.stderr)
