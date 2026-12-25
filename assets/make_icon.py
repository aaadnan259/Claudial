r"""Generates Claudial's app icons: Dark Glass (the default) and Warm Ceramic Light.

Writes:
  assets/app-dark.ico, assets/app-light.ico   multi-size Windows ICOs (16..256 px), embedded
                                              in Claudial.exe as icon resources 1 and 2
  docs/images/icon-dark.png, icon-light.png   512x512 transparent PNGs for the README

The macOS icon is drawn by macos/scripts/make_icon.swift with the same geometry.

Run:  python assets\make_icon.py [preview-sheet.png]
"""
import math
import os
import sys

from PIL import Image, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
DOCS = os.path.join(HERE, "..", "docs", "images")

SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
SS = 8  # supersampling factor (8x keeps 512px fast & razor sharp)
ARC_DEG = 260  # clockwise from 12 o'clock (~72% full)

VARIANTS = {
    "dark": {
        "bg_top": (0x24, 0x26, 0x2E),
        "bg_bot": (0x11, 0x12, 0x17),
        "rim": (0xFF, 0xFF, 0xFF, 36),
        "track": (0x2E, 0x32, 0x3D, 255),
        "arc_start": (0x4A, 0xDE, 0x80),   # vibrant mint-emerald at 12 o'clock
        "arc_end": (0x2D, 0xD4, 0xBF),     # rich teal at arc end
        "glow": (0x34, 0xD3, 0x99, 105),
        "spoke_top": (0xF5, 0x96, 0x63),   # warm coral-terracotta highlight
        "spoke_bot": (0xE0, 0x6D, 0x3B),   # deep terracotta base
    },
    "light": {
        "bg_top": (0xFB, 0xF9, 0xF5),
        "bg_bot": (0xEE, 0xEA, 0xE2),
        "rim": (0xD4, 0xCF, 0xC6, 255),
        "track": (0xDF, 0xDC, 0xD4, 255),
        "arc_start": (0x10, 0xB9, 0x81),   # crisp emerald
        "arc_end": (0x14, 0xB8, 0xA6),     # crisp teal
        "glow": None,
        "spoke_top": (0xE4, 0x79, 0x45),
        "spoke_bot": (0xCC, 0x5E, 0x2E),
    },
}


def lerp_rgb(c0, c1, t):
    return tuple(round(c0[i] + (c1[i] - c0[i]) * t) for i in range(3))


def params(size):
    if size <= 20:
        return dict(pad=0.03, radius=0.22, ring_r=0.38, ring_w=0.115, spokes=6, spoke=0.17, spoke_w=0.105, rim_w=0.035, glow_r=0.0)
    if size <= 32:
        return dict(pad=0.04, radius=0.22, ring_r=0.365, ring_w=0.095, spokes=8, spoke=0.165, spoke_w=0.072, rim_w=0.025, glow_r=0.0)
    if size <= 64:
        return dict(pad=0.04, radius=0.225, ring_r=0.35, ring_w=0.078, spokes=8, spoke=0.17, spoke_w=0.056, rim_w=0.015, glow_r=0.022)
    return dict(pad=0.045, radius=0.225, ring_r=0.34, ring_w=0.068, spokes=8, spoke=0.17, spoke_w=0.050, rim_w=0.008, glow_r=0.032)


def make_vertical_gradient(S, top_rgb, bot_rgb):
    grad = Image.new("RGBA", (1, S))
    px = grad.load()
    for y in range(S):
        t = y / max(1, S - 1)
        px[0, y] = lerp_rgb(top_rgb, bot_rgb, t) + (255,)
    return grad.resize((S, S), Image.BILINEAR)


def draw_thick_arc(img, c, rr, rw, deg_span, col_start, col_end, steps=180):
    """Draw a smooth gradient arc with rounded caps from 12 o'clock clockwise."""
    d = ImageDraw.Draw(img)
    mid_r = rr - rw / 2
    cap_r = rw / 2
    for i in range(steps + 1):
        t = i / steps
        angle = math.radians(t * deg_span)
        x = c + mid_r * math.sin(angle)
        y = c - mid_r * math.cos(angle)
        col = lerp_rgb(col_start, col_end, t) + (255,)
        d.ellipse((x - cap_r, y - cap_r, x + cap_r, y + cap_r), fill=col)


def draw_spark(S, c, n_spokes, L, w, col_top, col_bot):
    """Draw an n-spoke geometric asterisk using exact rotated rectangles + round caps."""
    mask = Image.new("L", (S, S), 0)
    md = ImageDraw.Draw(mask)
    cap = w / 2
    for i in range(n_spokes):
        a = math.radians(i * 360 / n_spokes)
        sx, sy = math.sin(a), -math.cos(a)
        px, py = -sy * cap, sx * cap  # perpendicular half-width vector
        x1, y1 = c + L * sx, c + L * sy
        poly = [
            (c + px, c + py),
            (x1 + px, y1 + py),
            (x1 - px, y1 - py),
            (c - px, c - py),
        ]
        md.polygon(poly, fill=255)
        md.ellipse((x1 - cap, y1 - cap, x1 + cap, y1 + cap), fill=255)
    # smooth center hub
    hub_r = cap * 1.15
    md.ellipse((c - hub_r, c - hub_r, c + hub_r, c + hub_r), fill=255)

    grad = make_vertical_gradient(S, col_top, col_bot)
    spark = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    spark.paste(grad, (0, 0), mask)
    return spark


