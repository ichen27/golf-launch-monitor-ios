//! Bag dimensions follow the dated camera study. Playing length includes an
//! assumed socket-to-sole gap projected along the shaft at the address lie.
use super::*;
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Spec {
    pub reference: &'static str,
    pub loft_deg: f64,
    pub lie_deg: f64,
    pub playing_m: f64,
    pub shaft_span_m: f64,
    pub assumed_socket_height_m: f64,
    pub bounce_deg: Option<f64>,
    pub volume_cc: Option<f64>,
}
pub fn spec(club: &str) -> Result<Spec> {
    let mut clearance = 0.012;
    let (name, loft, lie, inches): (&str, f64, f64, f64) = match club {
        "Driver" => {
            clearance = 0.028;
            ("G440 MAX", 10.5, 58.5, 46.)
        }
        "PW" => ("P790 2025", 44., 64., 35.75),
        "GW" => ("P790 2025", 49., 64., 35.5),
        "SW" => ("SM10 56.12 D", 56., 64., 35.25),
        "LW" => ("SM10 60.08 M", 60., 64., 35.),
        "2i" => ("Generic long iron", 17., 60., 39.5),
        "3i" => ("Generic long iron", 19., 60.5, 39.),
        _ => match club.as_bytes() {
            [n @ b'4'..=b'9', b'i'] => {
                let i = (n - b'4') as usize;
                (
                    "P790 2025",
                    [20., 23., 26.5, 30., 34., 39.][i],
                    61. + i as f64 / 2.,
                    38.5 - i as f64 / 2.,
                )
            }
            [n @ b'3'..=b'9', b'W'] => {
                let i = (n - b'3') as usize;
                clearance = (21. - i as f64) / 1000.;
                (
                    if i == 0 || i == 2 {
                        "GT3"
                    } else {
                        "Generic fairway wood"
                    },
                    [15., 16.5, 18., 19.5, 21., 22.5, 24.][i],
                    56.5 + i as f64 / 2.,
                    43. - i as f64 / 2.,
                )
            }
            [n @ b'2'..=b'9', b'H'] => {
                let i = (n - b'2') as usize;
                clearance = 0.016;
                (
                    "Generic hybrid",
                    [17.5, 20., 22.5, 25.5, 29., 33., 37., 41.][i],
                    58. + i as f64 / 2.,
                    40.75 - i as f64 / 2.,
                )
            }
            _ => {
                let lift = club
                    .strip_suffix('°')
                    .and_then(|v| v.get(2..))
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|v| (44..=64).contains(v) && v.is_multiple_of(2))
                    .ok_or("unknown club")?;
                let prefix = match lift {
                    44..=48 => "PW",
                    50..=52 => "GW",
                    54..=56 => "SW",
                    _ => "LW",
                };
                if club != format!("{prefix}{lift}°") {
                    return Err("unknown wedge".into());
                }
                (
                    "Generic loft wedge",
                    lift as f64,
                    64.,
                    35.875 - (lift - 44) as f64 / 16.,
                )
            }
        },
    };
    let playing_m = inches * 0.0254;
    Ok(Spec {
        reference: name,
        loft_deg: loft,
        lie_deg: lie,
        playing_m,
        shaft_span_m: playing_m - clearance / lie.to_radians().sin(),
        assumed_socket_height_m: clearance,
        bounce_deg: match club.get(..2) {
            Some("SW") => Some(12.),
            Some("LW") => Some(8.),
            _ => None,
        },
        volume_cc: (club == "Driver").then_some(460.),
    })
}
pub fn wrist_offsets(lefty: bool) -> [V; 2] {
    let [lead, trail] = [V::new(0.035, 0.034, 0.064), V::new(-0.036, 0.039, -0.019)];
    if lefty {
        [trail, lead].map(|v| v * V::new(1., -1., 1.))
    } else {
        [lead, trail]
    }
}
/// The rows of the second return value are the face normal, heel, and up.
pub fn face(club: &str, lefty: bool) -> Result<(V, M)> {
    let data = spec(club)?;
    let (span, height) = match club {
        "Driver" => (0.046, 0.031),
        _ if club.ends_with('i') => (0.041, 0.011),
        _ if club.ends_with('W') && club.as_bytes()[0].is_ascii_digit() => (0.036, 0.023),
        _ => (0.040, 0.009),
    };
    let (s, c) = data.lie_deg.to_radians().sin_cos();
    let (sl, cl) = data.loft_deg.to_radians().sin_cos();
    let sign = if lefty { 1. } else { -1. };
    let toe = V::new(0., sign * s, -c);
    let up = V::new(0., sign * c, s);
    let center = V::new(0.011, 0., 0.100 - data.shaft_span_m)
        + span * toe
        + (height - data.assumed_socket_height_m) * up;
    Ok((
        center,
        M::from_cols(cl * V::X + sl * up, -toe, cl * up - sl * V::X).transpose(),
    ))
}
pub fn sweet_spot(club: &str, lefty: bool) -> Result<V> {
    Ok(face(club, lefty)?.0)
}

