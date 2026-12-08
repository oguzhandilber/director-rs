use crate::schema::SceneIr;
use schemars::schema_for;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

/// Generates the Draft 2020-12 JSON Schema for `SceneIr`.
pub fn export_json_schema() -> serde_json::Value {
    let schema = schema_for!(SceneIr);
    serde_json::to_value(schema).expect("Schema serialization cannot fail")
}

/// Two-phase validation:
/// 1. Validates raw JSON against the Draft 2020-12 JSON Schema (`jsonschema 0.65`),
///    returning all structural/unknown-field errors in one pass.
/// 2. Deserializes into strongly typed `SceneIr`.
pub fn parse_and_validate(json_str: &str) -> Result<SceneIr, Vec<ValidationIssue>> {
    let raw: serde_json::Value = serde_json::from_str(json_str).map_err(|err| {
        vec![ValidationIssue {
            path: "$".to_string(),
            message: format!("Invalid JSON syntax: {err}"),
        }]
    })?;

    let schema_val = export_json_schema();
    let validator = jsonschema::validator_for(&schema_val).map_err(|err| {
        vec![ValidationIssue {
            path: "$schema".to_string(),
            message: format!("Internal schema compilation error: {err}"),
        }]
    })?;

    let errors: Vec<ValidationIssue> = validator
        .iter_errors(&raw)
        .map(|err| ValidationIssue {
            path: err.instance_path().to_string(),
            message: err.to_string(),
        })
        .collect();

    if !errors.is_empty() {
        return Err(errors);
    }

    let scene: SceneIr = serde_json::from_value(raw).map_err(|err| {
        vec![ValidationIssue {
            path: "$".to_string(),
            message: format!("Deserialization error: {err}"),
        }]
    })?;

    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_exports_draft_2020_12() {
        let schema = export_json_schema();
        assert_eq!(
            schema.get("$schema").and_then(|v| v.as_str()),
            Some("https://json-schema.org/draft/2020-12/schema")
        );
    }

    #[test]
    fn rejects_unknown_fields_with_structured_issue() {
        let bad = r##"{
            "schema_version": "v1",
            "canvas": { "aspect": "landscape_16x9", "safe_zone": "standard_broadcast", "fps": "fps60" },
            "theme": { "style_pack": "paper_diorama_v1", "palette": { "bg_paper": "#F4EFE6" } },
            "shots": [],
            "x_pos": 123
        }"##;
        let err = parse_and_validate(bad).expect_err("Should reject unknown field x_pos");
        assert!(!err.is_empty());
        assert!(err.iter().any(|i| i.message.contains("x_pos") || i.message.contains("Additional properties")));
    }

    #[test]
    fn accepts_minimal_valid_scene() {
        let good = r##"{
            "schema_version": "v1",
            "canvas": { "aspect": "landscape_16x9", "safe_zone": "standard_broadcast", "fps": "fps60" },
            "theme": { "style_pack": "paper_diorama_v1", "palette": { "bg_paper": "#F4EFE6" } },
            "shots": []
        }"##;
        let scene = parse_and_validate(good).expect("Minimal scene should validate");
        assert_eq!(scene.canvas.dimensions(), (1920, 1080));
        assert_eq!(scene.canvas.fps_u32(), 60);
    }
}
