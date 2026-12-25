"""Self-contained vector plot of measured latency, without third-party dependencies."""
from itertools import groupby
from math import ceil, floor, log10
from xml.sax.saxutils import escape

COLORS = {"prove": "#b76917", "verify": "#00766e", "full": "#5656b3"}
TITLES = {"single": "Single", "masked": "Masked single", "aggregate": "Aggregation",
          "fold": "Fold", "masked_fold": "Masked fold"}


def draw(rows, path):
    groups = [(mode, list(items)) for mode, items in groupby(rows, lambda r: r["mode"])]
    width, height = 1150, 206 + 32*len(rows) + 53*len(groups)
    values = [float(r[f"{v}_{p}_ms"]) for r in rows for v in COLORS for p in ("p05", "p95")]
    a = floor(log10(min(values)))
    b = max(a+1, ceil(log10(max(values))))
    left, right = 214, 790
    out = []
    put = out.append
    put(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
        f'width="{width}" height="{height}" font-family="DejaVu Sans,Arial,sans-serif">')
    put('<title>HGSIPA latency by mode and dimensions</title>')
    put('<desc>Dots show medians in milliseconds, lines show 5th to 95th percentiles. '
        'The horizontal axis uses a base-10 logarithmic scale.</desc>')
    put(f'<rect width="{width}" height="{height}" fill="white"/>')

    def x(ms):
        return left + (right-left) * (log10(ms)-a) / (b-a)

    def text(xpos, y, value, size=13, color="#243947", bold=False, anchor="start"):
        weight = "bold" if bold else "normal"
        put(f'<text x="{xpos}" y="{y}" text-anchor="{anchor}" font-weight="{weight}" '
            f'font-size="{size}" fill="{color}">{escape(str(value))}</text>')

    def line(x1, y1, x2, y2, color, thick=1):
        put(f'<line x1="{x1}" x2="{x2}" y1="{y1}" y2="{y2}" stroke="{color}" stroke-width="{thick}"/>')

    text(28, 39, "HGSIPA   /   Latency by workload", 25, bold=True)
    text(28, 66, f"{len(rows)} groups   ·   {rows[0]['trials']} measured trials per group   ·   "
         "Median and P05–P95 range   ·   Milliseconds, log scale", 14)
    text(28, 97, "L × q", bold=True)
    text(170, 97, "N", anchor="end", bold=True)
    for i, name in enumerate(("Prove", "Online", "Full")):
        text(906+104*i, 97, name, 14, list(COLORS.values())[i], True, "end")
    y = 112
    for mode, block in groups:
        put(f'<rect x="20" y="{y}" width="1110" height="32" fill="#e8eff2"/>')
        text(28, y+21, TITLES[mode], 14, bold=True)
        text(1114, y+21, f"{block[0]['pairings']} pairings    /    {block[0]['payload_bytes']} B payload",
             12, anchor="end")
        bottom = y+32+32*len(block)
        for power in range(a, b+1, max(1, ceil((b-a)/7))):
            pos = x(10**power)
            text(pos, y+21, f"{10**power:g}", 12, anchor="middle")
            line(pos, y+32, pos, bottom, "#d8e1e6")
        y += 32
        for row in block:
            text(28, y+21, f"{row['l']} × {row['q']}")
            text(170, y+21, row["n"], anchor="end")
            for i, (metric, color) in enumerate(COLORS.items()):
                lo, med, hi = (float(row[f"{metric}_{stat}_ms"]) for stat in ("p05", "median", "p95"))
                cy = y+9+7*i
                line(x(lo), cy, x(hi), cy, color, 2)
                put(f'<circle cx="{x(med)}" cy="{cy}" r="3" fill="{color}"><title>'
                    f'{metric}   {med:g} ms   [{lo:g}, {hi:g}]</title></circle>')
                text(906+104*i, y+21, f"{med:.5g}", 13, color, anchor="end")
            y += 32
            line(20, y, 1130, y, "#e1e8eb")
        y += 21
    text(28, y+10, "Online uses a prepared statement. Full includes message validation and preparation before verification.", 13)
    text(28, y+32, "Fold payloads include the public output. Setup and message generation are recorded separately in summary.csv.", 13)
    put("</svg>")
    path.write_text("\n".join(out) + "\n", encoding="utf-8")

