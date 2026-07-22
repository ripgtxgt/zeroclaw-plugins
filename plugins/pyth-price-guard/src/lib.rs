//! `pyth-price-guard`: a T0 ZeroClaw tool plugin.
//!
//! It fetches one Pyth Hermes price update and fails closed on stale data,
//! excessive confidence width, excessive spot/EMA divergence, or a suspicious
//! future timestamp. Safety thresholds live only in the operator-owned config
//! section; tool arguments cannot loosen them.

pub mod guard;

#[cfg(target_family = "wasm")]
mod component {
    wit_bindgen::generate!({
        path: "../../wit/v0",
        world: "tool-plugin",
        features: ["plugins-wit-v0"],
    });

    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::guard::{
        evaluate_response, normalize_feed_id, request_url, validate_asset, ExecuteArgs,
        GuardConfig, GuardReport, MAX_RESPONSE_BYTES,
    };
    use exports::zeroclaw::plugin::plugin_info::Guest as PluginInfo;
    use exports::zeroclaw::plugin::tool::{Guest as Tool, ToolResult};
    use zeroclaw::plugin::logging::{
        log_record, LogLevel, PluginAction, PluginEvent, PluginOutcome,
    };

    const PLUGIN_NAME: &str = "pyth-price-guard";
    const PLUGIN_VERSION: &str = env!("CARGO_PKG_VERSION");
    const TOOL_NAME: &str = "pyth_price_guard";

    struct PythPriceGuard;

    impl PluginInfo for PythPriceGuard {
        fn plugin_name() -> String {
            PLUGIN_NAME.to_string()
        }

        fn plugin_version() -> String {
            PLUGIN_VERSION.to_string()
        }
    }

    impl Tool for PythPriceGuard {
        fn name() -> String {
            TOOL_NAME.to_string()
        }

        fn description() -> String {
            "Read-only Pyth price safety preflight. Returns GREEN, AMBER, or RED after checking freshness, confidence width, spot/EMA divergence, and future timestamps. Operator-owned thresholds cannot be changed by tool arguments. Call this before any price-sensitive action; RED means stop. This tool never signs or submits transactions."
                .to_string()
        }

        fn parameters_schema() -> String {
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "feed_id": {
                        "type": "string",
                        "pattern": "^(0x)?[0-9a-fA-F]{64}$",
                        "description": "Pyth price feed id as 32-byte hex, with or without 0x."
                    },
                    "asset": {
                        "type": "string",
                        "maxLength": 64,
                        "description": "Optional human-readable label such as SOL/USD."
                    }
                },
                "required": ["feed_id"]
            })
            .to_string()
        }

        fn execute(args: String) -> Result<ToolResult, String> {
            match execute_inner(&args) {
                Ok(report) => {
                    let output = serde_json::to_string(&report)
                        .map_err(|error| format!("failed to encode guard report: {error}"))?;
                    emit_success(&report);
                    Ok(ToolResult {
                        success: true,
                        output,
                        error: None,
                    })
                }
                Err(error) => {
                    emit_failure(&error);
                    Ok(ToolResult {
                        success: false,
                        output: String::new(),
                        error: Some(error),
                    })
                }
            }
        }
    }

    fn execute_inner(args: &str) -> Result<GuardReport, String> {
        let parsed: ExecuteArgs =
            serde_json::from_str(args).map_err(|error| format!("invalid arguments: {error}"))?;
        let config = GuardConfig::from_section(&parsed.config)?;
        let feed_id = normalize_feed_id(&parsed.feed_id)?;
        let asset = validate_asset(parsed.asset.as_deref())?;
        let url = request_url(&feed_id, &config);
        let body = fetch_hermes(&url, config.pyth_api_key.as_deref())?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "system clock is before Unix epoch".to_string())?
            .as_secs()
            .min(i64::MAX as u64) as i64;
        evaluate_response(&body, &feed_id, asset, &config, now)
    }

    fn fetch_hermes(url: &str, api_key: Option<&str>) -> Result<String, String> {
        let mut request = waki::Client::new()
            .get(url)
            .header("Accept", "application/json")
            .header("User-Agent", "ZeroClaw/pyth-price-guard");
        if let Some(key) = api_key {
            request = request.header("Authorization", format!("Bearer {key}"));
        }
        let response = request
            .send()
            .map_err(|error| format!("Pyth Hermes request failed: {error}"))?;
        let status = response.status_code();
        if status == 401 || status == 403 {
            return Err(
                "Pyth Hermes rejected authentication; configure a valid pyth_api_key".into(),
            );
        }
        if !(200..300).contains(&status) {
            return Err(format!("Pyth Hermes returned HTTP {status}"));
        }
        let bytes = response
            .body()
            .map_err(|error| format!("failed to read Hermes response: {error}"))?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(format!(
                "Hermes response exceeded the {MAX_RESPONSE_BYTES}-byte safety limit"
            ));
        }
        String::from_utf8(bytes).map_err(|_| "Hermes response was not UTF-8".into())
    }

    fn emit_success(report: &GuardReport) {
        log_record(
            LogLevel::Info,
            &PluginEvent {
                function_name: "pyth_price_guard::tool::execute".to_string(),
                action: PluginAction::Validate,
                outcome: Some(PluginOutcome::Success),
                duration_ms: None,
                attrs: Some(
                    serde_json::json!({
                        "verdict": report.verdict.as_str(),
                        "age_seconds": report.age_seconds,
                        "confidence_bps": report.confidence_bps,
                        "ema_divergence_bps": report.ema_divergence_bps
                    })
                    .to_string(),
                ),
                message: "evaluated Pyth price safety policy".to_string(),
            },
        );
    }

    fn emit_failure(error: &str) {
        log_record(
            LogLevel::Warn,
            &PluginEvent {
                function_name: "pyth_price_guard::tool::execute".to_string(),
                action: PluginAction::Fail,
                outcome: Some(PluginOutcome::Failure),
                duration_ms: None,
                attrs: None,
                message: error.to_string(),
            },
        );
    }

    export!(PythPriceGuard);
}
