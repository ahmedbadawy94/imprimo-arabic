"""Compare the Rust preflight with the Python one on all sample and example PDFs.

    ../imprimo/.venv/bin/python tools/compare_preflight.py [more.pdf …]
"""
import glob
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
RS = os.path.join(HERE, "..")
PY = os.path.join(RS, "..", "imprimo")
sys.path.insert(0, PY)

import pikepdf  # noqa: E402

from imprimo import preflight  # noqa: E402
from imprimo.i18n import set_language  # noqa: E402

CLI = os.path.join(RS, "target", "release", "imprimo-cli")


def py_side(path):
    with pikepdf.open(path) as pdf:
        F = preflight.scan(pdf)
    sel = set(F.scanned)

    def ev(fam):
        return [f"{lvl}|{txt}" for lvl, txt in preflight.evaluate(F, fam, sel)]

    return {
        "fonts_missing": {k: sorted(v) for k, v in F.fonts_missing.items()},
        "rgb_device": sorted(F.rgb_device), "rgb_icc": sorted(F.rgb_icc), "lab": sorted(F.lab),
        "transparency": sorted(F.transparency), "jpx": sorted(F.jpx),
        "optional_content": sorted(F.optional_content),
        "spots": {k: sorted(v) for k, v in F.spots.items()},
        "min_ppi": {str(k): round(v) for k, v in F.min_ppi.items()},
        "overprint": sorted(F.overprint),
        "eval_none": ev(None), "eval_x1a": ev("x1a"), "eval_x4": ev("x4"),
    }


def main():
    set_language("sk")
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "imprimo-cli"], cwd=RS, check=True)
    files = sorted(glob.glob(os.path.join(PY, "tests", "samples", "*.pdf"))
                   + glob.glob(os.path.join(PY, "examples", "*.pdf"))) + sys.argv[1:]
    bad = 0
    for f in files:
        r = subprocess.run([CLI, "--lang", "sk", "--preflight", f], capture_output=True, text=True)
        if r.returncode:
            print("FAIL", os.path.basename(f), r.stderr.strip())
            bad += 1
            continue
        rs, py = json.loads(r.stdout), py_side(f)
        diff = [k for k in py if py[k] != rs.get(k)]
        print(("OK  " if not diff else "FAIL"), os.path.basename(f))
        for k in diff:
            print(f"      {k}: py={py[k]} rs={rs.get(k)}")
        bad += bool(diff)
    print(f"\n{bad} failed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
