//! Pure Pyth price-guard core.
//!
//! This module has no WASM or HTTP dependency. The component shim fetches one
//! Hermes response, then this core validates its identity and evaluates the
//! operator-owned safety policy. Host tests exercise this exact path.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub const DEFAULT_HERMES_URL: &str = "https://hermes.pyth.network";
pub const DEFAULT_MAX_AGE_SECONDS: u64 = 30;
pub const DEFAULT_MAX_CONFIDENCE_BPS: u64 = 100;
pub const DEFAULT_MAX_EMA_DIVERGENCE_BPS: u64 = 250;
pub const DEFAULT_MAX_FUTURE_SKEW_SECONDS: u64 = 5;
pub const MAX_RESPONSE_BYTES: usize = 128 * 1024;
const WARN_NUMERATOR: u64 = 7;
const WARN_DENOMINATOR: u64 = 10;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecuteArgs {
    pub feed_id: String,
    #[serde(default)]
    pub asset: Option<String>,
    #[serde(rename = "__config", default)]
    pub config: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardConfig {
    pub hermes_url: String,
    pub pyth_api_key: Option<String>,
    pub max_age_seconds: u64,
    pub max_confidence_bps: u64,
    pub max_ema_divergence_bps: u64,
    pub max_future_skew_seconds: u64,
}

impl GuardConfig {
    pub fn from_section(section: &HashMap<String, String>) -> Result<Self, String> {
        let hermes_url = section
            .get("hermes_url")
            .map(|value| value.trim().trim_end_matches('/'))
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_HERMES_URL)
            .to_string();
        let authority = hermes_url
            .strip_prefix("https://")
            .and_then(|remainder| remainder.split('/').next());
        if authority.is_none_or(|value| value.is_empty() || value.contains('@'))
            || hermes_url.contains(['?', '#', '\\'])
            || hermes_url.chars().any(char::is_whitespace)
            || hermes_url.chars().any(char::is_control)
        {
            return Err(
                "hermes_url must be an HTTPS base URL without credentials, whitespace, a query, or a fragment"
                    .into(),
            );
        }

        let pyth_api_key = section
            .get("pyth_api_key")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if pyth_api_key
            .as_deref()
            .is_some_and(|key| key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()))
        {
            return Err(
                "pyth_api_key must contain only visible ASCII and be at most 4096 bytes".into(),
            );
        }

        Ok(Self {
            hermes_url,
            pyth_api_key,
            max_age_seconds: bounded_u64(
                section,
                "max_age_seconds",
                DEFAULT_MAX_AGE_SECONDS,
                1,
                86_400,
            )?,
            max_confidence_bps: bounded_u64(
                section,
                "max_confidence_bps",
                DEFAULT_MAX_CONFIDENCE_BPS,
                1,
                10_000,
            )?,
            max_ema_divergence_bps: bounded_u64(
                section,
                "max_ema_divergence_bps",
                DEFAULT_MAX_EMA_DIVERGENCE_BPS,
                1,
                10_000,
            )?,
            max_future_skew_seconds: bounded_u64(
                section,
                "max_future_skew_seconds",
                DEFAULT_MAX_FUTURE_SKEW_SECONDS,
                0,
                300,
            )?,
        })
    }
}

fn bounded_u64(
    section: &HashMap<String, String>,
    key: &str,
    default: u64,
    min: u64,
    max: u64,
) -> Result<u64, String> {
    let Some(raw) = section.get(key).map(|value| value.trim()) else {
        return Ok(default);
    };
    if raw.is_empty() {
        return Ok(default);
    }
    let value = raw
        .parse::<u64>()
        .map_err(|_| format!("{key} must be an integer in {min}..={max}"))?;
    if !(min..=max).contains(&value) {
        return Err(format!("{key} must be in {min}..={max}"));
    }
    Ok(value)
}

pub fn normalize_feed_id(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    let value = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("feed_id must be exactly 32 bytes encoded as 64 hexadecimal characters".into());
    }
    Ok(value.to_ascii_lowercase())
}

