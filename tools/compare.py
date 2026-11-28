"""Compare the Rust port with the Python Imprimo: same input + settings → same PDF.

Run with the Python Imprimo environment (pikepdf):
    ../imprimo/.venv/bin/python tools/compare.py [--keep] [filter]

For every case both versions impose the file; the outputs are compared page by page:
page boxes, every content-stream operator with its operands (numbers within 0.002 pt,
the time stamp of the slug line masked), the Form XObjects (BBox and the page content they
wrap) and the PDF/X metadata (version, GTS_PDFXVersion, output intent).
"""
from __future__ import annotations

import decimal
import os
import re
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RS = os.path.join(HERE, "..")
# the Python version (branch "python" of this repository) checked out next to this one
PY = os.environ.get("IMPRIMO_PY", os.path.join(RS, "..", "imprimo-python"))
sys.path.insert(0, PY)

import pikepdf  # noqa: E402

from imprimo import core  # noqa: E402
from imprimo.i18n import set_language  # noqa: E402

SAMPLES = os.path.join(PY, "tests", "samples")
EXAMPLES = os.path.join(PY, "examples")
CLI = os.path.join(RS, "target", "release", "imprimo-cli")

S = SAMPLES
E = EXAMPLES
CASES = [
    (f"{S}/card_85x55_bleed3.pdf", {}),
    (f"{S}/card_85x55_bleed3.pdf", {"duplex": "true", "reg_marks": "true"}),
    (f"{S}/card_85x55_bleed3.pdf", {"duplex": "true", "duplex_flip": "short", "back_orientation": "calendar"}),
    (f"{S}/card_85x55_bleed3.pdf", {"cols": "3", "rows": "4", "gutter_x": "4", "gutter_y": "2"}),
    (f"{S}/card_85x55_bleed3.pdf", {"fit_sheet": "true", "cols": "2", "rows": "5"}),
    (f"{S}/card_no_bleed.pdf", {"bleed_fill": "mirror"}),
    (f"{S}/card_no_bleed.pdf", {"bleed_fill": "stretch"}),
    (f"{S}/booklet_A5_10p.pdf", {"mode": "booklet"}),
    (f"{S}/booklet_A5_10p.pdf", {"mode": "booklet", "creep": "1", "blanks": "before_back"}),
    (f"{S}/booklet_A5_10p.pdf", {"mode": "sequential", "sheet_w": "297", "sheet_h": "420"}),
    (f"{S}/booklet_A5_10p.pdf", {"mode": "cutstack", "page_range": "1-7"}),
    (f"{S}/invite_A5_crease.pdf", {"crease": "pdf"}),
    (f"{S}/invite_A5_crease_rot90.pdf", {"crease": "pdf", "duplex": "true"}),
    (f"{S}/invite_A5.pdf", {"crease": "z3", "crease_dir": "h"}),
    (f"{S}/dl_cfold_crease_in_print.pdf", {"crease": "c3"}),
    (f"{S}/kniha_A6_24_stran.pdf", {"mode": "signatures"}),
    (f"{S}/zbornik_A5_36_stran.pdf", {"mode": "signatures", "sig_pages": "8", "binding": "sewn"}),
    (f"{S}/zbornik_A5_36_stran.pdf", {"mode": "signatures", "sheet_w": "700", "sheet_h": "1000"}),
    (f"{S}/no_trimbox_A6.pdf", {"assume_bleed": "3"}),
    (f"{S}/rotate90_page.pdf", {"rotation": "0"}),
    (f"{S}/pdfx4_fogra39_ok.pdf", {}),
    (f"{S}/pdfx4_fogra39_ok.pdf", {"pdf_standard": "x1a2001"}),
    (f"{S}/card_85x55_bleed3.pdf", {"pdf_standard": "x4", "icc_profile": "bundled"}),
    (f"{S}/problem_rgb_transparency.pdf", {}),
    (f"{E}/01_vizitky_90x50_obojstranne.pdf", {"duplex": "true"}),
    (f"{E}/04_DL_skladacka_bigy.pdf", {"crease": "pdf", "sheet_w": "297", "sheet_h": "420"}),
    (f"{E}/05_brozura_A5_12_stran.pdf", {"mode": "booklet"}),
    (f"{E}/06_vstupenky_cut_and_stack.pdf", {"mode": "cutstack"}),
    (f"{E}/09_plagat_A2.pdf", {"mode": "tile", "sheet_w": "210", "sheet_h": "297", "tile_overlap": "10"}),
    (f"{E}/09_plagat_A2.pdf", {"mode": "tile", "tile_scale": "50", "margin": "5"}),
    (f"{E}/11_zbornik_A6_48_stran.pdf", {"mode": "signatures", "export_dummy": "true"}),
    (f"{E}/11_zbornik_A6_obalka.pdf", {}),
]

NUM = re.compile(rb"^[+-]?(\d+\.?\d*|\.\d+)$")
STAMP = re.compile(r"\d{4}-\d\d-\d\d \d\d:\d\d")


