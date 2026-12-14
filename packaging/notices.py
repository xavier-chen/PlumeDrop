"""Collect upstream crate notices from the exact Cargo dependency graph."""
import json
import subprocess
from pathlib import Path


def cargo(*args):
    return subprocess.check_output(["cargo", *args], text=True)


host = next(line.split()[1] for line in subprocess.check_output(
    ["rustc", "-vV"], text=True).splitlines() if line.startswith("host:"))
metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1",
                            "--filter-platform", host))
linked = {tuple(row.split()[:2]) for row in cargo(
    "tree", "--locked", "-e", "normal", "--prefix", "none").splitlines()}
notices = {}
print("PlumeDrop third-party software notices\n")
for dep in sorted(metadata["packages"], key=lambda item: item["name"]):
    name = dep["name"]
    version = dep["version"]
    if name == "plumedrop" or (name, "v" + version) not in linked:
        continue
    label = f"{name} {version}"
    print(f"{label}  |  {dep['license']}  |  {dep['repository'] or 'https://crates.io/crates/' + name}")
    root = Path(dep["manifest_path"]).parent
    if name.startswith("owly-"):
        sources = [Path("LICENSE-owly")]
    else:
        sources = [item for item in sorted(root.iterdir()) if item.name.upper().startswith(
            ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "AUTHORS"))]
    for item in sources:
        for source in ([item] if item.is_file() else sorted(item.rglob("*"))):
            if not source.is_file():
                continue
            body = source.read_text(encoding="utf-8", errors="replace").strip()
            if body:
                notices.setdefault(body, []).append(label)
for text, crates in notices.items():
    print("\n---\n", ", ".join(crates), "\n\n", text, sep="")
