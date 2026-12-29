#!/usr/bin/env python3
"""Draws what the installers show, from the clay ball in the icon. The pictures are in the
repository, so only run this after a change here: python3 packaging/artwork.py (needs Pillow)."""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).parent
FONTS = HERE.parent / "crates/flesh-carver/fonts"
BALL = Image.open(HERE / "clay-ball.png").convert("RGBA")
# The same from closer by, with the cut wide open.
CUT = Image.open(HERE / "clay-cut.png").convert("RGBA")
# As in the program: crates/flesh-viewport/src/colors.rs, and the tile behind the Mac icon.
SLATE, NIGHT = (62, 69, 83), (22, 25, 31)
PANEL, OXBLOOD, BONE = (0x16, 0x19, 0x1F), (0x7A, 0x23, 0x2D), (0xF7, 0xF5, 0xF0)
SMOOTH = 2


def fade(size, top, bottom):
    line = Image.linear_gradient("L").resize(size)
    return Image.composite(Image.new("RGB", size, bottom), Image.new("RGB", size, top), line)


def ball(picture, width, at, turn=0, shade=0.55, art=BALL):
    """Puts the ball there, with a soft shadow below it. `at` is its middle."""
    art = art.rotate(turn, Image.BICUBIC, expand=True)
    art = art.crop(art.getbbox())
    art = art.resize((width, round(art.height * width / art.width)), Image.LANCZOS)
    corner = (at[0] - art.width // 2, at[1] - art.height // 2)
    alpha = Image.new("L", picture.size)
    alpha.paste(art.getchannel("A"), (corner[0], corner[1] + width // 22))
    alpha = alpha.filter(ImageFilter.GaussianBlur(width / 16)).point(lambda a: round(a * shade))
    picture.paste((0, 0, 0), (0, 0), alpha)
    picture.paste(art, corner, art)


def write(picture, at, text, size, color, weight="700Bold"):
    font = ImageFont.truetype(FONTS / f"SchibstedGrotesk_{weight}.ttf", size)
    ImageDraw.Draw(picture).text(at, text, color, font)


def windows():
    """Windows Installer stretches these over the whole page: 370 by 270 of its units, which are
    493 by 360 pixels on a plain screen. Twice that stays sharp on a dense one."""
    size, foot = (986, 720), 614

    def footer(picture):
        draw = ImageDraw.Draw(picture)
        draw.rectangle((0, foot, *size), PANEL)
        draw.rectangle((0, foot, size[0], foot + 3), OXBLOOD)
        return picture

    first = fade(size, SLATE, NIGHT)
    ball(first, 560, (190, 330), turn=6)
    write(first, (478, 112), "Flesh", 118, BONE)
    write(first, (478, 218), "Carver", 118, BONE)
    footer(first).save(HERE / "windows/first.jpg", quality=95, subsampling=0)

    other = fade(size, SLATE, NIGHT)
    ball(other, 150, (884, 88))
    footer(other).save(HERE / "windows/other.jpg", quality=95, subsampling=0)

    # On the few pages that come from WiX itself, such as the one about files in use.
    banner = fade((986, 116), SLATE, NIGHT)
    ball(banner, 84, (924, 56))
    ImageDraw.Draw(banner).rectangle((0, 113, 986, 116), OXBLOOD)
    banner.save(HERE / "windows/banner.jpg", quality=95, subsampling=0)


def mac():
    """Finder writes the names below the icons in black, so it is light down there."""
    for scale, name in ((1, "window.png"), (2, "window@2x.png")):
        s = scale * SMOOTH
        picture = fade((660 * s, 440 * s), BONE, (0xDD, 0xD8, 0xCE))
        draw = ImageDraw.Draw(picture)
        head = fade((660 * s, 118 * s), SLATE, NIGHT)
        picture.paste(head, (0, 0))
        draw.rectangle((0, 118 * s, 660 * s, 121 * s), OXBLOOD)
        write(picture, (36 * s, 24 * s), "Flesh Carver", 40 * s, BONE)
        write(picture, (38 * s, 76 * s), "Drag it into Applications", 17 * s, (0xC9, 0xCC, 0xD4), "400Regular")
        # A cut that points from one icon to the other.
        y = 262 * s
        draw.polygon([(268 * s, y), (372 * s, y - 7 * s), (372 * s, y + 7 * s)], OXBLOOD)
        draw.polygon([(366 * s, y - 20 * s), (396 * s, y), (366 * s, y + 20 * s), (374 * s, y)], OXBLOOD)
        picture = picture.resize((660 * scale, 440 * scale), Image.LANCZOS)
        picture.save(HERE / "mac" / name, dpi=(72 * scale, 72 * scale))


def about():
    """Behind the text in the About window, which is 720 by 440. Twice that stays sharp on a dense
    screen. The right side is empty, because the program writes there itself."""
    size, foot = (1440, 880), 744
    picture = fade(size, SLATE, NIGHT)
    ball(picture, 740, (238, 500), art=CUT)
    draw = ImageDraw.Draw(picture)
    draw.rectangle((0, foot, *size), PANEL)
    draw.rectangle((0, foot, size[0], foot + 3), OXBLOOD)
    folder = HERE.parent / "crates/flesh-carver/pictures"
    picture.save(folder / "about.jpg", quality=90, subsampling=0, optimize=True)


windows()
mac()
about()
