//! The nest request as an agent writes it: one compact schema, a few shorthands
//! with a single possible meaning, then the strict `Request` every other
//! Nestbolt program reads.
use std::borrow::Cow;

use nestbolt_core::project::{Request, read_request};
use rmcp::schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;

/// The request of `nest`, with its full schema.
#[derive(Clone, Debug)]
pub struct Ask(pub Request);

/// The same request in the other tools, whose schema only points at `nest`'s:
/// clients put every tool's schema in the model's context.
#[derive(Clone, Debug)]
pub struct SameAsk(pub Request);

fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Request, D::Error> {
    let mut value = Value::deserialize(deserializer)?;
    // Some clients send nested objects as JSON text.
    if let Value::String(text) = &value {
        value = serde_json::from_str(text)
            .map_err(|e| D::Error::custom(format!("request is not valid JSON: {e}")))?;
    }
    read_request(value).map_err(|e| D::Error::custom(format!("request: {e}")))
}

impl<'de> Deserialize<'de> for Ask {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read(deserializer).map(Self)
    }
}

impl<'de> Deserialize<'de> for SameAsk {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read(deserializer).map(Self)
    }
}

impl JsonSchema for Ask {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "NestRequest".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "additionalProperties": false,
            "required": ["sheets"],
            "description": "What to nest. Lengths are millimetres.",
            "properties": {
                "name": {"type": "string"},
                "parts": {
                    "type": "array",
                    "description": "Leave out to place one of every library part (not a sheet outline used in sheets).",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["id"],
                        "properties": {
                            "id": {"type": "string", "description": "A part id from import_parts."},
                            "quantity": {"type": "integer", "minimum": 1, "default": 1},
                            "rotations": {
                                "description": "Allowed turns: a list of degrees such as [0, 180] to keep a grain direction, \"free\" for any angle, \"none\", or {\"kind\": \"step\", \"degrees\": 15}. Default [0, 90, 180, 270].",
                                "anyOf": [
                                    {"type": "array", "items": {"type": "number"}},
                                    {"type": "string", "enum": ["free", "none"]},
                                    {"type": "object"}
                                ]
                            },
                            "allow_mirror": {"type": "boolean", "default": false, "description": "Copies may be turned over. For left and right pairs use mirrored_copies in import_parts."},
                            "priority": {"type": "number", "default": 1, "description": "For mode fill_priority."}
                        }
                    }
                },
                "sheets": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "width_mm": {"type": "number"},
                            "height_mm": {"type": "number"},
                            "count": {"type": "integer", "minimum": 0, "description": "Sheets of this size available, those already cut or kept included; leave out for unlimited."},
                            "use_first": {"type": "boolean", "default": false, "description": "Fill these first, such as a leftover to use up; needs count. Otherwise the least material decides."},
                            "margins_mm": {
                                "description": "Border to keep clear: one number, or an object with left, right, bottom and top. On an irregular sheet it counts from the rectangle around it: use edge_spacing_mm for the outline itself.",
                                "anyOf": [{"type": "number"}, {"type": "object"}]
                            },
                            "from_import": {"type": "string", "description": "Instead of a size: a sheet_outlines id, or a part id whose drawing is the sheet, such as a leftover."},
                            "turn_degrees": {"enum": [0, 90, 180, 270], "description": "Turn that drawing or outline_mm counterclockwise, to line up its grain."},
                            "id": {"type": "string", "description": "Your name for this size."},
                            "defects_mm": {"type": "array", "items": {"type": "object"}, "description": "Areas to keep clear, by edge_spacing_mm too: polygons {\"outer\": [[x, y], ...]}, origin at the sheet's bottom left. List one damaged sheet as its own entry: count 1, an id, use_first."},
                            "outline_mm": {"type": "array", "items": {"type": "object"}, "description": "An irregular sheet's outline, like defects_mm."},
                            "outline_tolerance_mm": {"type": "number", "default": 0}
                        }
                    }
                },
                "spacing_mm": {"type": "number", "default": 0, "description": "Least gap between parts, kerf included."},
                "edge_spacing_mm": {"type": "number", "default": 0, "description": "Gap between parts and the sheet's edge, outline or defects. Adds to margins_mm: for one plain edge distance, give only one of them."},
                "mode": {"type": "string", "enum": ["all", "fill_area", "fill_priority"], "default": "all",
                    "description": "all: place every copy or fail; small parts may go inside larger parts' holes (in one with free rotation, only parts with free rotation), which the fill modes do not use. fill_area: place as many as fit on the sheets given (set count). fill_priority: the same, higher numbers first."},
                "quick_start": {"type": "boolean", "default": false, "description": "Quicker first layout; may use more material."},
                "placement_anchor": {"type": "string", "enum": ["none", "bottom-left", "bottom-right"], "default": "none",
                    "description": "Move each finished sheet's parts into that corner. Not with use_first."},
                "common_line": {
                    "type": "object",
                    "additionalProperties": false,
                    "description": "Cut shared straight edges once. Give kerf_mm, or tool_paths when the drawn lines already include the kerf.",
                    "properties": {
                        "kerf_mm": {"type": "number"},
                        "tool_paths": {"type": "boolean"},
                        "search_bonus": {"type": "boolean", "description": "Look for more shared edges."},
                        "allow_part_in_hole": {"type": "boolean", "description": "Let small parts go inside holes in mode all."}
                    }
                },
                "lead_in": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["kerf_mm"],
                    "description": "Reserve room for lead-ins and draw them on layer LEADIN.",
                    "properties": {
                        "kerf_mm": {"type": "number"},
                        "length_mm": {"type": "number", "default": 3},
                        "style": {"type": "string", "enum": ["line", "arc"]},
                        "outer_angle_degrees": {"type": "number", "default": 45},
                        "hole_angle_degrees": {"type": "number", "default": 90}
                    }
                },
                "offcut_line": {
                    "type": "object",
                    "additionalProperties": false,
                    "description": "Cut off each sheet's unused part, on layer OFFCUT.",
                    "properties": {
                        "shape": {"enum": ["straight", "stepped"]},
                        "gap_mm": {"type": "number", "default": 5}
                    }
                },
                "skeleton_cuts": {
                    "type": "object",
                    "additionalProperties": false,
                    "description": "Divide the scrap between the parts into pieces to lift off, on layer SKELETON.",
                    "properties": {
                        "direction": {"enum": ["horizontal", "vertical"]},
                        "pieces": {"type": "integer", "default": 4},
                        "kerf_mm": {"type": "number", "description": "Width of the user's cut: ask. Too small, and the cuts go into the parts."}
                    }
                },
                "keep": {"type": "object", "description": "Placements that must stay, with their sheets, as in layout.json. For a whole layout or cut sheets, use keep_layout_path."},
                "cut_sheets": {"type": "array", "items": {"type": "string"}, "description": "Set by the cut_sheets argument beside keep_layout_path."},
                "dxf_arcs": {"type": "boolean", "default": false, "description": "DXF splines and ellipses as arcs, for software that needs it."},
                "dxf_inches": {"type": "boolean", "default": false, "description": "DXF files in inches, not mm."}
            }
        })
    }
}