pub fn validate_asset(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(asset) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if asset.chars().count() > 64 || asset.chars().any(char::is_control) {
        return Err("asset must be at most 64 characters and contain no control characters".into());
    }
    Ok(Some(asset.to_string()))
}

pub fn request_url(feed_id: &str, config: &GuardConfig) -> String {
    format!(
        "{}/v2/updates/price/latest?ids%5B%5D=0x{}&parsed=true",
        config.hermes_url, feed_id
    )
}

#[derive(Debug, Deserialize)]
struct HermesResponse {
    parsed: Vec<HermesFeed>,
}

#[derive(Debug, Deserialize)]
struct HermesFeed {
    id: String,
    price: PricePoint,
    ema_price: PricePoint,
}

#[derive(Debug, Deserialize)]
struct PricePoint {
    price: String,
    conf: String,
    expo: i32,
    publish_time: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Green,
    Amber,
    Red,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Green => "GREEN",
            Self::Amber => "AMBER",
            Self::Red => "RED",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct GuardReport {
    pub verdict: Verdict,
    pub feed_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    pub price: String,
    pub ema_price: String,
    pub confidence: String,
    pub confidence_bps: u64,
    pub ema_divergence_bps: u64,
    pub publish_time: i64,
    pub age_seconds: u64,
    pub checks: Vec<String>,
    pub safety_note: &'static str,
}

pub fn evaluate_response(
    body: &str,
    requested_feed_id: &str,
    asset: Option<String>,
    config: &GuardConfig,
    now_unix: i64,
) -> Result<GuardReport, String> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(format!(
            "Hermes response exceeded the {MAX_RESPONSE_BYTES}-byte safety limit"
        ));
    }
    let response: HermesResponse =
        serde_json::from_str(body).map_err(|error| format!("invalid Hermes JSON: {error}"))?;
    if response.parsed.len() != 1 {
        return Err(format!(
            "expected exactly one parsed price feed, got {}",
            response.parsed.len()
        ));
    }
    let feed = &response.parsed[0];
    let returned_id = normalize_feed_id(&feed.id)?;
    if returned_id != requested_feed_id {
        return Err("Hermes returned a different feed id than requested".into());
    }
    if feed.price.expo != feed.ema_price.expo {
        return Err("spot and EMA exponents differ".into());
    }
    if feed.price.publish_time != feed.ema_price.publish_time {
        return Err("spot and EMA publish times differ".into());
    }
    if !(-18..=18).contains(&feed.price.expo) {
        return Err("price exponent is outside the supported -18..=18 range".into());
    }

    let spot = parse_i128("price", &feed.price.price)?;
    // Pyth defines `conf` as a u64. Keeping that boundary here also prevents a
    // syntactically valid, attacker-sized u128 from wrapping when formatted as
    // a signed decimal below.
    let confidence = parse_u64("confidence", &feed.price.conf)?;
    let ema = parse_i128("ema_price", &feed.ema_price.price)?;
    let spot_abs = spot.unsigned_abs();

    let confidence_bps = if spot_abs == 0 {
        u64::MAX
    } else {
        ratio_bps(confidence as u128, spot_abs)
    };
    let ema_divergence_bps = if spot_abs == 0 {
        u64::MAX
    } else {
        ratio_bps(spot.abs_diff(ema), spot_abs)
    };

    let future_seconds = feed.price.publish_time.saturating_sub(now_unix);
    let age_seconds = now_unix.saturating_sub(feed.price.publish_time).max(0) as u64;
    let mut severity = Severity::Green;
    let mut checks = Vec::with_capacity(4);

    if spot <= 0 {
        escalate(&mut severity, Severity::Red);
        checks.push("price is non-positive; fail closed".to_string());
    } else {
        checks.push("price is positive".to_string());
    }

    if future_seconds > config.max_future_skew_seconds as i64 {
        escalate(&mut severity, Severity::Red);
        checks.push(format!(
            "publish time is {future_seconds}s in the future (limit {}s)",
            config.max_future_skew_seconds
        ));
    } else if future_seconds > 0 {
        escalate(&mut severity, Severity::Amber);
        checks.push(format!(
            "publish time is {future_seconds}s ahead but within the configured skew"
        ));
    } else {
        apply_upper_bound(
            &mut severity,
            &mut checks,
            "age",
            age_seconds,
            config.max_age_seconds,
            "s",
        );
    }

    apply_upper_bound(
        &mut severity,
        &mut checks,
        "confidence width",
        confidence_bps,
        config.max_confidence_bps,
        " bps",
    );
    apply_upper_bound(
        &mut severity,
        &mut checks,
        "spot/EMA divergence",
        ema_divergence_bps,
        config.max_ema_divergence_bps,
        " bps",
    );

    Ok(GuardReport {
        verdict: severity.into(),
        feed_id: requested_feed_id.to_string(),
        asset,
        price: decimal_string(spot, feed.price.expo),
        ema_price: decimal_string(ema, feed.ema_price.expo),
        confidence: decimal_string(i128::from(confidence), feed.price.expo),
        confidence_bps,
        ema_divergence_bps,
        publish_time: feed.price.publish_time,
        age_seconds,
        checks,
        safety_note: "T0 preflight only; parsed Hermes data is not a cryptographic proof and this tool never signs or submits transactions",
    })
}

