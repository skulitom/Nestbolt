//! The presentation attributes and simple stylesheet rules used by shop exports.
//! Unsupported selectors fail with an editing fix instead of guessing a colour.
use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use roxmltree::{Document, Node};

use super::by_name::{Says, says};
use super::selection::{color_key, cut_name, ignored_layer};

/// Presentation properties carried with kept part artwork besides fill, stroke,
/// colour and opacity. Each is resolved through the cascade and written as a
/// plain presentation attribute; anything else (filters, masks, markers,
/// clip paths) is not carried.
pub(super) const CARRIED: [&str; 26] = [
    "fill-opacity",
    "fill-rule",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "paint-order",
    "vector-effect",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "font-variant",
    "font-stretch",
    "text-anchor",
    "dominant-baseline",
    "alignment-baseline",
    "baseline-shift",
    "letter-spacing",
    "word-spacing",
    "text-decoration",
    "writing-mode",
    "direction",
];

#[derive(Clone)]
pub(super) struct Style {
    pub layer: String,
    /// The layer or group a shape is in, whatever the shape itself is called.
    pub home: String,
    /// What the names around it say, the innermost first, up to its layer; and
    /// with the shape's own name before them. "Front" on a layer "Cut" is cut.
    pub home_says: Says,
    pub says: Says,
    stroke: String,
    fill: String,
    current_color: String,
    pub hidden: bool,
    /// Product of the element's and its ancestors' opacity.
    opacity: f64,
    carried: BTreeMap<&'static str, String>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            layer: "0".into(),
            home: "0".into(),
            home_says: Says::Nothing,
            says: Says::Nothing,
            stroke: "none".into(),
            fill: "black".into(),
            current_color: "black".into(),
            hidden: false,
            opacity: 1.0,
            carried: BTreeMap::new(),
        }
    }
}

/// A property value that is safe to write back: no references to other
/// resources (`url(...)`), scripts or markup. Anything else is left out.
pub(super) fn safe_value(value: &str) -> Option<&str> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    (!value.is_empty()
        && value.len() <= 256
        && ![
            "url(",
            "expression",
            "javascript:",
            "@import",
            "\\",
            "<",
            ">",
            "&",
        ]
        .iter()
        .any(|bad| lower.contains(bad)))
    .then_some(value)
}

pub(super) struct Rule {
    selector: String,
    declarations: Vec<(String, String)>,
    specificity: u8,
}

