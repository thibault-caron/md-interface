# Generates the app logo: python3 make_logo.py [mi|mdi] > md-interface.svg
#   mi  : a symmetric M split by an I.
#   mdi : same, plus a gear silhouette (background colour, drawn on top)
#         at the foot of the M's right leg, cutting into the leg and the I.
import math, sys
variant = sys.argv[1] if len(sys.argv) > 1 else "mi"
color, bg = "#CE422B", "#262626"
w, H = 22, 132                  # M stroke width, glyph height
Lx, Rx = 0, 104                 # left / right leg (left edges)
C = (Lx + Rx + w) / 2           # centre line
vy = 96                         # where the M's diagonals reach the centre
gap = 3                         # dark gap each side of the I
Iw = w + 2 * gap                # the I is widened by the gap, so it looks as thick as the legs
parts = [
    f'<polyline clip-path="url(#box)" fill="none" stroke-width="{w}" stroke-linejoin="miter" stroke-miterlimit="10" '
    f'points="{Lx+w/2},{H+30} {Lx+w/2},0 {C},{vy} {Rx+w/2},0 {Rx+w/2},{H+30}"/>',
    # the gap: a background-coloured band behind the I (no paint-order: not all viewers support it)
    f'<rect x="{C-Iw/2-gap}" y="0" width="{Iw+2*gap}" height="{H}" fill="{bg}" stroke="none"/>',
    f'<rect x="{C-Iw/2}" y="0" width="{Iw}" height="{H}" stroke="none"/>',
]
if variant == "mdi":
    gx, gy = Rx + w / 2, H          # gear centre: foot of the right leg
    r_tip, r_root, r_in, r_hub = 64, 57, 50, 13
    n_teeth, n_spokes, sw = 24, 5, 6
    pts = []
    for k in range(n_teeth):        # trapezoid teeth around the rim
        a0 = 2 * math.pi * k / n_teeth
        for da, r in ((-0.42, r_root), (-0.22, r_tip), (0.22, r_tip), (0.42, r_root)):
            a = a0 + da * 2 * math.pi / n_teeth
            pts.append(f"{gx+r*math.cos(a):.2f},{gy+r*math.sin(a):.2f}")
    rim = (f'M{" L".join(pts)} Z '
           f'M{gx+r_in},{gy} A{r_in},{r_in} 0 1 0 {gx-r_in},{gy} A{r_in},{r_in} 0 1 0 {gx+r_in},{gy} Z')
    g = [f'<path fill-rule="evenodd" d="{rim}"/>', f'<circle cx="{gx}" cy="{gy}" r="{r_hub}"/>']
    for k in range(n_spokes):
        a = math.degrees(2 * math.pi * k / n_spokes) - 90
        g.append(f'<rect x="0" y="{-sw/2}" width="{r_in+1}" height="{sw}" transform="translate({gx} {gy}) rotate({a:.1f})"/>')
    parts.append(f'<g fill="{bg}" stroke="none" clip-path="url(#glyph)">' + "".join(g) + "</g>")
x0, x1, y0, y1 = Lx, Rx + w, 0, H
S = 150 / max(x1 - x0, y1 - y0)
tx = 128 - (x0 + x1) / 2 * S
ty = 128 - (y0 + y1) / 2 * S
print(f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <defs><clipPath id="box"><rect x="-100" y="0" width="400" height="{H}"/></clipPath><clipPath id="glyph"><rect x="{Lx}" y="0" width="{Rx+w-Lx}" height="{H}"/></clipPath></defs>
  <rect x="8" y="8" width="240" height="240" rx="52" fill="{bg}"/>
  <g transform="translate({tx:.2f} {ty:.2f}) scale({S:.4f})" fill="{color}" stroke="{color}">
    {(chr(10) + "    ").join(parts)}
  </g>
</svg>''')
