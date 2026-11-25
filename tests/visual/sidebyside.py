"""Monta Electron | Rust | diferença para cada par de capturas de tests/visual/compare.mjs.
Uso: python -I tests/visual/sidebyside.py <pasta>
Imprime, por cena, a fração de pixels diferentes (limiar 24 de 255 por canal) em cada região do app.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

REGIONS = {
    "titlebar": (0, 0, 1, 0.055),
    "sidebar": (0, 0.055, 0.2, 0.9),
    "conteudo": (0.2, 0.055, 1, 0.9),
    "playerbar": (0, 0.9, 1, 1),
}

out = Path(sys.argv[1])
rows = []
for e_path in sorted(out.glob("*-electron.png")):
    r_path = e_path.with_name(e_path.name.replace("-electron.png", "-rust.png"))
    if not r_path.exists():
        continue
    e = Image.open(e_path).convert("RGB")
    r = Image.open(r_path).convert("RGB").resize(e.size)
    a, b = np.asarray(e).astype(int), np.asarray(r).astype(int)
    diff = (np.abs(a - b).max(axis=2) > 24)
    h, w = diff.shape
    parts = []
    for name, (x0, y0, x1, y1) in REGIONS.items():
        reg = diff[int(y0 * h):int(y1 * h), int(x0 * w):int(x1 * w)]
        parts.append(f"{name} {reg.mean() * 100:5.1f}%")
    heat = Image.fromarray(np.where(diff[..., None], [255, 0, 80], (a * 0.25).astype(np.uint8)).astype(np.uint8))
    sheet = Image.new("RGB", (w * 3 + 20, h + 28), (20, 20, 20))
    for i, (img, label) in enumerate([(e, "Electron"), (r, "Rust"), (heat, "diferença")]):
        sheet.paste(img, (i * (w + 10), 28))
        ImageDraw.Draw(sheet).text((i * (w + 10) + 8, 6), label, fill=(240, 240, 240))
    name = e_path.name.replace("-electron.png", "")
    sheet.save(out / f"{name}-lado-a-lado.png")
    rows.append(f"{name:32} " + " | ".join(parts))
print("\n".join(rows))
