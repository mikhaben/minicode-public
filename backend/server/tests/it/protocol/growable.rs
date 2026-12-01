use std::collections::BTreeMap;

use serde_json::Value;

const CLOSED: [(&str, &str); 8] = [
    (
        "Namespace",
        "a daemon is prod or dev; another namespace is another product",
    ),
    (
        "PreviewLineKind",
        "a diff line is added, deleted or context",
    ),
    (
        "SettingKey",
        "only clients send it; a name the daemon doesn't know must fail to decode",
    ),
    (
        "SettingChange",
        "only clients send it; a setting the daemon doesn't know must fail to decode",
    ),
    (
        "SettingsSetParams",
        "only clients send it; a setting the daemon doesn't know must fail to decode",
    ),
    (
        "SessionView",
        "only clients send it; a view the daemon doesn't know must fail to decode",
    ),
    (
        "ClientFrame",
        "a new frame is a new generation, which a hello refuses first",
    ),
    (
        "ServerFrame",
        "a new frame is a new generation, which a hello refuses first",
    ),
];

fn literals(schema: &Value) -> Option<Vec<String>> {
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return values
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect();
    }
    if let Some(value) = schema.get("const") {
        return value.as_str().map(|value| vec![value.to_owned()]);
    }
    let branches = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))?
        .as_array()?;
    let mut values = Vec::new();
    for branch in branches {
        values.extend(literals(branch)?);
    }
    Some(values)
}

fn tags(schema: &Value) -> Option<Vec<String>> {
    let branches = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))?
        .as_array()?;
    let mut tag: Option<&str> = None;
    let mut values = Vec::new();
    for branch in branches {
        let (name, value) = branch
            .get("properties")?
            .as_object()?
            .iter()
            .find_map(|(name, property)| Some((name.as_str(), property.get("const")?.as_str()?)))?;
        if tag.is_some_and(|tag| tag != name) {
            return None;
        }
        tag = Some(name);
        values.push(value.to_owned());
    }
    Some(values)
}

fn enums(document: &Value) -> BTreeMap<String, Vec<String>> {
    document["$defs"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(name, schema)| {
            Some((name.clone(), literals(schema).or_else(|| tags(schema))?))
        })
        .collect()
}

#[test]
fn every_enum_that_can_grow_has_an_unknown_value() {
    let enums = enums(&minicode_host::api_document());
    for known in [
        "ByeReason",
        "ErrorCode",
        "ClientKind",
        "SessionSync",
        "AccountRefusal",
    ] {
        assert!(
            enums
                .get(known)
                .is_some_and(|values| values.contains(&"unknown".to_owned())),
            "the walk missed {known}, so it would miss a new enum too: {:?}",
            enums.keys().collect::<Vec<_>>()
        );
    }
    for (closed, _why) in CLOSED {
        assert!(
            enums.contains_key(closed),
            "{closed} is listed closed but the schema has no such enum"
        );
    }
    let missing: Vec<&String> = enums
        .iter()
        .filter(|(name, values)| {
            !CLOSED.iter().any(|(closed, _)| closed == name)
                && !values.contains(&"unknown".to_owned())
        })
        .map(|(name, _)| name)
        .collect();
    assert!(
        missing.is_empty(),
        "these enums can grow but have no `unknown` value; add `#[serde(other)] Unknown`, or list \
         one in CLOSED with why it never grows: {missing:?}"
    );
}
