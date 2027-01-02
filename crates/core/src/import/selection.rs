//! Shared layer/colour inventory and explicit cut selection for both readers.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    Diagnostics, FailureReason, Import, ImportEntry, ImportFailed, ImportReport, ImportSource,
    Options, Piece, Rules, SILENT_JOIN_MM, SkipReason, artwork, assemble, dist, engraving,
};
use artwork::ArtworkRule;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Channel {
    pub name: String,
    /// Expanded entity instances, including ignored entities; INSERT counts too.
    pub entities: usize,
    pub geometry_entities: usize,
    pub selected_entities: usize,
}

pub(super) struct DrawingEntity {
    pub layer: String,
    pub color: String,
    pub kind: String,
    pub id: Option<String>,
    pub ignored: Option<(SkipReason, &'static str)>,
    /// Includes unreadable geometry and hidden outlines counted without keeping their curves.
    pub has_geometry: bool,
    pub pieces: Result<Vec<Piece>>,
    /// Lines of a DXF text on an engraving layer.
    pub texts: Vec<engraving::Text>,
}

#[derive(Default)]
pub(super) struct Drawing {
    pub entities: Vec<DrawingEntity>,
    pub known_layers: Vec<String>,
    pub svg_names: super::labels::SvgNames,
    /// Readable texts, which can name the parts. Only the DXF reader fills it.
    pub labels: Vec<super::labels::Label>,
    /// Read a layer named in `Options::layers` even when its name marks bend,
    /// extent or construction lines. Only the DXF reader sets this.
    pub listed_layers_override_names: bool,
    /// Parallel to `entities`: what parts can carry into SVG exports.
    pub artwork: Option<Vec<artwork::Item>>,
    /// Which entities parts keep as artwork. An SVG reader fills `artwork`; a
    /// DXF's items are built from its entities when needed.
    pub artwork_rule: artwork::ArtworkRule,
}

/// Drop DXF marks drawn in a cut colour. Laser software that runs one step per
/// colour would cut them with the outlines, so an entity a layer selection
/// leaves out in a cut colour stays out, as before parts kept artwork.
/// Returns the cut colours.
fn unmark_cut_colors(roles: &mut [artwork::Role], drawn: &mut [artwork::Item]) -> BTreeSet<String> {
    let paint =
        |role: &artwork::Role| artwork::hex_color(&role.color).unwrap_or_else(|| "#000000".into());
    let cut: BTreeSet<String> = roles
        .iter()
        .filter(|r| r.eligible && r.selected)
        .map(paint)
        .collect();
    for (role, item) in roles.iter_mut().zip(drawn) {
        if role.eligible && !role.selected && cut.contains(&paint(role)) {
            role.eligible = false;
            *item = artwork::Item::drawn(vec![], &role.color);
        }
    }
    cut
}

/// Whether stock outlines are discovered on this layer: `Options::sheet_layers`,
/// or SHEET by default, ignoring case.
pub(super) fn sheet_layer(options: &Options, name: &str) -> bool {
    options.sheet_layers.as_ref().map_or_else(
        || name.eq_ignore_ascii_case("SHEET"),
        |layers| layers.iter().any(|l| l.eq_ignore_ascii_case(name)),
    )
}

/// Whether `Options::layers` names this layer, ignoring case.
pub(super) fn listed_layer(options: &Options, name: &str) -> bool {
    options
        .layers
        .as_ref()
        .is_some_and(|v| v.iter().any(|s| s.to_lowercase() == name.to_lowercase()))
}

pub(super) fn cut_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // The line that separates a leftover, as exports name it, is no part's outline.
    name != "offcut"
        && ["cut", "outline", "profile"]
            .iter()
            .any(|s| name.contains(s))
}

/// Whether a layer's name says that its outlines are holes, so that nobody has
/// to be told that they are cut out of the part. Whole words, so not `whole`,
/// and not where another word says engraving: `ENGRAVE_INSIDE`.
pub(super) fn hole_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let words = || name.split(|c: char| !c.is_ascii_alphabetic());
    let hole = ["hole", "holes", "inner", "inside", "interior", "internal"];
    let mark = ["engrav", "etch", "pocket", "mark", "score"];
    words().any(|w| hole.contains(&w)) && !words().any(|w| mark.iter().any(|m| w.starts_with(m)))
}

pub(super) fn ignored_layer(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["bend", "extent", "construction"]
        .iter()
        .any(|s| name.contains(s))
}

pub(super) fn color_key(value: &str) -> String {
    let value = value.trim();
    if let Ok(aci) = value.strip_prefix("aci:").unwrap_or(value).parse::<u16>() {
        return format!("aci:{aci}");
    }
    if let Ok(c) = value.parse::<svgtypes::Color>() {
        return format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue);
    }
    value.to_ascii_lowercase()
}

