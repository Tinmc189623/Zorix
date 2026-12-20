"""Render a compact illustration from real Zorix command output."""
import html
import json
import os
import pathlib
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parents[1]
binary = root / "target" / "debug" / ("zorix.exe" if os.name == "nt" else "zorix")

def run(*args):
    return subprocess.run([str(binary), *args], cwd=root, text=True, capture_output=True, check=False)

good = run("check", "examples/first-project/main.zx")
bad = run("ast", "examples/first-project/invalid.zx")
if good.returncode != 0 or bad.returncode == 0:
    sys.exit("Unexpected demo exit status: " + good.stdout + bad.stdout)
good_json = json.loads(good.stdout)
bad_json = json.loads(bad.stdout)
if good_json["status"] != "verified" or bad_json["details"]["code"] != "ZRX-OWNERSHIP":
    sys.exit("Unexpected demo output")
lines = [
    ("$ zorix check examples/first-project/main.zx", "#cad7e6"),
    (json.dumps({"status": good_json["status"], "ownership_checked": good_json["details"]["ownership_checked"], "machine_code_verified": good_json["details"]["machine_code_verified"]}), "#81e6ad"),
    ("", "#cad7e6"),
    ("$ zorix ast examples/first-project/invalid.zx", "#cad7e6"),
    (json.dumps({"status": bad_json["status"], "code": bad_json["details"]["code"]}), "#ffb997"),
    (bad_json["message"], "#ffb997"),
]
elements = []
for i, (line, color) in enumerate(lines):
    elements.append(f'<text x="34" y="{110 + i * 32}" fill="{color}" font-family="Consolas, monospace" font-size="17">{html.escape(line)}</text>')
svg = '''<svg xmlns="http://www.w3.org/2000/svg" width="1120" height="340" viewBox="0 0 1120 340" role="img" aria-label="Zorix demo">
<rect width="1120" height="340" rx="18" fill="#111a29"/>
<rect width="1120" height="55" rx="18" fill="#202c3d"/>
<circle cx="30" cy="28" r="6" fill="#f48181"/><circle cx="50" cy="28" r="6" fill="#f0c674"/><circle cx="70" cy="28" r="6" fill="#86d9a5"/>
<text x="100" y="34" fill="#e3eaf1" font-family="Arial, sans-serif" font-size="17">Zorix — real command output, condensed</text>
''' + "\n".join(elements) + '''
<text x="34" y="319" fill="#8fa2b8" font-family="Arial, sans-serif" font-size="14">Source-level verification only · prototype · output rendered from actual runs</text>
</svg>\n'''
dest = root / "docs" / "assets" / "demo.svg"
dest.parent.mkdir(parents=True, exist_ok=True)
dest.write_text(svg, encoding="utf-8")
print(dest)
