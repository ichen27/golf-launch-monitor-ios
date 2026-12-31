use super::*;
use crate::{
    npz::Reader,
    venue::{
        omni_render::{array, number, scan::Rig},
        variants::grip::legacy::frame,
    },
};
use serde_json::{json, Value};
use std::{fmt::Write, fs};

// Author independent test geometry in centimetres. Two triangles share a UV
// seam. A third triangle ends beyond the wrist and must be removed.
fn fixture(height: usize) -> String {
    let mut src = r#"; FBX 7.4.0 project file
FBXHeaderExtension: {
 FBXHeaderVersion: 1003
 FBXVersion: 7400
}
GlobalSettings: {
 Version: 1000
 Properties70: {
  P: "UpAxis", "int", "Integer", "",2
  P: "UpAxisSign", "int", "Integer", "",1
  P: "FrontAxis", "int", "Integer", "",1
  P: "FrontAxisSign", "int", "Integer", "",-1
  P: "CoordAxis", "int", "Integer", "",0
  P: "CoordAxisSign", "int", "Integer", "",1
  P: "UnitScaleFactor", "double", "Number", "",1
 }
}
Objects: {
 Geometry: 101, "Geometry::Skin", "Mesh" {
  Vertices: *15 { a: 0,0,0, 10,0,0, 10,20,0, 0,20,0, 50,20,0 }
  PolygonVertexIndex: *9 { a: 0,1,-3, 2,3,-1, 2,4,-4 }
  LayerElementUV: 0 {
   Version: 101
   Name: "UV"
   MappingInformationType: "ByPolygonVertex"
   ReferenceInformationType: "IndexToDirect"
   UV: *18 { a: 0,0, 1,0, 1,1, 0.5,0.5, 0,1, 0,0, 0,0, 0,0, 0,0 }
   UVIndex: *9 { a: 0,1,2,3,4,5,6,7,8 }
  }
  Layer: 0 {
   Version: 100
   LayerElement: {
    Type: "LayerElementUV"
    TypedIndex: 0
   }
  }
 }
 Model: 102, "Model::Surface", "Mesh" {
  Properties70: {
   P: "Lcl Translation", "Lcl Translation", "", "A",0,0,80
  }
 }
 Deformer: 103, "Deformer::Skin", "Skin" { Version: 101 }
 Deformer: 104, "SubDeformer::Pelvis", "Cluster" {
  Indexes: *3 { a: 0,1,2 }
  Weights: *3 { a: 1,2,3 }
 }
 Deformer: 105, "SubDeformer::Hand", "Cluster" {
  Indexes: *2 { a: 3,4 }
  Weights: *2 { a: 1,1 }
 }
"#
    .to_string();
    let mut links=String::from("}\nConnections: {\n C: \"OO\",101,102\n C: \"OO\",102,0\n C: \"OO\",103,101\n C: \"OO\",104,103\n C: \"OO\",105,103\n C: \"OO\",1,104\n C: \"OO\",10,105\n");
    for (i, name) in NAMES.iter().enumerate() {
        let j = i + 1;
        let att = j + 1000;
        let z = if *name == "Head" { height } else { 80 };
        let x = match *name {
            "L_Hand" => 45,
            "R_Hand" => -45,
            _ => 0,
        };
        writeln!(src," Model: {j}, \"Model::{name}\", \"LimbNode\" {{\n  Properties70: {{\n   P: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",{x},0,{z}\n  }}\n }}\n NodeAttribute: {att}, \"NodeAttribute::{name}\", \"LimbNode\" {{ TypeFlags: \"Skeleton\" }}").unwrap();
        writeln!(links, " C: \"OO\",{att},{j}\n C: \"OO\",{j},0").unwrap();
    }
    src + &links + "}\n"
}

#[test]
fn synthetic_fbx_roundtrip_preserves_seams_scale_skin_and_wrist_trim() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let fbx = temp.path().join("source.fbx");
    let out = temp.path().join("rig.npz");
    fs::write(&fbx, fixture(110))?;
    let msg = export(&fbx, &out).unwrap_err().to_string();
    assert!(msg.contains("standing"), "{msg}");
    assert!(!out.exists());
    fs::write(&fbx, fixture(165))?;
    assert_eq!(export(&fbx, &out)?, (4, 2));
    assert!(export(&fbx, &out).is_err());
    let rig = Rig::load(&out, &json!({"review_only":true}))?;
    assert_eq!(rig.triangles, [[0, 1, 2], [2, 3, 0]]);
    assert_eq!(&rig.uv[2..4], [[1., 1.], [0.5, 0.5]]);
    assert!(rig.rest[2].distance(V::new(0.1, 0.2, 0.8)) < 1e-6);
    let mut a = Reader::open(&out)?;
    assert_eq!(a.matrix("weights")?[3][slot("L_Forearm")?], 1.);
    assert_eq!(a.matrix("weights")?[3][slot("L_Hand")?], 0.);
    assert_eq!(slot("R_Pinky2")?, slot("R_Hand")?);
    assert_eq!(slot("R_Toe0")?, slot("R_Foot")?);
    assert_eq!(slot("PtCns_eye")?, slot("Head")?);
    assert!(slot("unsupported").is_err());
    Ok(())
}

fn ticks() -> Vec<usize> {
    (72..416).step_by(2).chain(416..449).collect()
}

#[test]
fn visual_ticks_end_at_impact_window() {
    let t = ticks();
    assert_eq!(t.len(), 205);
    assert_eq!(t[171], 414);
    assert_eq!(t[172], 416);
    assert_eq!(t[204], 448);
}

#[test]
#[ignore = "requires DIMPLE_PRIVATE_RIG licensed visual package"]
fn all_poses_seat_shoes_and_clear_the_handle() -> Result<()> {
    let root = std::env::var("DIMPLE_PRIVATE_RIG")?;
    let root = Path::new(&root);
    let shot: Value = serde_json::from_slice(&fs::read(root.join("shot.json"))?)?;
    let swing: Value = serde_json::from_slice(&fs::read(root.join("swing.json"))?)?;
    assert_eq!(shot["scan"], true);
    assert_eq!(swing["ticks"], json!(ticks()));
    assert_eq!(swing["camera"], shot["camera"]);
    let rig = Rig::load(&root.join("rig.npz"), &shot)?;
    let length = number(&shot["length"])?;
    let mut poses = array(&swing["poses"])?.iter().collect::<Vec<_>>();
    for row in array(&shot["frames"])? {
        poses.extend(array(row)?);
    }
    for pose in poses {
        let (center, axes) = frame(pose, length)?;
        let xyz = rig.deform(pose, length)?;
        assert!(xyz.iter().all(|p| p.is_finite()));
        let min = xyz.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        assert!((min + 0.006).abs() <= 0.0005);
        let radius = xyz
            .iter()
            .map(|p| axes * (*p - center))
            .filter(|p| p.z > -0.14 && p.z < 0.10)
            .map(|p| p.x.hypot(p.y))
            .reduce(f64::min)
            .ok_or("missing grip")?;
        assert!(radius > 0.0145);
    }
    Ok(())
}
