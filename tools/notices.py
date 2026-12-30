"""Writes THIRD-PARTY.txt: everything the Windows program is built from, with its licence texts."""
import hashlib, json, pathlib, subprocess

TARGET = "x86_64-pc-windows-msvc"
root = pathlib.Path(__file__).parent.parent
run = lambda *a: subprocess.run(a, cwd=root, check=True, capture_output=True, text=True, encoding="utf-8").stdout
meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))
packages = {p["id"]: p for p in meta["packages"]}
used, todo = set(), [p["id"] for p in meta["packages"] if p["name"] == "nightjar"]
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
while todo:
    i = todo.pop()
    if i not in used:
        used.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

texts, lines, bare = {}, [], []
for p in sorted((packages[i] for i in used), key=lambda p: p["name"]):
    if p["source"] is None and p["name"] != "nj-raster":
        continue
    name = f'{p["name"]} {p["version"]}'
    lines.append(f'{name}  ({p["license"] or "see its files"})  {p["repository"] or ""}')
    folder = pathlib.Path(p["manifest_path"]).parent
    found = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE"))]
    if not found:
        bare.append(name)
    for f in found:
        text = "\n".join(l.rstrip() for l in f.read_text("utf-8", "replace").strip().splitlines())
        texts.setdefault(hashlib.sha256(" ".join(text.split()).encode()).hexdigest(), (text, []))[1].append(name)
for f in sorted((root / "assets" / "fonts").glob("*.txt")):
    text = f.read_text("utf-8").strip()
    texts[f.name] = (text, [f"The font files: {f.stem}"])

rule = "=" * 80
out = ["Nightjar itself is under the MIT licence (see LICENSE). It's built with the work of others,", "listed here with their licences.", ""]
out += ["The parts under the MPL-2.0 are used unchanged. Their source is at the addresses below and on", "https://crates.io.", ""]
out += lines
if bare:
    out += ["", "These come without a licence file of their own; the licence named above applies:", ", ".join(bare)]
for text, names in sorted(texts.values(), key=lambda t: t[1][0].lower()):
    out += ["", rule, *[", ".join(names)], rule, "", text]
(root / "THIRD-PARTY.txt").write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(len(lines), "parts,", len(texts), "texts, without a file:", bare)
