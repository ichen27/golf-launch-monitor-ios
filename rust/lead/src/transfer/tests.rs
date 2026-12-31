use super::*;
use launch::INITIAL;

const SHOTS: [Shot; 4] = [
    [100., 20., 0., 4100., 12.],
    [110., 15., 0., 3600., -8.],
    [70., 32., 0., 7900., 4.],
    [125., 14., 0., 2500., -7.],
];

fn baseline(shot: Shot) -> [f64; 5] {
    launch::simulate(shot, Air::Regulation(INITIAL), 0.015, 0., None)
        .unwrap()
        .landing
}

fn fixture() -> (FlightTransfer, [Target; 4]) {
    let y = SHOTS.map(|shot| {
        let [carry, side, peak, hang, angle] = baseline(shot);
        [
            carry + 2.,
            side,
            peak,
            hang,
            angle,
            carry + 11.,
            side + shot[4].signum(),
            side,
        ]
    });
    let mut model = FlightTransfer::new(INITIAL).unwrap();
    model.fit(&SHOTS, &y).unwrap();
    (model, y)
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} versus {b}");
}

#[test]
fn fit_learns_carry_and_roll_independently_of_curve_label() {
    let (mut model, mut labels) = fixture();
    let pred = model.predict(&SHOTS).unwrap();
    for (row, y) in pred.iter().zip(&mut labels) {
        assert!(row[5] >= row[0] && row[6].abs() <= row[5]);
        for (value, target) in row.iter().zip(y.iter()) {
            assert!((value - target).abs() < 0.5);
        }
        y[7] += 40.;
    }
    model.fit(&SHOTS, &labels).unwrap();
    assert_eq!(pred, model.predict(&SHOTS).unwrap());
}

#[test]
fn reflection_and_straight_launch() {
    let (model, _) = fixture();
    let mirrored = model
        .predict(&[[98., 22., 5., 4300., 10.], [98., 22., -5., 4300., -10.]])
        .unwrap();
    for (j, sign) in [1., -1., 1., 1., 1., 1., -1., -1.].into_iter().enumerate() {
        near(mirrored[0][j] * sign, mirrored[1][j]);
    }
    for (rpm, tilt) in [(4300., 0.), (0., 20.), (4300., 180.), (4300., -180.)] {
        let straight = model.predict(&[[98., 22., 5., rpm, tilt]]).unwrap()[0];
        assert_eq!(straight[7], 0.);
        for (length, side) in [(0, 1), (5, 6)] {
            near(straight[side], straight[length] * 5_f64.to_radians().sin());
        }
    }
}

#[test]
fn heading_changes_projection_only() {
    let (model, _) = fixture();
    let mut rotated = SHOTS[0];
    rotated[2] = 12.;
    let pred = model.predict(&[SHOTS[0], rotated]).unwrap();
    let (a, b) = (pred[0], pred[1]);
    for i in [0, 2, 3, 4, 5, 7] {
        near(a[i], b[i]);
    }
    let (s, c) = 12_f64.to_radians().sin_cos();
    for (length, side) in [(0, 1), (5, 6)] {
        near(
            b[side],
            (a[length].powi(2) - a[side].powi(2)).sqrt() * s + a[side] * c,
        );
    }
}

#[test]
fn both_kernels_match_two_shot_closed_form_on_unused_launch() {
    let shots = [SHOTS[0], SHOTS[2], [90., 25., 0., 5200., 7.]];
    let flights = shots.map(baseline);
    let mut labels = [[0.; 8]; 2];
    for i in 0..2 {
        let [carry, side, peak, hang, angle] = flights[i];
        let target = carry + [1.5, -2.][i];
        labels[i] = [
            target,
            side,
            peak,
            hang,
            angle,
            target + [11., 4.][i],
            side,
            side,
        ];
    }
    let mut model = FlightTransfer::new(INITIAL).unwrap();
    model.fit(&shots[..2], &labels).unwrap();
    let got = model.predict(&shots[2..]).unwrap()[0];
    // Invert the regularized two-by-two Gram matrix explicitly.
    let kernel_prediction = |gamma: f64, a: f64, b: f64| {
        let k = |i: usize, j: usize| {
            let x = shots[i];
            let y = shots[j];
            let distance = ((x[0] - y[0]) / 60.).powi(2)
                + ((x[1] - y[1]) / 27.).powi(2)
                + ((x[3] - y[3]) / 4000.).powi(2)
                + (x[4].to_radians().cos() - y[4].to_radians().cos()).powi(2)
                + ((flights[i][4] - flights[j][4]) / 45.).powi(2);
            (-gamma * distance).exp()
        };
        let off = k(0, 1);
        (k(2, 0) * (1.02 * a - off * b) + k(2, 1) * (1.02 * b - off * a))
            / (1.02 * 1.02 - off * off)
    };
    near(
        got[0] - flights[2][0],
        kernel_prediction(
            1.,
            1.5 * (90_f64 / 100.).powi(2),
            -2. * (90_f64 / 70.).powi(2),
        ),
    );
    near(got[5] - got[0], kernel_prediction(0.35, 11., 4.));
}

#[test]
fn rejects_invalid_rows_without_replacing_previous_fit() {
    assert!(FlightTransfer::new([f64::NAN; 5]).is_err());
    assert!(FlightTransfer::new([0.; 5]).is_err());
    let (mut model, labels) = fixture();
    assert!(FlightTransfer::new(INITIAL)
        .unwrap()
        .predict(&SHOTS)
        .is_err());
    let saved = model.predict(&SHOTS).unwrap();
    assert!(model.fit(&[], &[]).is_err());
    assert!(model.fit(&SHOTS, &labels[1..]).is_err());
    for (index, bad) in [
        (1, 500.),
        (2, -1.),
        (3, 0.),
        (4, 91.),
        (6, 500.),
        (7, f64::NAN),
    ] {
        let mut invalid = labels;
        invalid[0][index] = bad;
        assert!(model.fit(&SHOTS, &invalid).is_err());
    }
    assert!(model.predict(&[]).is_err());
    for shot in [
        [90., 10., 95., 500., 10.],
        [90., 10., 0., -1., 10.],
        [f64::INFINITY; 5],
    ] {
        assert!(model.predict(&[shot]).is_err());
        assert!(model.fit(&[shot], &labels[..1]).is_err());
    }
    assert_eq!(model.predict(&SHOTS).unwrap(), saved);
}