impl JsonSchema for SameAsk {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "SameRequest".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "description": "A request as in nest: {\"parts\": [{\"id\", \"quantity\"}], \"sheets\": [{\"width_mm\", \"height_mm\", \"margins_mm\"}], \"spacing_mm\"}."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::schemars::schema_for;
    use serde_json::json;
    use std::collections::BTreeSet;

    fn read(value: Value) -> Request {
        serde_json::from_value::<Ask>(value).unwrap().0
    }

    fn keys(value: &Value) -> BTreeSet<&str> {
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    }

    /// The compact schema is written by hand: every field of the real request
    /// must be in it, and nothing else.
    #[test]
    fn the_compact_schema_names_exactly_the_request_fields() {
        let full = serde_json::to_value(schema_for!(Request)).unwrap();
        let short = serde_json::to_value(schema_for!(Ask)).unwrap();
        let own = &short["properties"];
        assert_eq!(keys(&full["properties"]), keys(own));
        for (name, fields) in [
            ("RequestPart", &own["parts"]["items"]["properties"]),
            ("RequestSheet", &own["sheets"]["items"]["properties"]),
        ] {
            assert_eq!(keys(&full["$defs"][name]["properties"]), keys(fields));
        }
        let options: Vec<_> = full["$defs"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(name, _)| name.starts_with("Options"))
            .map(|(_, schema)| keys(&schema["properties"]))
            .collect();
        for name in ["common_line", "lead_in", "offcut_line", "skeleton_cuts"] {
            assert!(options.contains(&keys(&own[name]["properties"])), "{name}");
        }
        for (name, choices) in [
            ("Mode", &own["mode"]["enum"]),
            ("PlacementAnchor", &own["placement_anchor"]["enum"]),
            ("Style", &own["lead_in"]["properties"]["style"]["enum"]),
            ("Shape", &own["offcut_line"]["properties"]["shape"]["enum"]),
            (
                "Direction",
                &own["skeleton_cuts"]["properties"]["direction"]["enum"],
            ),
        ] {
            let schema = full["$defs"][name].to_string();
            for choice in choices.as_array().unwrap() {
                assert!(schema.contains(&choice.to_string()), "{name} {choice}");
            }
        }
    }

    #[test]
    fn shorthands_mean_what_the_long_forms_mean() {
        let short = read(
            json!({"sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": 5}, {"width_mm": 1, "height_mm": 1, "margins_mm": {"left": 2}}],
            "parts": [{"id": "a", "rotations": [0, 180]}, {"id": "b", "rotations": "free"}, {"id": "c", "rotations": "none"}]}),
        );
        let long = read(
            json!({"sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}},
                {"width_mm": 1, "height_mm": 1, "margins_mm": {"left": 2, "right": 0, "bottom": 0, "top": 0}}],
            "parts": [{"id": "a", "rotations": {"kind": "list", "degrees": [0, 180]}}, {"id": "b", "rotations": {"kind": "free"}},
                {"id": "c", "rotations": {"kind": "list", "degrees": [0]}}]}),
        );
        let text = |r: &Request| serde_json::to_string(r).unwrap();
        assert_eq!(text(&short), text(&long));
        assert_eq!(text(&short), text(&read(json!(text(&long)))));
    }

    #[test]
    fn misspelt_fields_are_still_refused() {
        for bad in [
            json!({"sheets": [{"width": 600, "height": 400}]}),
            json!({"sheets": [], "part_spacing": 2}),
            json!({"sheets": [{"width_mm": 1, "height_mm": 1, "margins_mm": {"lef": 5}}]}),
            json!({"sheets": [], "parts": [{"id": "a", "rotations": "any"}]}),
        ] {
            assert!(serde_json::from_value::<Ask>(bad.clone()).is_err(), "{bad}");
        }
    }
}
