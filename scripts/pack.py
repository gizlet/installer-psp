#!/usr/bin/env python3
"""Writes manifest.json and CHECKSUMS into an assembled installer folder and zips a deterministic .gzl.

Usage:
    scripts/pack.py APP_STAGE_DIR TARGET
"""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
import zipfile

if len(sys.argv) != 3:
    sys.exit("usage: pack.py APP_STAGE_DIR TARGET")

app = Path(sys.argv[1])
target = sys.argv[2]
root = Path.cwd()
spec = tomllib.loads((root / "gizlet.toml").read_text(encoding="utf-8"))
(package,) = (item for item in spec["packages"] if item["target"] == target)

# Validate required binary and bundled rules file.
entry_path = app / package["entry"]
if not entry_path.is_file():
    sys.exit(f"pack.py: missing binary {entry_path}")

rules_src = root / "rules" / "asset-rules.json"
if not rules_src.is_file():
    sys.exit(f"pack.py: missing {rules_src}")
rules_doc = json.loads(rules_src.read_text(encoding="utf-8"))
if rules_doc.get("schema") != 1:
    sys.exit(f"pack.py: rules/asset-rules.json must have schema = 1, got {rules_doc.get('schema')!r}")
rules_dst = app / "rules" / "asset-rules.json"
rules_dst.parent.mkdir(parents=True, exist_ok=True)
shutil.copyfile(rules_src, rules_dst)

# Build manifest.json; Schema 3 is required whenever `platform` (or other Schema 3 fields) is set.
needs_schema3 = (
    spec.get("kind") == "runtime"
    or "platform" in spec
    or any(k in package for k in ("runner", "runtimes", "args", "payload", "mount_names"))
)
manifest = {"schema": 3 if needs_schema3 else 1}
for key in (
    "id",
    "name",
    "names",
    "version",
    "description",
    "descriptions",
    "kind",
    "category",
    "subcategories",
    "platform",
    "permissions",
    "background",
    "runtime",
    "color",
):
    if key in spec:
        manifest[key] = spec[key]
for key in ("target", "tier", "entry"):
    manifest[key] = package[key]

icon_src = root / spec["icon"]
if not icon_src.is_file():
    sys.exit(f"pack.py: icon {icon_src} not found")
icon_dest = f"icon{icon_src.suffix.lower() or '.png'}"
manifest["icon"] = icon_dest
shutil.copyfile(icon_src, app / icon_dest)

# Licenses of the app and libraries compiled into the binary, as Cargo.lock pins them.
metadata = json.loads(
    subprocess.check_output(
        [
            "cargo",
            "metadata",
            "--locked",
            "--format-version=1",
            "--filter-platform",
            target,
        ]
    )
)


def source(name: str) -> Path:
    return next(Path(pkg["manifest_path"]).parent for pkg in metadata["packages"] if pkg["name"] == name)


licenses = app / "licenses"
licenses.mkdir(exist_ok=True)
if (root / "LICENSE").is_file():
    shutil.copyfile(root / "LICENSE", licenses / "gizlet-installer-MIT.txt")
shutil.copyfile(source("gizlet-device-input") / "LICENSE", licenses / "gizlet-device-input-MIT.txt")
rayui = source("rayui")
shutil.copyfile(rayui / "LICENSE", licenses / "rayui-MIT.txt")
for notice in sorted((rayui / "fonts").glob("*.txt")):
    shutil.copyfile(notice, licenses / notice.name)

(app / "manifest.json").write_text(
    json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
    encoding="utf-8",
    newline="\n",
)

output = app.parent / "{id}-{version}-{target}-{tier}.gzl".format(**manifest)
checksum_path = app / "CHECKSUMS"
paths = sorted(path for path in app.rglob("*") if path.is_file() and path != checksum_path)
checksums = []
for path in paths:
    with path.open("rb") as source_file:
        digest = hashlib.file_digest(source_file, "sha256").hexdigest()
    checksums.append(f"{digest}  {path.relative_to(app).as_posix()}\n")
checksum_path.write_text("".join(checksums), encoding="utf-8", newline="\n")

# Deterministic zip archive with fixed timestamps and POSIX permissions.
payload_paths = [p for p in paths if p.relative_to(app).as_posix() != "manifest.json"]
ordered = [app / "manifest.json", checksum_path, *payload_paths]
with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, allowZip64=False) as archive:
    for path in ordered:
        arcname = path.relative_to(app).as_posix()
        info = zipfile.ZipInfo(arcname, date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 3
        executable = os.access(path, os.X_OK)
        info.external_attr = (0o100755 if executable else 0o100644) << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        archive.writestr(info, path.read_bytes())

print(output)
