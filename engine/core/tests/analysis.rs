use rallycut_core::{
    plan,
    serves::{self, Scale},
    session::{Geometry, Session},
    tracking::Track,
    validity::Validity,
};
use serde_json::json;

#[test]
fn out_requires_evidence_and_own_half_bounce_restarts() {
    let mut s = Validity::default();
    s.bind(Some([0.2, 0.4, 0.8, 0.5]), &[], "side-color-rim", None);
    for (i, x) in [0.28, 0.36, 0.44, 0.52, 0.60, 0.68, 0.77, 0.81, 0.85]
        .into_iter()
        .enumerate()
    {
        s.observe(i as f64 * 0.05, &[[x, 0.25, 0.95]]);
    }
    assert!(s.events.is_empty());
    s.observe(0.7, &[]);
    assert_eq!(s.events[0]["reason"], "out_without_table_bounce");
    for (t, x, y) in [
        (1.5, 0.23, 0.34),
        (1.55, 0.27, 0.38),
        (1.6, 0.32, 0.44),
        (1.65, 0.37, 0.39),
    ] {
        s.observe(t, &[[x, y, 0.95]]);
    }
    assert_eq!(s.events[1]["reason"], "serve_own_half_bounce");
    assert!(s.dead[0].end >= 1.5);
}
#[test]
fn shot_change_resets_and_protects() {
    let mut s = Session::default();
    for shot in 0..2 {
        let g = Geometry {
            shot,
            start: shot as f64,
            ..Geometry::default()
        };
        for i in 0..19 {
            let t = g.start + i as f64 * 0.04;
            s.observe(t, &g, &[[0.1 + i as f64 * 0.025, 0.5, 0.98]])
                .unwrap();
        }
    }
    let v = s.finish(2., vec![1.], vec![0.3, 1.4], 2.).unwrap();
    let rows = v["rallies"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["start_reason"], "camera_cut");
    assert_eq!(rows[0]["audio_hits"], 1);
    assert_eq!(rows[1]["audio_hits"], 1);
    assert_eq!(v["rally_events"], json!([]));
}
#[test]
fn lone_flight_needs_toss_or_return() {
    let mut tracks = vec![Track {
        id: 1,
        points: (0..=15)
            .map(|i| [3. + i as f64 / 30., 768. - 32. * i as f64, 270., 1.])
            .collect(),
    }];
    let scale = Scale {
        speed: 0.935,
        span: 0.526,
    };
    assert!(serves::episodes(&tracks, 0., 20., scale).is_empty());
    tracks.push(Track {
        id: 2,
        points: (0..=15)
            .map(|i| {
                [
                    2.4 + i as f64 / 30.,
                    768.,
                    270. - (i as f64 - 7.).abs() * 18.,
                    1.,
                ]
            })
            .collect(),
    });
    let found = serves::episodes(&tracks, 0., 20., scale);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].reason, "stroke_gap");
}
#[test]
fn overlap_policy_and_padding() {
    for (mode, want) in [("human", 2), ("machine", 1), ("sequential", 1)] {
        let request:plan::Request=serde_json::from_value(json!({"duration":15,"pre_roll":1,"post_roll":1,"overlap":mode,"rallies":[{"id":"machine-1","start":1,"end":4,"selected":true},{"id":"manual-1","start":3,"end":6,"selected":true}]})).unwrap();
        let out = request.build().unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].labels.len(), 1);
        assert_eq!(out[0].labels[0].number, want);
    }
}
