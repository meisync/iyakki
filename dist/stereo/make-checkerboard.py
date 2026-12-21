#!/usr/bin/env python3
"""Write a calibration checkerboard as an A4 landscape PDF (no libraries).

10 x 7 squares of 25 mm = 9 x 6 inner corners (the pattern the stereo
calibration expects). Print at 100% / 'actual size', never 'fit to page'.
"""
import sys

COLS, ROWS, SQ_MM = 10, 7, 25.0
MM = 72.0 / 25.4
W, H = 297 * MM, 210 * MM          # A4 landscape in points

def build():
    bw, bh = COLS * SQ_MM * MM, ROWS * SQ_MM * MM
    x0, y0 = (W - bw) / 2, (H - bh) / 2 - 4 * MM
    c = ["0 g"]
    for r in range(ROWS):
        for k in range(COLS):
            if (r + k) % 2 == 0:
                x = x0 + k * SQ_MM * MM
                y = y0 + (ROWS - 1 - r) * SQ_MM * MM
                c.append(f"{x:.3f} {y:.3f} {SQ_MM*MM:.3f} {SQ_MM*MM:.3f} re f")
    # 50 mm scale bar under the board to check the print size with a ruler
    sx, sy = x0, y0 - 9 * MM
    c.append(f"{sx:.3f} {sy:.3f} {50*MM:.3f} {1.2*MM:.3f} re f")
    for t in (0, 25, 50):
        c.append(f"{sx + t*MM - 0.3:.3f} {sy - 1.5*MM:.3f} 0.6 {4.2*MM:.3f} re f")
    def text(x, y, size, s):
        s = s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
        c.append(f"BT /F1 {size} Tf {x:.2f} {y:.2f} Td ({s}) Tj ET")
    text(x0, H - 14 * MM, 14, "IYAKKI stereo calibration board: 10 x 7 squares, 25 mm each (9 x 6 inner corners)")
    text(x0, H - 20 * MM, 10, "Print at 100% (actual size, NOT fit to page) on A4 landscape. Stick it on a flat rigid board.")
    text(sx + 54 * MM, sy - 0.5 * MM, 10, "<- this bar must measure 50 mm with a ruler")
    text(x0, 9 * MM, 9, "Hold it in front of the camera at different distances and tilts; keep all of it in view of both eyes.")
    return "\n".join(c).encode("latin-1")

def pdf(content):
    objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W:.2f} {H:.2f}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".encode(),
        b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    out = bytearray(b"%PDF-1.4\n")
    offs = []
    for i, o in enumerate(objs, 1):
        offs.append(len(out))
        out += f"{i} 0 obj\n".encode() + o + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objs)+1}\n0000000000 65535 f \n".encode()
    for o in offs:
        out += f"{o:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size {len(objs)+1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    return bytes(out)

if __name__ == "__main__":
    dest = sys.argv[1] if len(sys.argv) > 1 else "stereo-checkerboard-a4.pdf"
    open(dest, "wb").write(pdf(build()))
    print("wrote", dest)
