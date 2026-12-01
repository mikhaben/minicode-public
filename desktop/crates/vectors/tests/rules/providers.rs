use minicode_app_client::rules::{
    harness_login::{is_harness_auth_error, latest_turn_needs_harness_login},
    provider_paths::{cli_path_problem, compare_semver, folder_problem, parse_open_code_version},
    time::ClockFormat,
    usage_limits::{format_reset_duration, format_usage_limit_reset, usage_limit_notice},
};
use minicode_protocol::{
    providers::{FolderInspection, ProviderBinary},
    sessions::UsageLimit,
};
use serde_json::{Value, json};

use super::super::{text_field, typed};
use super::numeric_cases as pure_cases;

pub fn usage_limit(cases: &Value) -> Result<(), String> {
    pure_cases(cases, |input| {
        if let Some(ms) = input["ms"].as_i64() {
            return Ok(json!(format_reset_duration(ms)));
        }
        let tz =
            jiff::tz::TimeZone::get(text_field(input, "zone")?).map_err(|err| err.to_string())?;
        let dates =
            minicode_platform::date::SystemDateText::new(Some(text_field(input, "locale")?));
        let now = input["now"].as_i64().ok_or("now")?;
        if let Some(reset) = input.get("limitReset") {
            let at = reset["resetsAt"].as_i64().ok_or("resetsAt")?;
            return Ok(json!(format_usage_limit_reset(
                at,
                now,
                ClockFormat::TwelveHour,
                &tz,
                &dates
            )));
        }
        let limit: UsageLimit = typed(&input["limit"], "usage limit")?;
        super::to_json(&usage_limit_notice(
            &limit,
            now,
            ClockFormat::TwentyFourHour,
            &tz,
            &dates,
        ))
    })
}

pub fn cli_path(cases: &Value) -> Result<(), String> {
    pure_cases(cases, |input| {
        if let Some(provider) = input["provider"].as_str() {
            let mut inspection: Value = input["inspection"].clone();
            inspection["path"] = Value::from("/bin/x");
            let binary: ProviderBinary = typed(&inspection, "provider binary")?;
            return Ok(json!(cli_path_problem(provider, &binary)));
        }
        if let Some(output) = input["parse"].as_str() {
            return Ok(json!(parse_open_code_version(output)));
        }
        let pair = &input["compare"];
        let order = compare_semver(
            pair[0].as_str().ok_or("compare[0]")?,
            pair[1].as_str().ok_or("compare[1]")?,
        );
        Ok(json!(order as i8))
    })
}

pub fn folder(cases: &Value) -> Result<(), String> {
    pure_cases(cases, |input| {
        let inspection: FolderInspection = typed(&input["inspection"], "folder inspection")?;
        Ok(json!(folder_problem(
            text_field(input, "harness")?,
            &inspection
        )))
    })
}

pub fn harness_login(cases: &Value) -> Result<(), String> {
    pure_cases(cases, |input| {
        if let Some(message) = input["message"].as_str() {
            return Ok(json!(is_harness_auth_error(message)));
        }
        let blocks: Vec<minicode_protocol::sessions::Block> =
            typed(&input["blocks"], "list of blocks")?;
        let blocks: Vec<std::sync::Arc<_>> = blocks.into_iter().map(std::sync::Arc::new).collect();
        Ok(json!(latest_turn_needs_harness_login(&blocks)))
    })
}
