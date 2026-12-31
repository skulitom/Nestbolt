//! Short forms in a request, each with a single possible meaning.
use serde_json::{Value, json};

use super::Request;

/// Read a request, accepting `margins_mm: 5`, margins with sides left out and
/// `rotations` as `"free"`, `"none"` or `[0, 180]`. Everything else is as
/// strict as [`Request`] itself.
pub fn read_request(mut value: Value) -> serde_json::Result<Request> {
    shorthands(&mut value);
    serde_json::from_value(value)
}

/// `margins_mm: 5`, margins with sides left out, `rotations: "free"`, `"none"`
/// or `[0, 180]`. Anything else is left for the strict reader to refuse.
fn shorthands(request: &mut Value) {
    for sheet in list(request, "sheets") {
        let Some(margins) = sheet.get_mut("margins_mm") else {
            continue;
        };
        if margins.is_number() {
            let m = margins.take();
            *margins = json!({"left": m, "right": m, "bottom": m, "top": m});
        } else if let Value::Object(sides) = margins {
            for side in ["left", "right", "bottom", "top"] {
                sides.entry(side).or_insert(json!(0.0));
            }
        }
    }
    for part in list(request, "parts") {
        let Some(rotations) = part.get_mut("rotations") else {
            continue;
        };
        match rotations {
            Value::Array(_) => {
                let degrees = rotations.take();
                *rotations = json!({"kind": "list", "degrees": degrees});
            }
            Value::String(word) if word == "free" => *rotations = json!({"kind": "free"}),
            Value::String(word) if word == "none" => {
                *rotations = json!({"kind": "list", "degrees": [0.0]});
            }
            _ => {}
        }
    }
}

fn list<'a>(value: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    value
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}
