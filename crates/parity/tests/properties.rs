// SPDX-License-Identifier: GPL-3.0-or-later
//! Specification-based property tests for `rwildfire-parity`.

use std::error::Error as StdError;

use proptest::prelude::*;
use rwildfire_parity::{compare, Case, Error, Tolerance, Trace, SCHEMA_VERSION};

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 96,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn commit_sha() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![b'0'..=b'9', b'a'..=b'f'], 40)
        .prop_map(|bytes| String::from_utf8(bytes).expect("ascii hex"))
}

fn finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(0.0),
        Just(-0.0),
        Just(1.0),
        Just(-1.0),
        Just(f64::MIN_POSITIVE),
        Just(-f64::MIN_POSITIVE),
        -1.0e12_f64..1.0e12_f64,
        -1.0e-6_f64..1.0e-6_f64,
    ]
}

fn nonnegative_finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![Just(0.0), Just(1.0e-12), Just(1.0e-6), 0.0_f64..1.0e6_f64,]
}

fn valid_trace() -> impl Strategy<Value = Trace> {
    (
        commit_sha(),
        "[a-z0-9_-]{1,16}",
        any::<u64>(),
        proptest::collection::vec(proptest::collection::vec(finite_f64(), 1..=8), 1..=8),
    )
        .prop_map(|(upstream_commit, suite, seed, vectors)| Trace {
            schema_version: SCHEMA_VERSION,
            upstream_commit,
            suite,
            seed,
            cases: vectors
                .into_iter()
                .enumerate()
                .map(|(i, values)| Case {
                    id: format!("case-{i}"),
                    values,
                })
                .collect(),
        })
}

