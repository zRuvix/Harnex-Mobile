#!/usr/bin/env python3
"""Collects the licenses of everything that ships in the app and the server program into LICENSES.txt."""
import json, pathlib, subprocess, zipfile
root = pathlib.Path(__file__).resolve().parent.parent
texts: dict[str, list[str]] = {}

def add(name: str, text: str):
    texts.setdefault(text.strip(), []).append(name)

lock = json.loads((root / "app/package-lock.json").read_text())["packages"]
for path, about in sorted(lock.items()):
    folder = root / "app" / path
    if not path or about.get("dev") or not folder.exists():
        continue
    found = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(("license", "licence", "ofl")))
    add(f"{path.split('node_modules/')[-1]} {about['version']}", found[0].read_text(errors="replace") if found else f"License: {about.get('license', 'see its page')}")
for jar in sorted((root / "android/libs").glob("*.jar")):
    if jar.name.startswith(("jsch", "eddsa")):
        with zipfile.ZipFile(jar) as z:
            found = [n for n in z.namelist() if "LICENSE" in n.upper()]
            add(jar.stem, "\n\n".join(z.read(n).decode(errors="replace") for n in found) or "License: CC0 1.0 Universal (public domain)")
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", "x86_64-unknown-linux-musl"], cwd=root / "server", capture_output=True, check=True).stdout)
for package in sorted(meta["packages"], key=lambda p: p["name"]):
    if package["source"] is None:
        continue
    found = sorted(f for f in pathlib.Path(package["manifest_path"]).parent.iterdir() if f.is_file() and f.name.lower().startswith(("license", "licence", "copying")))
    best = next((f for f in found if "mit" in f.name.lower()), found[0] if found else None)
    add(f"{package['name']} {package['version']}", f"License: {package['license']}\n\n" + best.read_text(errors="replace") if best else f"License: {package['license']}")
out = ["Harnex Mobile is made with the work of others. These are their licenses.\n"]
for text, names in texts.items():
    out.append("=" * 78 + "\n" + ", ".join(names) + "\n" + "-" * 78 + "\n" + text + "\n")
(root / "LICENSES.txt").write_text("\n".join(out))
print(len(texts), "texts for", sum(map(len, texts.values())), "parts")