def render(size, variant="dark"):
    v = VARIANTS[variant]
    p = params(size)
    ss = SS if size <= 128 else 4
    S = size * ss
    c = S / 2

    pad = S * p["pad"]
    tile_box = (pad, pad, S - pad, S - pad)
    rad = (S - 2 * pad) * p["radius"]

    # Squircle tile mask + vertical gradient fill
    tile_mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(tile_mask).rounded_rectangle(tile_box, rad, fill=255)
    bg = make_vertical_gradient(S, v["bg_top"], v["bg_bot"])
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(bg, (0, 0), tile_mask)

    # Ring track
    rr, rw = S * p["ring_r"], S * p["ring_w"]
    d = ImageDraw.Draw(out)
    d.ellipse((c - rr, c - rr, c + rr, c + rr), outline=v["track"], width=max(1, round(rw)))

    # Optional soft glow under the mint-teal arc (Dark Glass)
    if v["glow"] and p["glow_r"] > 0:
        glow_layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        gc = v["glow"][:3]
        draw_thick_arc(glow_layer, c, rr, rw * 1.15, ARC_DEG, gc, gc, steps=90)
        glow_layer = glow_layer.filter(ImageFilter.GaussianBlur(S * p["glow_r"]))
        # scale glow alpha gently and clip inside tile
        r_ch, g_ch, b_ch, a_ch = glow_layer.split()
        a_ch = a_ch.point(lambda x: round(x * (v["glow"][3] / 255.0)))
        glow_layer = Image.merge("RGBA", (r_ch, g_ch, b_ch, a_ch))
        glow_clipped = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        glow_clipped.paste(glow_layer, (0, 0), tile_mask)
        out.alpha_composite(glow_clipped)

    # Filled gradient progress arc
    arc_layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_thick_arc(arc_layer, c, rr, rw, ARC_DEG, v["arc_start"], v["arc_end"], steps=220)
    out.alpha_composite(arc_layer)

    # 8-spoke (or 6-spoke at <=20px) warm terracotta spark
    spark = draw_spark(S, c, p["spokes"], S * p["spoke"], S * p["spoke_w"], v["spoke_top"], v["spoke_bot"])
    out.alpha_composite(spark)

    # Thin highlight around the edge
    rim_layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(rim_layer).rounded_rectangle(
        tile_box, rad, outline=v["rim"], width=max(1, round(S * p["rim_w"]))
    )
    out.alpha_composite(rim_layer)

    return out.resize((size, size), Image.LANCZOS)


def build_all(preview=None):
    rendered = {}
    for variant in ("dark", "light"):
        imgs = {s: render(s, variant) for s in SIZES}
        rendered[variant] = imgs
        ico_path = os.path.join(HERE, f"app-{variant}.ico")
        imgs[256].save(
            ico_path,
            format="ICO",
            sizes=[(s, s) for s in SIZES],
            append_images=[imgs[s] for s in SIZES if s != 256],
        )
        png_path = os.path.normpath(os.path.join(DOCS, f"icon-{variant}.png"))
        render(512, variant).save(png_path, format="PNG", optimize=True)
        print(f"wrote {ico_path} and {png_path}")
    if preview:
        preview_sheet(rendered, preview)


def preview_sheet(rendered, path):
    """Both icons at 256..16 px on dark and light backdrops, small sizes also zoomed 2x."""
    sheet = Image.new("RGBA", (1120, 680), (24, 25, 30, 255))
    sheet.paste(Image.new("RGBA", (560, 680), (240, 241, 245, 255)), (560, 0))
    for row, variant in enumerate(("dark", "light")):
        y0 = 32 + row * 324
        imgs = rendered[variant]
        for x0 in (28, 588):
            sheet.alpha_composite(imgs[256], (x0, y0))
            sx = x0 + 278
            for s in (64, 48, 32, 24, 16):
                sheet.alpha_composite(imgs[s], (sx, y0 + 24))
                sx += s + 14
            sx = x0 + 278
            for s in (48, 32, 24, 16):
                z = imgs[s].resize((s * 2, s * 2), Image.NEAREST)
                sheet.alpha_composite(z, (sx, y0 + 130))
                sx += s * 2 + 12
    sheet.save(path, format="PNG")
    print(f"wrote {path}")


if __name__ == "__main__":
    build_all(sys.argv[1] if len(sys.argv) > 1 else None)