fn parse_i128(name: &str, raw: &str) -> Result<i128, String> {
    raw.parse::<i128>()
        .map_err(|_| format!("{name} is not a valid signed integer"))
}

fn parse_u64(name: &str, raw: &str) -> Result<u64, String> {
    raw.parse::<u64>()
        .map_err(|_| format!("{name} is not a valid non-negative integer"))
}

fn ratio_bps(numerator: u128, denominator: u128) -> u64 {
    let scaled = numerator.saturating_mul(10_000);
    let rounded_up = scaled
        .saturating_add(denominator.saturating_sub(1))
        .checked_div(denominator)
        .unwrap_or(u128::MAX);
    rounded_up.min(u64::MAX as u128) as u64
}

fn warning_threshold(limit: u64) -> u64 {
    limit
        .saturating_mul(WARN_NUMERATOR)
        .saturating_add(WARN_DENOMINATOR - 1)
        / WARN_DENOMINATOR
}

fn apply_upper_bound(
    severity: &mut Severity,
    checks: &mut Vec<String>,
    label: &str,
    value: u64,
    limit: u64,
    suffix: &str,
) {
    if value > limit {
        escalate(severity, Severity::Red);
        checks.push(format!(
            "{label} {value}{suffix} exceeds limit {limit}{suffix}"
        ));
    } else if value >= warning_threshold(limit) {
        escalate(severity, Severity::Amber);
        checks.push(format!(
            "{label} {value}{suffix} is near limit {limit}{suffix}"
        ));
    } else {
        checks.push(format!(
            "{label} {value}{suffix} is within limit {limit}{suffix}"
        ));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Green,
    Amber,
    Red,
}

fn escalate(current: &mut Severity, candidate: Severity) {
    *current = (*current).max(candidate);
}

impl From<Severity> for Verdict {
    fn from(value: Severity) -> Self {
        match value {
            Severity::Green => Self::Green,
            Severity::Amber => Self::Amber,
            Severity::Red => Self::Red,
        }
    }
}

fn decimal_string(raw: i128, exponent: i32) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let digits = raw.unsigned_abs().to_string();
    if exponent >= 0 {
        return format!("{sign}{digits}{}", "0".repeat(exponent as usize));
    }

    let scale = exponent.unsigned_abs() as usize;
    if digits.len() > scale {
        let split = digits.len() - scale;
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    } else {
        format!("{sign}0.{}{}", "0".repeat(scale - digits.len()), digits)
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn decimal_formatting_is_exact() {
        assert_eq!(decimal_string(61_409_935, -4), "6140.9935");
        assert_eq!(decimal_string(5, -3), "0.005");
        assert_eq!(decimal_string(-12, 2), "-1200");
    }

    #[test]
    fn basis_points_round_up() {
        assert_eq!(ratio_bps(1, 3), 3334);
        assert_eq!(ratio_bps(0, 3), 0);
    }
}
