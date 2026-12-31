//! Regenerate the bundled Fraunces Soft subsets and Dimple SVGs from the
//! three upstream variable TTFs. Keep output separate from the input assets.
use super::*;
use kurbo::{BezPath, Shape};
use sigilbuzz::{shape, tables::PathOp, Buffer, Face, Font};
use sigilbuzz_subset::{instance_user, subset, AxisLimit, SubsetInput, UserInstanceInput};
use write_fonts::{
    from_obj::ToOwnedTable,
    read::{FontRef, TableProvider},
    tables::{
        glyf::{GlyfLocaBuilder, Glyph},
        gsub::{Gsub, SingleSubst, SubstitutionLookup},
        head::Head,
        hhea::Hhea,
        hmtx::{Hmtx, LongMetric},
        layout::{CoverageTable, Feature, FeatureRecord, LangSys, Lookup},
        maxp::Maxp,
        name::Name,
    },
    types::{GlyphId, GlyphId16, Tag},
    FontBuilder,
};

fn instance(source: &Path, axes: &[([u8; 4], f32)]) -> Result<Vec<u8>> {
    let bytes = fs::read(source)?;
    let face = Face::parse_bytes(&bytes, 0)?;
    let input = axes
        .iter()
        .fold(UserInstanceInput::new(), |cfg, &(tag, value)| {
            cfg.with_axis(tag, AxisLimit::Pin(value))
        });
    let output = instance_user(&face, &input)?;
    if !output.warnings.is_empty() {
        return Err(format!("unexpected font instancing warnings: {:?}", output.warnings).into());
    }
    Ok(output.bytes)
}
fn charset(web: bool) -> Vec<char> {
    let mut cps = (0x20..=0x7e).collect::<Vec<_>>();
    if web {
        cps.extend([0xa0, 0xb0, 0xb7, 0xbd, 0xd7, 0x2013, 0x2019, 0x2212, 0x215b]);
    } else {
        cps.extend(0xa0..=0xff);
        cps.extend([
            0x2013, 0x2014, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2026, 0x2032, 0x2033, 0x2212,
            0x215b, 0x2190, 0x2191, 0x2192, 0x2193,
        ]);
    }
    cps.into_iter().filter_map(char::from_u32).collect()
}
fn rename(font: &FontRef<'_>, style: &str) -> Result<Name> {
    let mut name: Name = font.name()?.to_owned_table();
    name.name_record
        .retain(|r| matches!(r.name_id.to_u16(), 0..=6 | 13 | 14));
    for r in &mut name.name_record {
        let text = match r.name_id.to_u16() {
            1 => "Fraunces Soft".to_string(),
            2 => style.to_string(),
            3 | 6 => format!("FrauncesSoft-{style}"),
            4 => format!("Fraunces Soft {style}"),
            _ => continue,
        };
        r.string.set(text);
    }
    Ok(name)
}

fn add_feature(gsub: &mut Gsub, mut swaps: Vec<(GlyphId16, GlyphId16)>) -> Result<()> {
    swaps.sort_unstable();
    let (old, new) = swaps.into_iter().unzip();
    let single = SingleSubst::format_2(CoverageTable::format_1(old), new);
    let lookup = SubstitutionLookup::Single(Lookup::new(Default::default(), vec![single]));
    let lookups = &mut gsub
        .lookup_list
        .as_mut()
        .ok_or("missing lookup list")?
        .lookups;
    let id = u16::try_from(lookups.len())?;
    lookups.push(lookup.into());
    let tag = Tag::new(b"tnum");
    let features = &mut gsub
        .feature_list
        .as_mut()
        .ok_or("missing feature list")?
        .feature_records;
    if features.iter().any(|f| f.feature_tag == tag) {
        return Err("expected proportional digits without a tnum feature".into());
    }
    let index = features.partition_point(|f| f.feature_tag < tag);
    features.insert(index, FeatureRecord::new(tag, Feature::new(None, vec![id])));
    // Preserve the existing sorted feature list and all language references.
    let index = u16::try_from(index)?;
    let extend = |lang: &mut LangSys| -> Result<()> {
        for id in lang
            .feature_indices
            .iter_mut()
            .chain([&mut lang.required_feature_index])
        {
            if *id >= index && *id != u16::MAX {
                *id = id.checked_add(1).ok_or("feature overflow")?;
            }
        }
        lang.feature_indices.push(index);
        Ok(())
    };
    for record in &mut gsub
        .script_list
        .as_mut()
        .ok_or("missing script list")?
        .script_records
    {
        if let Some(lang) = record.script.default_lang_sys.as_mut() {
            extend(lang)?;
        }
        for system in &mut record.script.lang_sys_records {
            extend(&mut system.lang_sys)?;
        }
    }
    Ok(())
}