fn channel<'a>(map: &'a mut BTreeMap<String, Channel>, name: &str) -> &'a mut Channel {
    map.entry(name.to_owned()).or_insert_with(|| Channel {
        name: name.into(),
        entities: 0,
        geometry_entities: 0,
        selected_entities: 0,
    })
}

enum Exclusion {
    Ignored(ImportSource, SkipReason),
    NotSelected { layer: String, color: String },
}

impl Exclusion {
    fn diagnostic(self, count: usize) -> ImportEntry {
        match self {
            Self::Ignored(mut source, reason) => {
                if count > 1 {
                    source.id = None;
                }
                ImportEntry::Skipped {
                    source,
                    reason,
                    count,
                }
            }
            Self::NotSelected { layer, color } => ImportEntry::NotSelected {
                layer,
                color,
                count,
            },
        }
    }
}

impl Drawing {
    pub fn finish(
        self,
        options: &Options,
        mut warnings: Diagnostics,
        mut report: ImportReport,
        inspect_only: bool,
    ) -> Result<Import> {
        let mut layers = BTreeMap::new();
        let mut colors = BTreeMap::new();
        for name in self.known_layers {
            channel(&mut layers, &name);
        }
        let explicit = options.layers.is_some() || options.colors.is_some();
        let named = !explicit
            && self.entities.iter().any(|e| {
                e.ignored.is_none()
                    && engraving::engraved(options, &e.layer, &color_key(&e.color), &e.kind)
                        .is_none()
                    && !ignored_layer(&e.layer)
                    && e.has_geometry
                    && cut_name(&e.layer)
            });
        report.selection_mode = if explicit {
            "explicit"
        } else if named {
            "named_cut_layers"
        } else {
            "closed_contours"
        }
        .into();
        let chosen_colors = options
            .colors
            .as_ref()
            .map(|v| v.iter().map(|s| color_key(s)).collect::<Vec<_>>());
        // Laser software cuts strokes and engraves fills. In automatic SVG
        // selection, a fill-only shape lying on a part formed by the stroked
        // outlines is engraving artwork rather than a hole. Other fill-only
        // shapes, and explicit layer or colour choices, select as before.
        let engrave = match &self.artwork {
            Some(items) if !explicit && !inspect_only => {
                let fill_only = |i: usize| items.get(i).is_some_and(|item| item.fill_only);
                let automatic = |e: &DrawingEntity| {
                    e.ignored.is_none()
                        && !ignored_layer(&e.layer)
                        && engraving::engraved(options, &e.layer, &color_key(&e.color), &e.kind)
                            .is_none()
                        && (!named || cut_name(&e.layer))
                };
                let stroked: Vec<Piece> = self
                    .entities
                    .iter()
                    .enumerate()
                    .filter(|&(i, e)| automatic(e) && !fill_only(i))
                    .filter_map(|(_, e)| e.pieces.as_ref().ok())
                    .flatten()
                    .cloned()
                    .collect();
                let closed = stroked
                    .iter()
                    .any(|p| dist(p.start, p.end()) <= SILENT_JOIN_MM);
                let filled: Vec<usize> = (0..self.entities.len())
                    .filter(|&i| fill_only(i) && automatic(&self.entities[i]))
                    .collect();
                let mut engrave = vec![false; self.entities.len()];
                if closed && !filled.is_empty() {
                    let mut scratch = report.clone();
                    let parts = assemble(
                        stroked,
                        options,
                        &mut Diagnostics::default(),
                        &mut scratch,
                        Rules {
                            artwork: true,
                            ..Rules::default()
                        },
                    )
                    .unwrap_or_default();
                    let shapes: Vec<&[Piece]> = filled
                        .iter()
                        .map(|&i| self.entities[i].pieces.as_deref().unwrap_or_default())
                        .collect();
                    for (i, on_part) in
                        filled
                            .iter()
                            .zip(artwork::on_parts(&parts, &shapes, options.tolerance))
                    {
                        engrave[*i] = on_part;
                    }
                }
                engrave
            }
            _ => vec![false; self.entities.len()],
        };
        let mut roles = vec![];
        let mut drawn = vec![];
        let mut engravings = vec![];
        let mut skipped = BTreeMap::<String, (usize, Exclusion)>::new();
        let mut pieces = vec![];
        for (i, e) in self.entities.into_iter().enumerate() {
            let geometry = e.has_geometry;
            let color = color_key(&e.color);
            let listed = listed_layer(options, &e.layer);
            let engraving_layer = engraving::engraved(options, &e.layer, &color, &e.kind);
            let engraved = engraving_layer.is_some();
            let artwork_kind = matches!(e.kind.as_str(), "text" | "image");
            let ignore = e.ignored.or_else(|| {
                (ignored_layer(&e.layer)
                    && !engraved
                    && !(self.listed_layers_override_names && listed))
                    .then_some((SkipReason::IgnoredLayer, "bend/extent/construction layer"))
            });
            let ignore = ignore.or_else(|| {
                engrave[i].then_some((
                    SkipReason::FillOnly,
                    "fill-only shape on a stroked part outline: engraving artwork, not a hole; add a stroke or choose its colour to cut it",
                ))
            });
            let selected = ignore.is_none()
                && !engraved
                && (options.layers.is_none() || listed)
                && chosen_colors.as_ref().is_none_or(|v| v.contains(&color))
                && (!named || cut_name(&e.layer));
            let eligible = match ignore {
                // A stock outline left out of the cuts is not artwork either.
                None if !selected && sheet_layer(options, &e.layer) => false,
                None => (geometry || (engraved && artwork_kind)) && e.pieces.is_ok(),
                Some((SkipReason::FillOnly, _)) => e.pieces.is_ok(),
                Some((SkipReason::NotCutGeometry, _)) => artwork_kind && !ignored_layer(&e.layer),
                Some(_) => false,
            };
            // A DXF keeps only an explicit selection's other entities, and the
            // colours of its cuts when they are not black.
            let eligible =
                eligible && (selected || explicit || self.artwork_rule != ArtworkRule::Dxf);
            let eligible = eligible && !(engraved && self.artwork_rule == ArtworkRule::Dxf);
            if self.artwork_rule == ArtworkRule::Dxf {
                if engraved && ignore.is_none() {
                    let pieces: Vec<_> = (e.pieces.iter().flatten())
                        .map(|p| (p.start, p.segments.clone()))
                        .collect();
                    let layer = engraving_layer.clone().unwrap_or_default();
                    engravings.push((layer, color.clone(), pieces, e.texts));
                }
                let needed = eligible
                    && (!selected
                        || engraving::engraves_open(options)
                        || artwork::hex_color(&color).as_deref() != Some("#000000"));
                let geometry = match &e.pieces {
                    Ok(pieces) if needed => pieces
                        .iter()
                        .map(|p| (p.start, p.segments.clone()))
                        .collect(),
                    _ => vec![],
                };
                drawn.push(artwork::Item::drawn(geometry, &color));
            }
            roles.push(artwork::Role {
                selected,
                eligible,
                color: color.clone(),
                layer: engraving_layer,
            });
            for item in [channel(&mut layers, &e.layer), channel(&mut colors, &color)] {
                item.entities += 1;
                item.geometry_entities += usize::from(geometry);
                item.selected_entities += usize::from(selected && geometry);
            }
            if let Some((reason, message)) = ignore {
                let group = format!("{} on layer {:?}: {message}", e.kind, e.layer);
                let (count, _) = skipped.entry(group).or_insert_with(|| {
                    let source = ImportSource::new(&e.layer, &e.kind, e.id.as_deref());
                    (0, Exclusion::Ignored(source, reason))
                });
                *count += 1;
            } else if !selected && geometry && !engraved {
                let group = format!(
                    "geometry on layer {:?}, colour {color}: excluded by cut selection",
                    e.layer
                );
                let (count, _) = skipped.entry(group).or_insert_with(|| {
                    (
                        0,
                        Exclusion::NotSelected {
                            layer: e.layer.clone(),
                            color: color.clone(),
                        },
                    )
                });
                *count += 1;
            }
            if selected && !inspect_only {
                pieces.extend(e.pieces?.into_iter().map(|mut piece| {
                    piece.source.color.clone_from(&color);
                    piece
                }));
            }
        }
        report.layers = layers.into_values().collect();
        report.colors = colors.into_values().collect();
        for (description, (count, reason)) in skipped {
            warnings.push(
                reason.diagnostic(count),
                format!("ignored {count} {description}"),
            );
        }
        if !inspect_only {
            if let Some(chosen) = &options.layers {
                for name in chosen {
                    if !report
                        .layers
                        .iter()
                        .any(|l| l.name.to_lowercase() == name.to_lowercase())
                    {
                        bail!(
                            "unknown layer {name:?}; choose from: {}",
                            report
                                .layers
                                .iter()
                                .map(|l| l.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
            }
            if let Some(chosen) = chosen_colors {
                for color in chosen {
                    if !report.colors.iter().any(|c| c.name == color) {
                        bail!(
                            "unknown colour {color:?}; choose from: {}",
                            report
                                .colors
                                .iter()
                                .map(|c| c.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    }
                }
            }
            if pieces.is_empty() {
                let engraved = roles.iter().filter(|r| r.layer.is_some()).count();
                if engraved > 0 {
                    warnings.messages.push(format!(
                        "{engraved} entities are engraving, which is never cut; if the cut outlines are on the same layer, name the engraving's colour instead, or \"text\" for all text and \"open\" for open lines. Closed shapes in the colour of the cuts need another colour in the drawing"
                    ));
                }
                report.entries = warnings.entries;
                return Err(ImportFailed {
                    reason: FailureReason::NoCuttingGeometry,
                    warnings: warnings.messages,
                    report,
                }
                .into());
            }
        }
        let dxf = self.artwork_rule == ArtworkRule::Dxf;
        let mut marks = vec![];
        let mut parts = if inspect_only {
            vec![]
        } else {
            let rules = Rules {
                artwork: self.artwork_rule == ArtworkRule::Svg || engraving::engraves_open(options),
                other_layers: dxf && !explicit && !named,
                other_colors: dxf && options.colors.is_none(),
                around_parts: dxf && !explicit,
                marks: (dxf && engraving::engraves_around_holes(options)).then_some(&mut marks),
            };
            assemble(pieces, options, &mut warnings, &mut report, rules)?
        };
        super::labels::name(&mut parts, &self.labels);
        self.svg_names.name(&mut parts);
        // The colours of the engraving layers in a DXF, for them to keep.
        let mut engraved_colors = engraving::Drawn::new();
        if self.artwork_rule == ArtworkRule::Dxf {
            let cut = unmark_cut_colors(&mut roles, &mut drawn);
            let mut live = BTreeMap::<String, (char, usize)>::new();
            let own = engravings.iter().filter_map(|(layer, color, ..)| {
                Some((layer.to_lowercase(), artwork::hex_color(color)?))
            });
            for (layer, color) in own {
                engraved_colors.entry(layer).or_insert(color);
            }
            if !marks.is_empty() && engraving::engraves_open(options) {
                // Their lines are no open ones, which would be engraved a second time.
                artwork::drop_along(&mut drawn, &marks, options.tolerance);
            }
            for mark in marks {
                let layer = engraving::AROUND_HOLES_LAYER.to_owned();
                let outline = vec![(mark.outer.start, mark.outer.segments)];
                engravings.push((layer, String::new(), outline, vec![]));
            }
            for (layer, _, pieces, texts) in engravings {
                let color = engraving::color(options, &layer, &cut, &engraved_colors);
                let items = (!pieces.is_empty())
                    .then(|| artwork::Item::drawn(pieces, color))
                    .into_iter()
                    .chain(
                        texts
                            .iter()
                            .map(|t| artwork::Item::text(t, color, options.live_text)),
                    );
                for text in texts.iter().filter(|_| !options.live_text) {
                    if let Err(c) = text.strokes(color) {
                        let kept = live.entry(layer.clone()).or_insert((c, 0));
                        kept.1 += 1;
                    }
                }
                for item in items {
                    drawn.push(item);
                    roles.push(artwork::Role {
                        selected: false,
                        eligible: true,
                        color: color.into(),
                        layer: Some(layer.clone()),
                    });
                }
            }
            for (layer, (character, count)) in live {
                let message = format!(
                    "{count} line(s) of text on engraving layer {layer:?} stay text, since Nestbolt cannot draw {character:?}: your laser software uses a font of its own or leaves them out. Explode them to paths in the source drawing"
                );
                let character = character.to_string();
                warnings.push(
                    ImportEntry::TextKept {
                        layer,
                        character,
                        count,
                    },
                    message,
                );
            }
        }
        let items = match self.artwork_rule {
            ArtworkRule::Svg => self.artwork.as_deref(),
            // A DXF cut in black with nothing else kept has nothing to test.
            ArtworkRule::Dxf => drawn
                .iter()
                .any(artwork::Item::has_content)
                .then_some(&drawn[..]),
            ArtworkRule::None => None,
        };
        if let Some(items) = items
            && !parts.is_empty()
        {
            artwork::attach(
                &mut parts,
                items,
                &roles,
                self.artwork_rule,
                options,
                &engraved_colors,
                &mut warnings,
            );
        }
        report.entries = warnings.entries;
        if parts.is_empty() && !inspect_only {
            return Err(ImportFailed {
                reason: FailureReason::NoClosedOutlines,
                warnings: warnings.messages,
                report,
            }
            .into());
        }
        Ok(Import {
            parts,
            warnings: warnings.messages,
            report,
        })
    }
}
