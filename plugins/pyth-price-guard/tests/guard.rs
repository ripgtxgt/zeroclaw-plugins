use std::collections::HashMap;

use pyth_price_guard::guard::{
    evaluate_response, normalize_feed_id, request_url, ExecuteArgs, GuardConfig, Verdict,
    DEFAULT_HERMES_URL, DEFAULT_MAX_AGE_SECONDS, DEFAULT_MAX_CONFIDENCE_BPS,
};
use serde_json::json;

const FEED_ID: &str = "e62df6c8b4a85fe1a67db44dc12de5db330f7ac66b72dc658afedf0f4a415b43";

fn section(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn response(id: &str, price: &str, confidence: &str, ema_price: &str, publish_time: i64) -> String {
    json!({
        "binary": {"encoding": "hex", "data": ["ignored-by-t0-preflight"]},
        "parsed": [{
            "id": id,
            "price": {
                "price": price,
                "conf": confidence,
                "expo": -8,
                "publish_time": publish_time
            },
            "ema_price": {
                "price": ema_price,
                "conf": confidence,
                "expo": -8,
                "publish_time": publish_time
            },
            "metadata": {"slot": 42, "proof_available_time": publish_time + 1}
        }]
    })
    .to_string()
}

#[test]
fn default_config_is_safe_and_builds_a_single_feed_url() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    assert_eq!(config.hermes_url, DEFAULT_HERMES_URL);
    assert_eq!(config.max_age_seconds, DEFAULT_MAX_AGE_SECONDS);
    assert_eq!(config.max_confidence_bps, DEFAULT_MAX_CONFIDENCE_BPS);
    assert!(config.pyth_api_key.is_none());
    assert_eq!(
        request_url(FEED_ID, &config),
        format!("{DEFAULT_HERMES_URL}/v2/updates/price/latest?ids%5B%5D=0x{FEED_ID}&parsed=true")
    );
}

#[test]
fn feed_id_is_normalized_and_injection_is_rejected() {
    assert_eq!(
        normalize_feed_id(&format!("0x{}", FEED_ID.to_ascii_uppercase())).unwrap(),
        FEED_ID
    );
    assert!(normalize_feed_id("abc&ids[]=attacker").is_err());
    assert!(normalize_feed_id(&"f".repeat(63)).is_err());
}

#[test]
fn malformed_or_unsafe_operator_config_fails_closed() {
    assert!(GuardConfig::from_section(&section(&[("max_age_seconds", "forever")])).is_err());
    assert!(GuardConfig::from_section(&section(&[("max_confidence_bps", "10001")])).is_err());
    assert!(GuardConfig::from_section(&section(&[("hermes_url", "http://example.test")])).is_err());
    assert!(GuardConfig::from_section(&section(&[(
        "hermes_url",
        "https://user:secret@example.test/hermes"
    )]))
    .is_err());
    assert!(GuardConfig::from_section(&section(&[(
        "hermes_url",
        "https://example.test/hermes path"
    )]))
    .is_err());
    assert!(GuardConfig::from_section(&section(&[("pyth_api_key", "ok\r\nInjected: x")])).is_err());
    assert!(GuardConfig::from_section(&section(&[("pyth_api_key", "contains space")])).is_err());
}

#[test]
fn prompt_cannot_override_operator_thresholds() {
    let malicious = json!({
        "feed_id": FEED_ID,
        "max_age_seconds": 999999,
        "max_confidence_bps": 10000
    });
    assert!(serde_json::from_value::<ExecuteArgs>(malicious).is_err());
}

#[test]
fn fresh_tight_price_is_green_and_compact() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let body = response(FEED_ID, "15000000000", "1000000", "14990000000", 1_000);
    let report = evaluate_response(&body, FEED_ID, Some("SOL/USD".into()), &config, 1_005).unwrap();
    assert_eq!(report.verdict, Verdict::Green);
    assert_eq!(report.price, "150.00000000");
    assert_eq!(report.confidence_bps, 1);
    assert_eq!(report.age_seconds, 5);
    let encoded = serde_json::to_string(&report).unwrap();
    assert!(
        encoded.len() < 1_200,
        "output must not flood the model context"
    );
}

#[test]
fn stale_price_is_red() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let report = evaluate_response(
        &response(FEED_ID, "15000000000", "1000000", "14990000000", 900),
        FEED_ID,
        None,
        &config,
        1_000,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Red);
    assert!(report.checks.iter().any(|check| check.contains("exceeds")));
}

#[test]
fn wide_confidence_and_large_ema_gap_are_red() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let report = evaluate_response(
        &response(FEED_ID, "100000000", "2000000", "90000000", 998),
        FEED_ID,
        None,
        &config,
        1_000,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Red);
    assert!(report.confidence_bps > config.max_confidence_bps);
    assert!(report.ema_divergence_bps > config.max_ema_divergence_bps);
}

#[test]
fn values_near_limits_are_amber() {
    let config = GuardConfig::from_section(&section(&[
        ("max_age_seconds", "10"),
        ("max_confidence_bps", "100"),
        ("max_ema_divergence_bps", "250"),
    ]))
    .unwrap();
    let report = evaluate_response(
        &response(FEED_ID, "100000000", "800000", "99000000", 993),
        FEED_ID,
        None,
        &config,
        1_000,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Amber);
}

#[test]
fn future_timestamp_outside_skew_is_red() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let report = evaluate_response(
        &response(FEED_ID, "100000000", "1000", "100000000", 1_010),
        FEED_ID,
        None,
        &config,
        1_000,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Red);
}

#[test]
fn mismatched_or_multiple_feeds_fail_closed() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let other = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
    assert!(evaluate_response(
        &response(other, "100", "1", "100", 1_000),
        FEED_ID,
        None,
        &config,
        1_000
    )
    .is_err());

    let two = json!({
        "parsed": [
            {"id": FEED_ID, "price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 1_000}, "ema_price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 1_000}},
            {"id": other, "price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 1_000}, "ema_price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 1_000}}
        ]
    })
    .to_string();
    assert!(evaluate_response(&two, FEED_ID, None, &config, 1_000).is_err());
}

#[test]
fn mismatched_spot_and_ema_publish_times_fail_closed() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let body = json!({
        "parsed": [{
            "id": FEED_ID,
            "price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 1_000},
            "ema_price": {"price": "100", "conf": "1", "expo": -8, "publish_time": 999}
        }]
    })
    .to_string();
    assert!(evaluate_response(&body, FEED_ID, None, &config, 1_000).is_err());
}

#[test]
fn non_positive_price_fails_closed() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let report = evaluate_response(
        &response(FEED_ID, "0", "1", "1", 1_000),
        FEED_ID,
        None,
        &config,
        1_000,
    )
    .unwrap();
    assert_eq!(report.verdict, Verdict::Red);
}

#[test]
fn confidence_outside_pyth_u64_range_fails_closed() {
    let config = GuardConfig::from_section(&HashMap::new()).unwrap();
    let body = response(
        FEED_ID,
        "100000000",
        "340282366920938463463374607431768211455",
        "100000000",
        1_000,
    );
    assert!(evaluate_response(&body, FEED_ID, None, &config, 1_000).is_err());
}