fn tabular(bytes: &[u8], style: &str) -> Result<Vec<u8>> {
    const WIDTH: u16 = 1170;
    let face = Face::parse_bytes(bytes, 0)?;
    let cmap = face.cmap()?;
    let font = FontRef::new(bytes)?;
    let mut head: Head = font.head()?.to_owned_table();
    let mut hhea: Hhea = font.hhea()?.to_owned_table();
    let mut hmtx: Hmtx = font.hmtx()?.to_owned_table();
    let mut maxp: Maxp = font.maxp()?.to_owned_table();
    let mut gsub: Gsub = font.gsub()?.to_owned_table();
    let name = rename(&font, style)?;
    let (loca, glyf) = (font.loca(None)?, font.glyf()?);
    let get = |id: u16| -> Result<Glyph> {
        Ok(loca
            .get_glyf(GlyphId::new(id.into()), &glyf)?
            .map_or(Glyph::Empty, |g| g.to_owned_table()))
    };
    let mut glyphs = GlyfLocaBuilder::new();
    for gid in 0..maxp.num_glyphs {
        glyphs.add_glyph(&get(gid)?)?;
    }
    let last = hmtx.h_metrics.last().ok_or("no glyph metrics")?.advance;
    for lsb in hmtx.left_side_bearings.drain(..) {
        hmtx.h_metrics.push(LongMetric::new(last, lsb));
    }
    if hmtx.h_metrics.len() != maxp.num_glyphs as usize {
        return Err("mismatched glyph count".into());
    }
    let mut swaps = Vec::new();
    for digit in '0'..='9' {
        let gid = cmap.glyph_id(digit).ok_or("missing digit")?;
        let metric = hmtx
            .h_metrics
            .get(gid as usize)
            .ok_or("missing digit metric")?;
        let delta = ((WIDTH as f64 - metric.advance as f64) * 0.5).round_ties_even() as i16;
        let shift = |x: i16| x.checked_add(delta).ok_or("digit translation overflow");
        let Glyph::Simple(mut glyph) = get(gid)? else {
            return Err("expected a simple Fraunces numeral".into());
        };
        for contour in &mut glyph.contours {
            let mut points = contour.iter().copied().collect::<Vec<_>>();
            for point in &mut points {
                point.x = shift(point.x)?;
            }
            *contour = points.into();
        }
        glyph.bbox.x_min = shift(glyph.bbox.x_min)?;
        glyph.bbox.x_max = shift(glyph.bbox.x_max)?;
        glyphs.add_glyph(&glyph)?;
        hmtx.h_metrics
            .push(LongMetric::new(WIDTH, shift(metric.side_bearing)?));
        swaps.push((GlyphId16::new(gid), GlyphId16::new(maxp.num_glyphs)));
        maxp.num_glyphs = maxp.num_glyphs.checked_add(1).ok_or("too many glyphs")?;
    }
    hhea.number_of_h_metrics = maxp.num_glyphs;
    add_feature(&mut gsub, swaps)?;
    let (glyf, loca, format) = glyphs.build();
    head.index_to_loc_format = format as i16;
    let output = FontBuilder::new()
        .add_table(&head)?
        .add_table(&hhea)?
        .add_table(&hmtx)?
        .add_table(&maxp)?
        .add_table(&glyf)?
        .add_table(&loca)?
        .add_table(&gsub)?
        .add_table(&name)?
        .copy_missing_tables(font)
        .build();
    verify_digits(&output)?;
    Ok(output)
}
fn verify_digits(bytes: &[u8]) -> Result<()> {
    let face = Face::parse_bytes(bytes, 0)?;
    let em = face.head()?.units_per_em;
    let font = Font::new(face, em as f32);
    let mut text = Buffer::new();
    text.push_str("0123456789");
    let digits = shape(
        &font,
        &text,
        &[sigilbuzz::Feature {
            tag: *b"tnum",
            value: 1,
        }],
    )?;
    if digits.glyphs.len() != 10 || digits.glyphs.iter().any(|g| g.x_advance != 1170) {
        return Err("tabular figures do not have the shared width".into());
    }
    Ok(())
}
fn fraunces(path: &Path, style: &str, optical: f32) -> Result<(Vec<u8>, Vec<u8>)> {
    let pinned = instance(
        path,
        &[
            (*b"SOFT", 100.),
            (*b"WONK", 0.),
            (*b"opsz", optical),
            (*b"wght", 400.),
        ],
    )?;
    let face = Face::parse_bytes(&pinned, 0)?;
    let cmap = face.cmap()?;
    let cut = |web: bool| -> Result<Vec<u8>> {
        let gids = charset(web)
            .into_iter()
            .filter_map(|c| cmap.glyph_id(c))
            .collect();
        let input = SubsetInput {
            gids,
            retain_hints: true,
            ..Default::default()
        };
        let result = subset(&face, &input)?;
        if !result.warnings.is_empty() {
            return Err(format!("font subset warnings: {:?}", result.warnings).into());
        }
        tabular(&result.bytes, style)
    };
    let app = cut(false)?;
    let web = ttf2woff2::encode(&cut(true)?, Default::default())?;
    Ok((app, web))
}
fn number(x: f64) -> String {
    format!("{x:.1}").trim_end_matches(".0").to_owned()
}
fn wordmark(source: &Path) -> Result<String> {
    let bytes = instance(
        source,
        &[(*b"wght", 800.), (*b"wdth", 100.), (*b"opsz", 28.)],
    )?;
    let face = Face::parse_bytes(&bytes, 0)?;
    let em = face.head()?.units_per_em as f64;
    let top = FontRef::new(&bytes)?.os2()?.s_typo_ascender() as f64;
    let font = Font::new(face, em as f32);
    let mut text = Buffer::new();
    text.push_str("dimple");
    let run = shape(&font, &text, &[])?;
    let face = Face::parse_bytes(&bytes, 0)?;
    let mut x = 0.;
    let mut d = String::new();
    let mut path = BezPath::new();
    for glyph in run.glyphs {
        let outline = face
            .glyph_outline(glyph.glyph_id.try_into()?)?
            .ok_or("missing wordmark outline")?;
        let project = |u: f32, v: f32| {
            (
                x + glyph.x_offset as f64 + u as f64,
                top - glyph.y_offset as f64 - v as f64,
            )
        };
        let pair = |(x, y): (f64, f64)| format!("{} {}", number(x), number(y));
        for op in outline.ops() {
            match *op {
                PathOp::MoveTo { x, y } => {
                    let p = project(x, y);
                    path.move_to(p);
                    d += &format!("M{}", pair(p));
                }
                PathOp::LineTo { x, y } => {
                    let p = project(x, y);
                    path.line_to(p);
                    d += &format!("L{}", pair(p));
                }
                PathOp::QuadTo { cx, cy, x, y } => {
                    let (a, b) = (project(cx, cy), project(x, y));
                    path.quad_to(a, b);
                    d += &format!("Q{} {}", pair(a), pair(b));
                }
                PathOp::Close => {
                    path.close_path();
                    d.push('Z');
                }
                PathOp::CubicTo { .. } => return Err("expected a quadratic TTF wordmark".into()),
            }
        }
        x += glyph.x_advance as f64 - 0.035 * em;
    }
    let bounds = path.bounding_box();
    let (w, h) = (bounds.width(), bounds.height());
    if w <= 0. || h <= 0. {
        return Err("empty wordmark".into());
    }
    Ok(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.1}\" height=\"{:.1}\" viewBox=\"{:.0} {:.0} {w:.0} {h:.0}\">\n<path d=\"{d}\"/>\n</svg>\n",w/10.,h/10.,bounds.x0,bounds.y0))
}
fn mark() -> String {
    let dots = [
        (32., 32.),
        (45., 32.),
        (38.5, 43.3),
        (25.5, 43.3),
        (19., 32.),
        (25.5, 20.7),
        (38.5, 20.7),
    ]
    .map(|(x, y)| format!("<circle cx=\"{x}\" cy=\"{y}\" r=\"4.6\"/>"))
    .join("");
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\" viewBox=\"0 0 64 64\">\n<circle cx=\"32\" cy=\"32\" r=\"30\" fill=\"#FF8A1F\"/>\n<g fill=\"#0F0C0A\" fill-opacity=\".82\">{dots}</g>\n</svg>\n")
}
pub fn generate(upright: &Path, italic: &Path, grotesque: &Path, out: &Path) -> Result<()> {
    let regular = fraunces(upright, "Regular", 48.)?;
    let slanted = fraunces(italic, "Italic", 24.)?;
    let wordmark = wordmark(grotesque)?;
    // A dedicated fresh output tree keeps the current application untouched.
    fs::create_dir(out)?;
    fs::create_dir_all(out.join("iOS/App/Fonts"))?;
    fs::create_dir_all(out.join("course/fonts"))?;
    for (style, (app, web)) in [("Regular", regular), ("Italic", slanted)] {
        fs::write(
            out.join(format!("iOS/App/Fonts/FrauncesSoft-{style}.ttf")),
            app,
        )?;
        fs::write(
            out.join(format!("course/fonts/FrauncesSoft-{style}.woff2")),
            web,
        )?;
    }
    for (name, svg, intent) in [
        ("Wordmark", wordmark, "template"),
        ("Mark", mark(), "original"),
    ] {
        let folder = out.join(format!("iOS/App/Assets.xcassets/{name}.imageset"));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(format!("{name}.svg")), svg)?;
        data::write_new(
            &folder.join("Contents.json"),
            &json!({"images":[{"filename":format!("{name}.svg"),"idiom":"universal"}],"info":{"author":"xcode","version":1},"properties":{"preserves-vector-representation":true,"template-rendering-intent":intent}}),
        )?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_controls_have_matching_digits_and_disc() -> Result<()> {
        let root = crate::shared::root();
        for name in ["Regular", "Italic"] {
            verify_digits(&fs::read(
                root.join(format!("iOS/App/Fonts/FrauncesSoft-{name}.ttf")),
            )?)?;
        }
        assert_eq!(
            mark(),
            fs::read_to_string(root.join("iOS/App/Assets.xcassets/Mark.imageset/Mark.svg"))?
        );
        Ok(())
    }
    #[test]
    fn reproduce_from_variable_fonts() -> Result<()> {
        let Some(root) = std::env::var_os("DIMPLE_BRAND_SOURCES") else {
            return Ok(());
        };
        let root = Path::new(&root);
        let tmp = crate::tests::Temp::new();
        let out = tmp.0.join("out");
        generate(
            &root.join("Fraunces.ttf"),
            &root.join("Fraunces-Italic.ttf"),
            &root.join("BricolageGrotesque.ttf"),
            &out,
        )?;
        for style in ["Regular", "Italic"] {
            let path = format!("iOS/App/Fonts/FrauncesSoft-{style}.ttf");
            let expected = fs::read(crate::shared::root().join(&path))?;
            let actual = fs::read(out.join(&path))?;
            let a = Face::parse_bytes(&actual, 0)?;
            let b = Face::parse_bytes(&expected, 0)?;
            let (ours, theirs) = (a.cmap()?, b.cmap()?);
            for c in charset(false) {
                assert_eq!(
                    ours.glyph_id(c).is_some(),
                    theirs.glyph_id(c).is_some(),
                    "missing {c}"
                );
            }
            let data = fs::read(out.join(format!("course/fonts/FrauncesSoft-{style}.woff2")))?;
            assert_eq!(&data[..4], b"wOF2");
        }
        let word =
            fs::read_to_string(out.join("iOS/App/Assets.xcassets/Wordmark.imageset/Wordmark.svg"))?;
        let bundled = fs::read_to_string(
            crate::shared::root().join("iOS/App/Assets.xcassets/Wordmark.imageset/Wordmark.svg"),
        )?;
        assert_eq!(word.lines().next(), bundled.lines().next());
        Ok(())
    }
}