fn declarations(text: &str) -> Vec<(String, String)> {
    text.split(';')
        .filter_map(|item| item.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect()
}

pub(super) fn stylesheet(document: &Document) -> Result<Vec<Rule>> {
    let mut rules = vec![];
    for node in document.descendants().filter(|n| n.has_tag_name("style")) {
        let mut text = node.text().unwrap_or("").to_owned();
        while let Some(start) = text.find("/*") {
            let end = text[start + 2..]
                .find("*/")
                .map(|n| start + 2 + n + 2)
                .unwrap_or(text.len());
            text.replace_range(start..end, "");
        }
        for rule in text.split('}').filter(|s| !s.trim().is_empty()) {
            let Some((selectors, body)) = rule.split_once('{') else {
                continue;
            };
            for selector in selectors.split(',').map(str::trim) {
                let ident = selector.strip_prefix(['.', '#']).unwrap_or(selector);
                ensure!(
                    !ident.is_empty()
                        && ident
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
                        || selector == "*",
                    "unsupported SVG CSS selector {selector:?}; save with presentation attributes or plain SVG before importing"
                );
                ensure!(
                    !body.contains("!important"),
                    "SVG CSS !important is unsupported; save with presentation attributes or plain SVG before importing"
                );
                rules.push(Rule {
                    selector: selector.into(),
                    declarations: declarations(body),
                    specificity: if selector.starts_with('#') {
                        3
                    } else if selector.starts_with('.') {
                        2
                    } else if selector == "*" {
                        0
                    } else {
                        1
                    },
                });
            }
        }
    }
    rules.sort_by_key(|r| r.specificity);
    Ok(rules)
}

impl Style {
    pub fn at(&self, node: Node, rules: &[Rule]) -> Self {
        let mut next = self.clone();
        let layer = node
            .attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))
            .or_else(|| {
                node.attribute(("http://www.inkscape.org/namespaces/inkscape", "groupmode"))
                    .filter(|v| *v == "layer")
                    .and_then(|_| node.attribute("id"))
            })
            .or_else(|| {
                (node.has_tag_name("g"))
                    .then(|| node.attribute("id"))
                    .flatten()
                    .filter(|v| self.layer == "0" || cut_name(v) || ignored_layer(v))
            });
        if let Some(layer) = layer {
            next.layer = layer.into();
            let said = says(layer);
            let own = node.attribute(("http://www.inkscape.org/namespaces/inkscape", "groupmode"));
            if said != Says::Nothing || own == Some("layer") {
                next.says = said;
            }
            if matches!(node.tag_name().name(), "g" | "svg" | "a" | "switch" | "use") {
                next.home = layer.into();
                next.home_says = next.says;
            }
        }
        let mut properties = vec![];
        for key in [
            "stroke",
            "fill",
            "color",
            "display",
            "visibility",
            "opacity",
        ]
        .into_iter()
        .chain(CARRIED)
        {
            if let Some(v) = node.attribute(key) {
                properties.push((key.to_owned(), v.to_owned()));
            }
        }
        for rule in rules {
            let matched = if let Some(id) = rule.selector.strip_prefix('#') {
                node.attribute("id") == Some(id)
            } else if let Some(class) = rule.selector.strip_prefix('.') {
                node.attribute("class")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|s| s == class)
            } else {
                rule.selector == "*" || rule.selector == node.tag_name().name()
            };
            if matched {
                properties.extend(rule.declarations.iter().cloned());
            }
        }
        properties.extend(declarations(node.attribute("style").unwrap_or("")));
        // Last declaration wins on this element; a hidden ancestor stays hidden.
        let values = properties
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        for (key, dest) in [
            ("stroke", &mut next.stroke),
            ("fill", &mut next.fill),
            ("color", &mut next.current_color),
        ] {
            if let Some(value) = values.get(key).filter(|v| v.as_str() != "inherit") {
                *dest = value.clone();
            }
        }
        next.hidden |= values.get("display").is_some_and(|v| v == "none")
            || values
                .get("visibility")
                .is_some_and(|v| v == "hidden" || v == "collapse")
            || values
                .get("opacity")
                .and_then(|v| v.parse::<f64>().ok())
                .is_some_and(|v| v <= 0.0);
        if let Some(opacity) = values
            .get("opacity")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
        {
            next.opacity *= opacity.clamp(0.0, 1.0);
        }
        for key in CARRIED {
            match values.get(key).map(String::as_str) {
                None | Some("inherit") => {}
                Some(value) => match safe_value(value) {
                    Some(value) => {
                        next.carried.insert(key, value.to_owned());
                    }
                    None => {
                        next.carried.remove(key);
                    }
                },
            }
        }
        next
    }

    /// A shape painted only by its fill: in a drawing with stroked outlines,
    /// laser software engraves such a shape rather than cutting it.
    pub fn fill_only(&self) -> bool {
        self.stroke == "none" && self.fill != "none"
    }

    /// Whether the line is drawn in dashes or dots.
    pub fn dashed(&self) -> bool {
        let dashes = self.property("stroke-dasharray").unwrap_or("none");
        dashes.contains(|c: char| ('1'..='9').contains(&c))
    }

    /// The resolved paint and carried properties as presentation attributes,
    /// each with a leading space. Paint referring to another resource (a
    /// gradient or pattern) is written as black.
    pub fn attributes(&self) -> String {
        self.attributes_except(None)
    }

    /// As `attributes`, leaving out values equal to the parent's.
    pub fn attributes_except(&self, parent: Option<&Self>) -> String {
        let paint = |value: &str| -> String {
            safe_value(value).map_or_else(|| "#000000".to_owned(), str::to_owned)
        };
        let mut out = String::new();
        let mut push = |key: &str, value: String, inherited: Option<String>| {
            if inherited.as_ref() != Some(&value) {
                out.push_str(&format!(" {key}=\"{}\"", super::artwork::escape(&value)));
            }
        };
        push("fill", paint(&self.fill), parent.map(|p| paint(&p.fill)));
        push(
            "stroke",
            paint(&self.stroke),
            parent.map(|p| paint(&p.stroke)),
        );
        if self.fill == "currentColor" || self.stroke == "currentColor" {
            push(
                "color",
                paint(&self.current_color),
                parent.map(|p| paint(&p.current_color)),
            );
        }
        if self.opacity < 1.0 && parent.is_none() {
            push("opacity", format!("{}", self.opacity), None);
        }
        for (key, value) in &self.carried {
            push(
                key,
                value.clone(),
                parent.and_then(|p| p.carried.get(key).cloned()),
            );
        }
        out
    }

    /// A carried property as the drawing wrote it.
    pub fn property(&self, key: &str) -> Option<&str> {
        self.carried.get(key).map(String::as_str)
    }

    pub fn color(&self) -> String {
        let paint = if self.stroke != "none" {
            &self.stroke
        } else {
            &self.fill
        };
        color_key(if paint == "currentColor" {
            &self.current_color
        } else {
            paint
        })
    }
}