def settings(kv: dict) -> core.Settings:
    s = core.Settings()
    for k, v in kv.items():
        cur = getattr(s, k)
        if isinstance(cur, bool):
            val = v.lower() in ("1", "true")
        elif isinstance(cur, int):
            val = int(v)
        elif isinstance(cur, float):
            val = float(v)
        else:
            val = v
        setattr(s, k, val)
    return s


def norm_ops(page) -> list:
    out = []
    for operands, op in pikepdf.parse_content_stream(page):
        vals = []
        for o in operands:
            if isinstance(o, (int, float, decimal.Decimal)):
                vals.append(float(o))
                continue
            if isinstance(o, pikepdf.String):
                vals.append(STAMP.sub("STAMP", bytes(o).decode("latin-1")))
            elif isinstance(o, pikepdf.Array):
                vals.append(tuple(float(x) if isinstance(x, (int, float, decimal.Decimal)) else str(x) for x in o))
            else:
                vals.append(str(o))
        out.append((str(op), vals))
    return out


def form_sig(page):
    sig = {}
    xo = page.Resources.get("/XObject", {})
    for k in xo.keys():
        f = xo[k]
        sig[str(k)] = (tuple(round(float(v), 2) for v in f.BBox), len(f.read_bytes()),
                       hash(f.read_bytes()))
    return sig


def meta(pdf):
    info = pdf.docinfo
    ois = [str(o.get("/OutputConditionIdentifier", "")) for o in pdf.Root.get("/OutputIntents", [])]
    return (str(pdf.pdf_version), str(info.get("/GTS_PDFXVersion", "")), str(info.get("/GTS_PDFXConformance", "")),
            tuple(ois), "/OCProperties" in pdf.Root)


def same_ops(a, b):
    if len(a) != len(b):
        return f"{len(a)} vs {len(b)} operators"
    def flat(v):
        for x in v:
            yield from (flat(x) if isinstance(x, tuple) else [x])

    for i, ((oa, va), (ob, vb)) in enumerate(zip(a, b)):
        fa, fb = list(flat(va)), list(flat(vb))
        if oa != ob or len(fa) != len(fb):
            return f"op {i}: {oa} {va} vs {ob} {vb}"
        for x, y in zip(fa, fb):
            if isinstance(x, float) and isinstance(y, float):
                if abs(x - y) > 0.002:
                    return f"op {i} {oa}: {va} vs {vb}"
            elif x != y:
                return f"op {i} {oa}: {va!r} vs {vb!r}"
    return None


def compare(pa, pb) -> list[str]:
    errs = []
    with pikepdf.open(pa) as a, pikepdf.open(pb) as b:
        if len(a.pages) != len(b.pages):
            return [f"pages {len(a.pages)} vs {len(b.pages)}"]
        ma, mb = meta(a), meta(b)
        if ma != mb:
            errs.append(f"meta {ma} vs {mb}")
        for i, (x, y) in enumerate(zip(a.pages, b.pages)):
            for box in ("/MediaBox", "/TrimBox", "/BleedBox"):
                bx = [round(float(v), 2) for v in x.obj.get(box, [])]
                by = [round(float(v), 2) for v in y.obj.get(box, [])]
                if bx != by:
                    errs.append(f"page {i + 1} {box} {bx} vs {by}")
            d = same_ops(norm_ops(x), norm_ops(y))
            if d:
                errs.append(f"page {i + 1}: {d}")
            fa, fb = form_sig(x), form_sig(y)
            if fa.keys() != fb.keys():
                errs.append(f"page {i + 1} XObjects {sorted(fa)} vs {sorted(fb)}")
            else:
                for k in fa:
                    if fa[k][0] != fb[k][0]:
                        errs.append(f"page {i + 1} {k} BBox {fa[k][0]} vs {fb[k][0]}")
                    if fa[k][1:] != fb[k][1:]:
                        errs.append(f"page {i + 1} {k} content differs ({fa[k][1]} vs {fb[k][1]} bytes)")
            if len(errs) > 6:
                break
    if not errs:
        errs += pixels(pa, pb)
    return errs


def pixels(pa, pb, max_pages=4):
    """Render both with pdfium (the slug line hidden: its time stamp may differ)."""
    import pypdfium2 as pdfium
    from PIL import ImageChops
    out = []
    da, db = pdfium.PdfDocument(pa), pdfium.PdfDocument(pb)
    for i in range(min(len(da), max_pages)):
        ia = da[i].render(scale=0.6, may_draw_forms=False).to_pil().convert("RGB")
        ib = db[i].render(scale=0.6, may_draw_forms=False).to_pil().convert("RGB")
        if ia.size != ib.size:
            out.append(f"page {i + 1} render size {ia.size} vs {ib.size}")
            continue
        diff = ImageChops.difference(ia, ib).convert("L").point(lambda v: 255 if v > 40 else 0)
        n = sum(diff.histogram()[255:])
        if n > 60:                                   # the slug time stamp is a few pixels
            out.append(f"page {i + 1}: {n} pixels differ")
    return out