pub(crate) type Paint = (&'static str, [f64; 3], f64, f64);
pub(crate) fn layer(name: &str, kind: &str, paints: &[Paint]) -> String {
    layer_with_maps(name, kind, paints, &[])
}
pub(super) fn layer_with_maps(
    name: &str,
    kind: &str,
    paints: &[Paint],
    maps: &[(&str, &str, [f64; 3])],
) -> String {
    use std::fmt::Write;
    let mut source=format!("#usda 1.0\n(\n    defaultPrim = \"{name}\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\ndef {kind} \"{name}\"\n{{\n    def Scope \"Looks\"\n    {{\n");
    for &(label, color, rough, metal) in paints {
        let color = export::vec3(V::from_array(color));
        let mut texture = String::new();
        let mut link = String::new();
        if let Some((_, file, [r, g, b])) = maps.iter().find(|v| v.0 == label) {
            texture = format!(
                r#"            def Shader "UV"
            {{
                uniform token info:id = "UsdPrimvarReader_float2"
                string inputs:varname = "st"
                float2 outputs:result
            }}
            def Shader "Map"
            {{
                uniform token info:id = "UsdUVTexture"
                float2 inputs:st.connect = </{name}/Looks/{label}/UV.outputs:result>
                asset inputs:file = @./{file}@
                token inputs:sourceColorSpace = "sRGB"
                float4 inputs:scale = ({r},{g},{b},1)
                float3 outputs:rgb
            }}
"#
            );
            link=format!("                color3f inputs:diffuseColor.connect = </{name}/Looks/{label}/Map.outputs:rgb>\n");
        }
        writeln!(
            source,
            r#"        def Material "{label}"
        {{
            token outputs:surface.connect = </{name}/Looks/{label}/Surface.outputs:surface>
{texture}            def Shader "Surface"
            {{
                uniform token info:id = "UsdPreviewSurface"
                color3f inputs:diffuseColor = {color}
{link}                float inputs:metallic = {metal}
                float inputs:roughness = {rough}
                token outputs:surface
            }}
        }}"#
        )
        .unwrap();
    }
    source.push_str("    }\n");
    source
}

pub(crate) struct Mesh {
    pub(crate) name: &'static str,
    pub(crate) paint: &'static str,
    pub(crate) points: Vec<V>,
    pub(crate) faces: Vec<Vec<usize>>,
    pub(crate) normals: Vec<V>,
}
impl Mesh {
    pub(crate) fn new(
        name: &'static str,
        points: Vec<V>,
        faces: Vec<Vec<usize>>,
        paint: &'static str,
    ) -> Self {
        Self {
            name,
            paint,
            points,
            faces,
            normals: vec![],
        }
    }
    pub(crate) fn emit(
        &self,
        src: &mut String,
        root: &str,
        paints: &[Paint],
        binding: Option<&str>,
    ) {
        use std::fmt::Write;
        let vectors = |data: &[V]| {
            data.iter()
                .map(|&p| export::vec3(p))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let counts: Vec<_> = self.faces.iter().map(Vec::len).collect();
        let indices: Vec<_> = self.faces.iter().flatten().collect();
        let color = paints
            .iter()
            .find(|p| p.0 == self.paint)
            .expect("internal paint")
            .1;
        let display = export::vec3(V::from_array(color));
        let name = self.name;
        let paint = self.paint;
        let points = vectors(&self.points);
        let indent = if binding.is_some() {
            "    "
        } else {
            "        "
        };
        let api = if binding.is_some() {
            ", \"SkelBindingAPI\""
        } else {
            ""
        };
        writeln!(
            src,
            r#"{indent}def Mesh "{name}" (
{indent}    prepend apiSchemas = ["MaterialBindingAPI"{api}]
{indent})
{indent}{{
{indent}    int[] faceVertexCounts = {counts:?}
{indent}    int[] faceVertexIndices = {indices:?}
{indent}    rel material:binding = </{root}/Looks/{paint}>
{indent}    point3f[] points = [{points}]
{indent}    color3f[] primvars:displayColor = [{display}]
{indent}    uniform token subdivisionScheme = "none""#
        )
        .unwrap();
        if !self.normals.is_empty() {
            writeln!(src,"{indent}    normal3f[] normals = [{}] (\n{indent}        interpolation = \"vertex\"\n{indent}    )",vectors(&self.normals)).unwrap();
        }
        if let Some(data) = binding {
            src.push_str(data);
        }
        writeln!(src, "{indent}}}").unwrap();
    }
}

mod gear;
#[allow(unused_imports)]
pub(crate) use gear::{forged, head, shaft};
pub use gear::{forged_sole, make_equipment, replace_club};

pub(super) mod character;
pub use character::{build_library, make_character};
pub fn run(args: &[String]) -> Result<()> {
    let [folder, grasp] = args else {
        return Err("video-club-assets FOLDER GRASP".into());
    };
    build_library(Path::new(folder), Path::new(grasp))
}
#[cfg(test)]
pub(super) mod tests;