fn matching_pair() -> impl Strategy<Value = (Trace, Trace)> {
    valid_trace().prop_flat_map(|reference| {
        let len_spec: Vec<usize> = reference.cases.iter().map(|c| c.values.len()).collect();
        let ref_clone = reference.clone();
        let candidate_vals: Vec<_> = len_spec
            .into_iter()
            .map(|n| proptest::collection::vec(finite_f64(), n))
            .collect();
        candidate_vals.prop_map(move |all_vals| {
            let mut candidate = ref_clone.clone();
            for (case, values) in candidate.cases.iter_mut().zip(all_vals) {
                case.values = values;
            }
            (ref_clone.clone(), candidate)
        })
    })
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn compare_is_reflexive_and_treats_signed_zero_as_equal_under_exact_tolerance(
        mut trace in valid_trace(),
        abs in nonnegative_finite_f64(),
        rel in nonnegative_finite_f64(),
    ) {
        // Force at least one signed zero in every generated trace under EXACT tolerance.
        trace.cases[0].values[0] = 0.0;
        let mut flipped_zero = trace.clone();
        for case in &mut flipped_zero.cases {
            for value in &mut case.values {
                if *value == 0.0 {
                    *value = if value.is_sign_positive() { -0.0 } else { 0.0 };
                }
            }
        }
        for tol in [Tolerance::EXACT, Tolerance::new(abs, rel).unwrap()] {
            let report = compare(&trace, &flipped_zero, tol).unwrap();
            prop_assert!(report.passed());
            prop_assert_eq!(report.summary.mismatched_cases, 0);
            prop_assert_eq!(report.summary.mismatched_components, 0);
            prop_assert!(report.mismatches.is_empty());
            prop_assert_eq!(report.summary.cases, trace.cases.len());
            let expected_components: usize = trace.cases.iter().map(|c| c.values.len()).sum();
            prop_assert_eq!(report.summary.components, expected_components);
        }
    }

    #[test]
    fn compare_is_symmetric_and_invariant_to_reference_and_candidate_case_order(
        (reference, candidate) in matching_pair(),
        abs in nonnegative_finite_f64(),
        rel in nonnegative_finite_f64(),
        rot_ref in 0usize..16,
        rot_cand in 0usize..16,
    ) {
        let tol = Tolerance::new(abs, rel).unwrap();
        let forward = compare(&reference, &candidate, tol).unwrap();
        let reverse = compare(&candidate, &reference, tol).unwrap();
        prop_assert_eq!(forward.passed(), reverse.passed());
        prop_assert_eq!(forward.summary, reverse.summary);
        prop_assert_eq!(
            forward.mismatches.iter().map(|m| &m.id).collect::<Vec<_>>(),
            reverse.mismatches.iter().map(|m| &m.id).collect::<Vec<_>>()
        );

        let mut perm_ref = reference.clone();
        let mut perm_cand = candidate.clone();
        let len = perm_ref.cases.len();
        perm_ref.cases.rotate_left(rot_ref % len);
        perm_cand.cases.rotate_left(rot_cand % len);
        let perm_report = compare(&perm_ref, &perm_cand, tol).unwrap();
        prop_assert_eq!(forward, perm_report);
    }

    #[test]
    fn tolerance_monotonicity_and_independent_scalar_oracle_hold(
        (reference, candidate) in matching_pair(),
        a1 in nonnegative_finite_f64(),
        da in nonnegative_finite_f64(),
        r1 in nonnegative_finite_f64(),
        dr in nonnegative_finite_f64(),
    ) {
        let tight = Tolerance::new(a1, r1).unwrap();
        let loose = Tolerance::new(a1 + da, r1 + dr).unwrap();
        let tight_report = compare(&reference, &candidate, tight).unwrap();
        let loose_report = compare(&reference, &candidate, loose).unwrap();
        prop_assert!(loose_report.summary.mismatched_components <= tight_report.summary.mismatched_components);
        if tight_report.passed() {
            prop_assert!(loose_report.passed());
        }

        // Independent exact-inequality oracle on finite non-overflowing magnitudes.
        let mut expected_mismatches = 0usize;
        for (rc, cc) in reference.cases.iter().zip(&candidate.cases) {
            for (&e, &a) in rc.values.iter().zip(&cc.values) {
                let diff = (e - a).abs();
                let scale = e.abs().max(a.abs());
                let ok = e == a || diff <= tight.abs || (tight.rel > 0.0 && diff / scale <= tight.rel);
                if !ok {
                    expected_mismatches += 1;
                }
            }
        }
        prop_assert_eq!(tight_report.summary.mismatched_components, expected_mismatches);
        prop_assert_eq!(tight_report.passed(), expected_mismatches == 0);
    }

    #[test]
    fn scalar_tolerance_matches_specification_and_never_overflows_into_pass(
        mag in (f64::MAX / 2.0)..=f64::MAX,
        rel in prop_oneof![Just(0.0), Just(1.9999999999999998), Just(2.0), 0.0_f64..3.0_f64],
    ) {
        let make = |v: f64| Trace {
            schema_version: SCHEMA_VERSION,
            upstream_commit: "a".repeat(40),
            suite: "overflow-spec".to_owned(),
            seed: 7,
            cases: vec![Case {
                id: "c".to_owned(),
                values: vec![v],
            }],
        };
        let reference = make(mag);
        let candidate = make(-mag);
        let tol = Tolerance::new(f64::MAX / 4.0, rel).unwrap();
        let report = compare(&reference, &candidate, tol).unwrap();
        prop_assert_eq!(report.passed(), rel >= 2.0);
    }

    #[test]
    fn json_roundtrip_preserves_exact_trace_structure(trace in valid_trace()) {
        let encoded = serde_json::to_string(&trace).unwrap();
        let decoded = Trace::from_json_str(&encoded).unwrap();
        prop_assert_eq!(decoded, trace);
    }
}

#[test]
fn error_source_exposes_underlying_io_and_json_causes() {
    let json_err = Trace::from_json_str("{not json").unwrap_err();
    assert!(matches!(json_err, Error::MalformedJson(_)));
    assert!(json_err.source().is_some());

    let missing_dir = std::env::temp_dir().join(format!(
        "rwildfire-parity-missing-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let io_err = Trace::from_path(missing_dir.join("trace.json")).unwrap_err();
    assert!(matches!(io_err, Error::Read { .. }));
    assert!(io_err.source().is_some());

    let tol_err = Tolerance::new(-1.0, 0.0).unwrap_err();
    assert!(tol_err.source().is_none());
}
