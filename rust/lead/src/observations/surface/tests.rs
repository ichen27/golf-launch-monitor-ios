use super::*;

#[test]
fn first_crossings_cover_the_rim_shell_and_shaft() {
    for id in ["pro241", "tsi3", "stealth_plus"] {
        let club = Club::new(id).unwrap();
        let normal = club.face_axes().x_axis;
        let up = DMat3::from_rotation_y(-normal.z.asin()) * club.face_axes().transpose();
        for c in club.cases() {
            let mut a = c.start_local_m;
            let mut b = c.end_local_m;
            assert!(club.nearest(a).unwrap().separation_m > 0.035);
            assert!(club.nearest(b).unwrap().separation_m < 0.);
            for _ in 0..26 {
                let m = (a + b) / 2.;
                if club.nearest(m).unwrap().separation_m > 0. {
                    a = m
                } else {
                    b = m
                }
            }
            let hit = club.nearest(b).unwrap();
            let h = -(up * hit.normal_local).z;
            assert_eq!(hit.surface, c.expected, "{id} {}", c.name);
            assert!(hit.separation_m.abs() < 1e-9);
            assert!(b.abs_diff_eq(hit.point_local_m + hit.normal_local * RADIUS_M, 1e-9));
            assert!((hit.normal_local.length() - 1.).abs() < 1e-10);
            match c.name {
                "face_center" => assert!(hit.point_local_m.abs_diff_eq(club.face_center(), 1e-9)),
                "heel" => assert!((hit.toe_mm + 23.).abs() < 1e-6),
                "toe" => assert!((hit.toe_mm - 23.).abs() < 1e-6),
                "thin" => assert!(h.abs() < 0.45),
                "top" => assert!(h > 0.45),
                "sky" | "crown" => assert!(club.driver && h < -0.45),
                "shaft" => assert!((hit.along_shaft_mm.unwrap() - 250.).abs() < 0.3),
                "hosel" => assert!((hit.along_shaft_mm.unwrap() - 26.).abs() < 1.),
                _ => assert!(hit.along_shaft_mm.is_none()),
            }
        }
    }
}

#[test]
fn invalid_geometry_is_not_a_contact() {
    assert!(Club::new("unmodeled").is_err());
    let club = Club::new("tsi3").unwrap();
    assert!(club.nearest(V::NAN).is_err());
    let gap = club
        .nearest(club.face_center() + club.face_axes().x_axis * 0.200)
        .unwrap();
    assert_eq!(gap.surface, "face");
    assert!((gap.separation_m - (0.200 - RADIUS_M)).abs() < 1e-9);
}

#[test]
fn triangle_nearest_point_covers_both_sides_edges_and_vertices() {
    let t = Triangle {
        a: V::ZERO,
        b: V::X,
        c: V::Y,
        normal: V::Z,
        part: "face",
    };
    for (p, q) in [
        (V::new(0.25, 0.25, -1.), V::new(0.25, 0.25, 0.)),
        (V::new(0.8, 0.8, 2.), V::new(0.5, 0.5, 0.)),
        (V::new(2., -2., 0.), V::X),
        (V::new(-1., -1., 1.), V::ZERO),
    ] {
        assert!(t.closest(p).abs_diff_eq(q, 1e-10));
    }
}

#[test]
fn bounding_boxes_preserve_nearest_distance_even_beyond_the_head() {
    for id in ["pro241", "stealth_plus"] {
        let club = Club::new(id).unwrap();
        for c in club.cases() {
            // Offset the controlled rays so the closest point may lie on a
            // completely different triangle, including the shaft or hosel.
            let p = c.start_local_m + V::new(-0.025, 0.013, 0.028);
            let direct = club
                .batches
                .iter()
                .flat_map(|batch| &batch.triangles)
                .map(|tri| tri.closest(p).distance(p))
                .fold(f64::INFINITY, f64::min);
            let hit = club.nearest(p).unwrap();
            assert!((hit.separation_m + RADIUS_M - direct).abs() < 1e-10);
        }
        let handle = club.nearest(V::X * 0.1).unwrap();
        assert_eq!(handle.surface, "grip");
        assert!(handle.along_shaft_mm.unwrap() > 800.);
    }
}