LAYER_CASES = [
    # (print, [(layer, kind)], settings)
    (f"{E}/07_vizitka_s_lakom.pdf", [(f"{E}/07_vizitka_lak.pdf", "varnish")],
     {"export_combined": "true"}),
    (f"{S}/card_85x55_bleed3.pdf", [(f"{S}/card_varnish_spot.pdf", "varnish"), (f"{S}/card_varnish_wrong_black.pdf", "white")],
     {"export_combined": "true", "duplex": "true"}),
    (f"{S}/card_85x55_bleed3.pdf", [(f"{S}/card_varnish_spot.pdf", "varnish")],
     {"export_combined": "true", "pdf_standard": "x1a2001"}),
    (f"{E}/05_brozura_A5_12_stran.pdf", [], {"mode": "booklet", "export_dummy": "true"}),
]


def layer_cases(tmp):
    bad = 0
    for n, (path, layers, kv) in enumerate(LAYER_CASES, 1):
        label = f"L{n} {os.path.basename(path)} + {len(layers)} layers {kv}"
        s = settings(kv)
        py_base = os.path.join(tmp, f"L{n}_py.pdf")
        rs_base = os.path.join(tmp, f"L{n}_rs.pdf")
        with pikepdf.open(path) as src:
            infos = core.analyze(src, s.assume_bleed, s.split_spreads)
            plan = core.build_plan(infos, s)
            from imprimo.pdfinfo import detect_profile
            prof = detect_profile(src)
            lays = [(core.Layer(p, kind=k, position=core.LAYER_KINDS[k][1]), pikepdf.open(p), None) for p, k in layers]
            lays = [(ly, pdf, core.analyze(pdf, s.assume_bleed, s.split_spreads)) for ly, pdf, _ in lays]
            py_out = core.export_outputs(src, infos, prof, plan, s, lays, py_base, True, bool(lays),
                                         s.export_combined, filename=os.path.basename(path),
                                         want_dummy=s.export_dummy and s.mode in ("booklet", "signatures"))
        args = [CLI, path, rs_base, "--lang", "sk"] + sum((["--set", f"{k}={v}"] for k, v in kv.items()), [])
        args += sum((["--layer", f"{p}:{k}"] for p, k in layers), [])
        r = subprocess.run(args, capture_output=True, text=True)
        rs_out = r.stdout.split()
        if r.returncode or len(rs_out) != len(py_out):
            print(f"FAIL {label}: {r.stderr.strip()[:200]} outputs py={len(py_out)} rs={len(rs_out)}")
            bad += 1
            continue
        errs = []
        for a, b in zip(py_out, rs_out):
            if os.path.basename(a).replace("_py", "") != os.path.basename(b).replace("_rs", ""):
                errs.append(f"names {a} vs {b}")
                continue
            errs += [f"{os.path.basename(a)}: {e}" for e in compare(a, b)]
        print(("OK  " if not errs else "FAIL") + f" {label} → {len(py_out)} files")
        for e in errs[:6]:
            print("       ", e)
        bad += bool(errs)
    return bad


def main():
    keep = "--keep" in sys.argv
    flt = [a for a in sys.argv[1:] if not a.startswith("--")]
    if "--files" in sys.argv:                      # any PDFs: --files a.pdf b.pdf (default settings)
        CASES[:] = [(f, {}) for f in flt]
        flt = []
    set_language("sk")
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "imprimo-cli"], cwd=RS, check=True)
    tmp = tempfile.mkdtemp(prefix="imprimo-cmp-")
    bad = 0
    for n, (path, kv) in enumerate(CASES, 1):
        name = os.path.basename(path)
        if flt and not any(f in name for f in flt):
            continue
        label = f"{n:2d} {name} {' '.join(f'{k}={v}' for k, v in kv.items())}"
        if not os.path.exists(path):
            print(f"SKIP {label} (missing)")
            continue
        py_out = os.path.join(tmp, f"{n:02d}_py.pdf")
        rs_out = os.path.join(tmp, f"{n:02d}_rs.pdf")
        t0 = time.perf_counter()
        try:
            core.impose_file(path, py_out, settings(kv))
        except core.ImposeError as e:
            py_out, py_err = None, str(e)
        args = [CLI, path, rs_out, "--lang", "sk"] + sum((["--set", f"{k}={v}"] for k, v in kv.items()), [])
        t1 = time.perf_counter()
        r = subprocess.run(args, capture_output=True, text=True)
        t2 = time.perf_counter()
        label += f"  [py {t1 - t0:.2f}s, rs {t2 - t1:.2f}s]"
        if py_out is None:
            ok = r.returncode != 0 and py_err in r.stderr
            print(("OK  " if ok else "FAIL") + f" {label} (error both: {py_err[:60]})")
            bad += not ok
            continue
        if r.returncode != 0:
            print(f"FAIL {label}: rust error {r.stderr.strip()[:300]}")
            bad += 1
            continue
        errs = compare(py_out, rs_out)
        print(("OK  " if not errs else "FAIL") + f" {label}")
        for e in errs[:6]:
            print("       ", e)
        bad += bool(errs)
    if not flt and "--files" not in sys.argv:
        bad += layer_cases(tmp)
    print(f"\n{bad} failed" + (f" – outputs in {tmp}" if keep or bad else ""))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
