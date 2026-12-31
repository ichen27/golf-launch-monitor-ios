//! Small typed authoring helpers for this study's USD Preview Surface layers.
use super::*;
use std::collections::BTreeMap;
pub(crate) type P = [f64; 3];

pub(crate) fn tuple([x, y, z]: P) -> String {
    format!("({x}, {y}, {z})")
}
pub(crate) fn matrix(m: DMat4) -> String {
    let rows = m
        .to_cols_array_2d()
        .map(|[x, y, z, w]| format!("({x}, {y}, {z}, {w})"));
    format!("({})", rows.join(", "))
}
pub(crate) fn grid(n: usize, m: usize) -> Vec<Vec<usize>> {
    (0..n - 1)
        .flat_map(|i| {
            (0..m - 1).map(move |j| {
                let a = i * m + j;
                vec![a, a + m, a + m + 1, a + 1]
            })
        })
        .collect()
}
pub(crate) fn line(i: usize, n: usize, a: f64, b: f64) -> f64 {
    a + (b - a) * i as f64 / (n - 1) as f64
}
pub(crate) fn uniform(r: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * r.uniform()
}
pub(crate) fn random(r: &mut Rng, a: P, b: P) -> V {
    V::from_array(std::array::from_fn(|i| uniform(r, a[i], b[i])))
}
pub(crate) fn vertices(points: &[V]) -> String {
    let mut s = String::with_capacity(points.len() * 39);
    for p in points {
        let [x, y, z] = p.as_vec3().to_array();
        write!(s, "({x}, {y}, {z}),").unwrap();
    }
    s
}
pub(crate) fn trs(p: P, rotation: Option<(&str, f64)>, size: Option<P>) -> String {
    let mut out = format!("double3 xformOp:translate = {}\n", tuple(p));
    let mut order = vec!["xformOp:translate".to_string()];
    if let Some((axis, angle)) = rotation {
        writeln!(out, "float xformOp:rotate{axis} = {angle}").unwrap();
        order.push(format!("xformOp:rotate{axis}"));
    }
    if let Some(sz) = size {
        writeln!(out, "float3 xformOp:scale = {}", tuple(sz)).unwrap();
        order.push("xformOp:scale".into());
    }
    writeln!(out, "uniform token[] xformOpOrder = {order:?}").unwrap();
    out
}
pub(crate) fn transform(m: DMat4) -> String {
    format!(
        "matrix4d xformOp:transform = {}\nuniform token[] xformOpOrder = [\"xformOp:transform\"]\n",
        matrix(m)
    )
}
#[derive(Default)]
struct Paint {
    rgb: P,
    rough: f64,
    metal: f64,
    nodes: String,
    links: String,
}
#[derive(Default)]
pub(crate) struct Layer {
    pub(super) recess: f64,
    paints: BTreeMap<String, Paint>,
    pub world: String,
    pub ball: String,
    pub head: String,
    pub shaft: String,
}
impl Layer {
    pub fn paint(&mut self, name: &str, rgb: P, rough: f64, metal: f64) {
        self.paints.insert(
            name.to_string(),
            Paint {
                rgb,
                rough,
                metal,
                ..Default::default()
            },
        );
    }
    pub fn texture(
        &mut self,
        name: &str,
        file: &str,
        normal: bool,
        projection: bool,
        grade: Option<(P, P)>,
    ) {
        self.texture_space(name, file, normal, projection, grade, false);
    }
    pub(crate) fn projector(&mut self, name: &str, file: &str, gain: f64) {
        self.texture_space(name, file, false, true, Some(([gain; 3], [0.; 3])), true);
    }
    pub(crate) fn emission(&mut self, name: &str, color: P) {
        let paint = self.paints.get_mut(name).expect("missing study material");
        writeln!(
            paint.links,
            "color3f inputs:emissiveColor = {}",
            tuple(color)
        )
        .unwrap();
    }
    fn texture_space(
        &mut self,
        name: &str,
        file: &str,
        normal: bool,
        projection: bool,
        grade: Option<(P, P)>,
        srgb: bool,
    ) {
        let paint = self.paints.get_mut(name).expect("missing study material");
        let (node, slot, ty) = if normal {
            ("Normal", "normal", "normal3f")
        } else if projection {
            ("Color", "emissiveColor", "color3f")
        } else {
            ("Color", "diffuseColor", "color3f")
        };
        let space = if normal || projection && !srgb {
            "raw"
        } else {
            "sRGB"
        };
        if paint.nodes.is_empty() {
            paint.nodes.push_str("def Shader \"Coordinates\" {\nuniform token info:id = \"UsdPrimvarReader_float2\"\nstring inputs:varname = \"st\"\nfloat2 outputs:result\n}\n");
        }
        writeln!(
            paint.nodes,
            r#"def Shader "{node}" {{
uniform token info:id = "UsdUVTexture"
asset inputs:file = @./maps/{file}@
float2 inputs:st.connect = </World/Looks/{name}/Coordinates.outputs:result>
token inputs:sourceColorSpace = "{space}"
token inputs:wrapS = "repeat"
token inputs:wrapT = "repeat"
float3 outputs:rgb"#
        )
        .unwrap();
        let grade = if normal {
            grade.or(Some(([2.; 3], [-1.; 3])))
        } else if projection && !srgb {
            grade.or(Some(([200.; 3], [0.; 3])))
        } else {
            grade
        };
        if let Some(([a, b, c], [x, y, z])) = grade {
            writeln!(
                paint.nodes,
                "float4 inputs:scale = ({a}, {b}, {c}, 1)\nfloat4 inputs:bias = ({x}, {y}, {z}, 0)"
            )
            .unwrap();
        }
        paint.nodes.push_str("}\n");
        writeln!(
            paint.links,
            "{ty} inputs:{slot}.connect = </World/Looks/{name}/{node}.outputs:rgb>"
        )
        .unwrap();
    }
    pub(crate) fn materials(&self, root: &str) -> String {
        let mut source = String::new();
        for (name, p) in &self.paints {
            writeln!(
                source,
                r#"def Material "{name}" {{
token outputs:surface.connect = </World/Looks/{name}/Surface.outputs:surface>
def Shader "Surface" {{
uniform token info:id = "UsdPreviewSurface"
color3f inputs:diffuseColor = {}
float inputs:roughness = {}
float inputs:metallic = {}
{}token outputs:surface
}}
{}}}"#,
                tuple(p.rgb),
                p.rough,
                p.metal,
                p.links,
                p.nodes
            )
            .unwrap();
        }
        if root != "/World" {
            source = source.replace("/World/Looks/", &format!("{root}/Looks/"));
        }
        source
    }
    pub fn finish(self, start: f64, end: f64) -> String {
        let mut source = format!(
            r#"#usda 1.0
(
    defaultPrim = "World"
    metersPerUnit = 1
    upAxis = "Z"
    framesPerSecond = 240
    timeCodesPerSecond = 240
    startTimeCode = {start}
    endTimeCode = {end}
)
def Xform "World" {{
def Scope "Looks" {{
"#
        );
        source.push_str(&self.materials("/World"));
        source.push_str("}\n");
        source.push_str(&self.world);
        for (name, body) in [
            ("Ball", self.ball),
            ("Head", self.head),
            ("Shaft", self.shaft),
        ] {
            if !body.is_empty() {
                writeln!(source, "def Xform \"{name}\" {{\n{body}\n}}").unwrap();
            }
        }
        source.push_str("}\n");
        source
    }
    pub fn shape(&mut self, kind: &str, path: &str, mat: &str, attrs: &str) {
        let (out, name) = match path.split_once('/') {
            Some(("Head", name)) => (&mut self.head, name),
            Some(("Shaft", name)) => (&mut self.shaft, name),
            Some(("Ball", name)) => (&mut self.ball, name),
            _ => (&mut self.world, path),
        };
        writeln!(out,"def {kind} \"{name}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{\nrel material:binding = </World/Looks/{mat}>\n{attrs}\n}}").unwrap();
    }
    pub fn cuboid(&mut self, name: &str, p: P, size: P, mat: &str) {
        self.rotated_box(name, p, size, mat, None)
    }
    pub fn rotated_box(
        &mut self,
        name: &str,
        p: P,
        size: P,
        mat: &str,
        rotation: Option<(&str, f64)>,
    ) {
        self.shape(
            "Cube",
            name,
            mat,
            &format!("double size = 1\n{}", trs(p, rotation, Some(size))),
        );
    }
    pub fn cylinder(&mut self, name: &str, lo: f64, hi: f64, r: f64, mat: &str, [x, y]: [f64; 2]) {
        self.disc(name, [x, y, (lo + hi) / 2.], r, hi - lo, mat, None)
    }
    pub fn disc(
        &mut self,
        name: &str,
        p: P,
        r: f64,
        h: f64,
        mat: &str,
        rotation: Option<(&str, f64)>,
    ) {
        self.shape(
            "Cylinder",
            name,
            mat,
            &format!(
                "double radius = {r}\ndouble height = {h}\n{}",
                trs(p, rotation, None)
            ),
        );
    }
    pub fn rod(&mut self, name: &str, a: P, b: P, r: f64, mat: &str) {
        let (a, b) = (V::from_array(a), V::from_array(b));
        let rot = glam::DQuat::from_rotation_arc(V::Z, (b - a).normalize());
        let xform = transform(DMat4::from_rotation_translation(rot, (a + b) / 2.));
        self.shape(
            "Cylinder",
            name,
            mat,
            &format!(
                "double radius = {r}\ndouble height = {}\n{xform}",
                a.distance(b)
            ),
        )
    }
    pub fn sphere(&mut self, name: &str, p: P, r: f64, mat: &str, size: Option<P>) {
        self.shape(
            "Sphere",
            name,
            mat,
            &format!("double radius = {r}\n{}", trs(p, None, size)),
        );
    }
    pub fn curve(&mut self, name: &str, pts: &[V], width: f64, mat: &str, cubic: bool) {
        let kind = if cubic { "cubic" } else { "linear" };
        self.shape("BasisCurves",name,mat,&format!("uniform token type = \"{kind}\"\nuniform token basis = \"catmullRom\"\nint[] curveVertexCounts = [{}]\nfloat[] widths = [{width}] (interpolation = \"constant\")\npoint3f[] points = [{}]",pts.len(),vertices(pts)))
    }
    pub fn mesh(
        &mut self,
        name: &str,
        pts: &[V],
        faces: &[Vec<usize>],
        mat: &str,
        double: bool,
        uv: Option<&[[f64; 2]]>,
    ) {
        let counts: Vec<_> = faces.iter().map(Vec::len).collect();
        let index: Vec<_> = faces.iter().flatten().copied().collect();
        let mut attrs=format!("uniform token subdivisionScheme = \"none\"\nuniform bool doubleSided = {double}\npoint3f[] points = [{}]\nint[] faceVertexCounts = {counts:?}\nint[] faceVertexIndices = {index:?}\n",vertices(pts));
        if let Some(uv) = uv {
            attrs.push_str("texCoord2f[] primvars:st = [");
            for &[u, v] in uv {
                write!(attrs, "({}, {}),", u as f32, v as f32).unwrap();
            }
            attrs.push_str("] (interpolation = \"vertex\")\n");
        }
        self.shape("Mesh", name, mat, &attrs);
    }
    pub fn grass(&mut self, name: &str, pts: &[V], mat: &str) {
        let faces: Vec<_> = (0..pts.len())
            .step_by(3)
            .map(|i| vec![i, i + 1, i + 2])
            .collect();
        self.mesh(name, pts, &faces, mat, true, None);
    }
    pub fn panel(
        &mut self,
        name: &str,
        p: P,
        size: [f64; 2],
        power: f64,
        color: P,
        tilt: Option<f64>,
    ) {
        writeln!(self.world,"def RectLight \"{name}\" {{\nfloat inputs:width = {}\nfloat inputs:height = {}\nfloat inputs:intensity = {power}\ncolor3f inputs:color = {}\n{}\n}}",size[0],size[1],tuple(color),trs(p,tilt.map(|a|("X",a)),None)).unwrap();
    }
}
