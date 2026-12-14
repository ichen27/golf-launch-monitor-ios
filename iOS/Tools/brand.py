"""Build the Dimple typeface files and logo artwork from their open-licence sources.

Run from the repository root with the three variable fonts from github.com/google/fonts:

    python -m pip install fonttools brotli uharfbuzz
    python iOS/Tools/brand.py Fraunces.ttf Fraunces-Italic.ttf BricolageGrotesque.ttf

Fraunces becomes two fixed styles for headlines and large numbers, at full softness
and without the wonky alternates. Its numerals are proportional, so equal-width
copies are added behind the standard tabular-figures feature for live readings. The app loads the TTF files and the web controls
embed the smaller WOFF2 files. Bricolage Grotesque supplies the outlines of the
wordmark only, so the font itself is not shipped.
"""

import copy
import io
import json
import pathlib
import sys

import uharfbuzz as hb
from fontTools import subset
from fontTools.otlLib import builder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables import otTables
from fontTools.varLib import instancer

ROOT = pathlib.Path(__file__).resolve().parents[2]
APP_FONTS = ROOT / "iOS/App/Fonts"
WEB_FONTS = ROOT / "course/fonts"
ASSETS = ROOT / "iOS/App/Assets.xcassets"

ORANGE = "#FF8A1F"
NIGHT = "#0F0C0A"

# Western European text plus the punctuation, fractions and signs the app shows.
APP_TEXT = (
    list(range(0x20, 0x7F))
    + list(range(0xA0, 0x100))
    + [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x2032, 0x2033]
    + [0x2212, 0x215B, 0x2190, 0x2191, 0x2192, 0x2193]
)
WEB_TEXT = list(range(0x20, 0x7F)) + [
    0xA0,
    0xB0,
    0xB7,
    0xBD,
    0xD7,
    0x2013,
    0x2019,
    0x2212,
    0x215B,
]


def rename(font, style):
    family, post = "Fraunces Soft", "FrauncesSoft-" + style
    names = {1: family, 2: style, 3: post, 4: f"{family} {style}", 6: post}
    table = font["name"]
    table.names = [n for n in table.names if n.nameID not in (16, 17, 21, 22, 25)]
    for record in table.names:
        if record.nameID in names:
            record.string = names[record.nameID]


def tabular(font, width=1170):
    """Add equal-width numerals as the tnum feature, centred in a shared advance."""
    glyf, hmtx, cmap = font["glyf"], font["hmtx"], font.getBestCmap()
    swaps = {}
    for code in range(0x30, 0x3A):
        name = cmap[code]
        advance, bearing = hmtx[name]
        shift = round((width - advance) / 2)
        glyph = copy.deepcopy(glyf[name])
        glyph.coordinates.translate((shift, 0))
        glyph.xMin += shift
        glyph.xMax += shift
        glyf[name + ".tnum"] = glyph
        hmtx[name + ".tnum"] = (width, bearing + shift)
        swaps[name] = name + ".tnum"
    font.setGlyphOrder(glyf.glyphOrder)
    table = font["GSUB"].table
    table.LookupList.Lookup.append(
        builder.buildLookup([builder.buildSingleSubstSubtable(swaps)])
    )
    record = otTables.FeatureRecord()
    record.FeatureTag = "tnum"
    record.Feature = otTables.Feature()
    record.Feature.FeatureParams = None
    record.Feature.LookupListIndex = [len(table.LookupList.Lookup) - 1]
    table.FeatureList.FeatureRecord.append(record)
    index = len(table.FeatureList.FeatureRecord) - 1
    for script in table.ScriptList.ScriptRecord:
        systems = [script.Script.DefaultLangSys] + [
            r.LangSys for r in script.Script.LangSysRecord
        ]
        for system in filter(None, systems):
            system.FeatureIndex.append(index)


def fraunces(source, style, optical):
    def build(text, flavor):
        font = instancer.instantiateVariableFont(
            TTFont(source), {"SOFT": 100, "WONK": 0, "opsz": optical, "wght": 400}
        )
        rename(font, style)
        options = subset.Options()
        options.layout_features = ["*"]
        options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
        options.notdef_outline = True
        options.flavor = flavor
        tool = subset.Subsetter(options)
        tool.populate(unicodes=text)
        tool.subset(font)
        tabular(font)  # after subsetting, which would discard the new feature
        font.flavor = flavor
        return font

    APP_FONTS.mkdir(parents=True, exist_ok=True)
    WEB_FONTS.mkdir(parents=True, exist_ok=True)
    build(APP_TEXT, None).save(APP_FONTS / f"FrauncesSoft-{style}.ttf")
    build(WEB_TEXT, "woff2").save(WEB_FONTS / f"FrauncesSoft-{style}.woff2")


def wordmark(source, text="dimple", tracking=-0.035):
    """Outline the lowercase wordmark at the heaviest weight as one SVG path."""
    font = instancer.instantiateVariableFont(
        TTFont(source), {"wght": 800, "wdth": 100, "opsz": 28}
    )
    data = io.BytesIO()
    font.save(data)
    shaper = hb.Font(hb.Face(data.getvalue()))
    buffer = hb.Buffer()
    buffer.add_str(text)
    buffer.guess_segment_properties()
    hb.shape(shaper, buffer, {})
    glyphs = font.getGlyphSet()
    order = font.getGlyphOrder()
    upm = font["head"].unitsPerEm
    top = font["OS/2"].sTypoAscender
    pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
    box = BoundsPen(glyphs)
    x = 0.0
    for info, pos in zip(buffer.glyph_infos, buffer.glyph_positions):
        place = (1, 0, 0, -1, x + pos.x_offset, top - pos.y_offset)
        for target in (pen, box):
            glyphs[order[info.codepoint]].draw(TransformPen(target, place))
        x += pos.x_advance + tracking * upm
    left, low, right, high = box.bounds
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{(right - left) / 10:.1f}" height="{(high - low) / 10:.1f}" '
        f'viewBox="{left:.0f} {low:.0f} {right - left:.0f} {high - low:.0f}">\n<path d="{pen.getCommands()}"/>\n</svg>\n'
    )
    image(svg, "Wordmark", template=True)


def mark():
    """The ball: one orange disc with a centre dimple and a ring of six."""
    spots = [
        (32, 32),
        (45, 32),
        (38.5, 43.3),
        (25.5, 43.3),
        (19, 32),
        (25.5, 20.7),
        (38.5, 20.7),
    ]
    dimples = "".join(f'<circle cx="{x}" cy="{y}" r="4.6"/>' for x, y in spots)
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">\n'
        f'<circle cx="32" cy="32" r="30" fill="{ORANGE}"/>\n'
        f'<g fill="{NIGHT}" fill-opacity=".82">{dimples}</g>\n</svg>\n'
    )
    image(svg, "Mark", template=False)


def image(svg, name, template):
    folder = ASSETS / f"{name}.imageset"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{name}.svg").write_text(svg)
    contents = {
        "images": [{"filename": f"{name}.svg", "idiom": "universal"}],
        "info": {"author": "xcode", "version": 1},
        "properties": {
            "preserves-vector-representation": True,
            "template-rendering-intent": "template" if template else "original",
        },
    }
    (folder / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    upright, italic, grotesque = sys.argv[1:]
    fraunces(upright, "Regular", 48)
    fraunces(italic, "Italic", 24)
    wordmark(grotesque)
    mark()
