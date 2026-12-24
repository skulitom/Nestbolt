//! Choosing the lines to cut by the names of their layers, without losing a
//! part or its outline: a drawing can have its holes on "Cutouts" and the
//! outline round them on "Perimeter".
use std::collections::BTreeSet;

use super::diagnostics::counted;
use super::rings::{self, Place, Ring};
use super::selection::{DrawingEntity, cut_name, ignored_layer, listed_layer, sheet_layer};
use super::{
    Diagnostics, ImportEntry, ImportReport, ImportedPart, Options, Piece, Point, SILENT_JOIN_MM,
    assemble, engraving, solid,
};
use crate::curves::signed_area;

/// What the name of a layer says of the lines on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Says {
    /// Nothing that decides whether they are cut.
    #[default]
    Nothing,
    /// They are cut: it holds "cut", "outline" or "profile".
    Cut,
    /// It has a word for marks beside others: "Front stitching", and also
    /// "Stitch holder".
    Perhaps,
    /// They are marks on a part: "Engrave", "Stitch line".
    Mark,
    /// They belong to the page: "Title block", "Dimensions".
    Page,
    /// They are the material: "Stock".
    Stock,
}

/// "Artwork" is what Nestbolt's own SVG files call it.
const MARKS: &str = "artwork engrave engraved engraver engraves engraving engravings gravur gravure \
    gravura etch etched etches etching etchings score scored scores scoring raster rastered rasters \
    stitch stitched stitches stitching stitchline seam seams seamline sew sewing sewline fold folded \
    folding folds foldline crease creased creases creasing text texts mark marks marking markings \
    grain grainline scribe scribed scribing";
const PAGE: &str = "title titles titleblock border borders format viewport viewports artboard \
    artboards background margin margins dim dims dimension dimensions dimensioning note notes \
    annotation annotations annotative hatch hatches hatching center centers centre centres centerline \
    centerlines centreline centrelines centermark centermarks axis axes guide guides guideline \
    guidelines grid grids hidden photo photos photograph image images picture pictures reference \
    references defpoints legend page pages paper cartouche schriftfeld bemassung mittellinie cotas";
const STOCK: &str = "sheet sheets stock material materials offcut offcuts remnant remnants leftover \
    leftovers scrap workpiece bed";
const FILLERS: &str =
    "line lines layer layers block blocks area areas only and or the of for not do";

pub(super) fn says(name: &str) -> Says {
    if cut_name(name) {
        return Says::Cut;
    }
    let name = name.to_lowercase();
    let is = |list: &str, word: &str| list.split_ascii_whitespace().any(|w| w == word);
    let words = || {
        name.split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty())
    };
    let all = |lists: &[&str]| {
        words().any(|w| is(lists[0], w))
            && words().all(|w| is(FILLERS, w) || lists.iter().any(|l| is(l, w)))
    };
    if words().any(|w| is("hole holes", w)) {
        // "Stitch holes" can be cut or marked.
        Says::Nothing
    } else if all(&[MARKS, PAGE]) {
        Says::Mark
    } else if all(&[STOCK, PAGE, MARKS]) {
        Says::Stock
    } else if all(&[PAGE]) {
        Says::Page
    } else if words().any(|w| is(MARKS, w)) {
        Says::Perhaps
    } else {
        Says::Nothing
    }
}

/// Which lines a choice by name takes.
pub(super) struct Choice {
    /// Whether it is by name: some layer is named like one to cut.
    pub named: bool,
    /// Parallel to the entities: to cut.
    pub cut: Vec<bool>,
}

/// Whether the drawing leaves it to the names of layers if this is cut.
fn open_to_choice(e: &DrawingEntity, options: &Options) -> bool {
    e.ignored.is_none()
        && !ignored_layer(&e.layer)
        && engraving::engraved(options, &e.layer, &e.color_key(), &e.kind).is_none()
}

/// Lines of an entity that can be read.
fn lines(e: &DrawingEntity) -> &[Piece] {
    e.pieces.as_deref().unwrap_or_default()
}

/// A closed line on a layer that is not named like one to cut.
struct Other<'a> {
    entities: BTreeSet<usize>,
    ring: Ring,
    layer: &'a str,
    home: &'a str,
    says: Says,
}

/// Choose what to cut when nobody named layers or colours: the layers named like
/// ones to cut, or every line if there are none. Closed outlines of other layers
/// that lie clear of the parts this makes, or go round them, are parts too: their
/// layers are taken as well. Marks on the parts are left out.
///
/// For a stock outline every closed line counts, since those inside it are holes
/// and bad spots, whatever their layer is called.
pub(super) fn choose(
    entities: &[DrawingEntity],
    options: &Options,
    stock: bool,
    report: &ImportReport,
    warnings: &mut Diagnostics,
) -> Choice {
    let open: Vec<bool> = entities
        .iter()
        .map(|e| open_to_choice(e, options))
        .collect();
    let mut cut: Vec<bool> = entities
        .iter()
        .zip(&open)
        .map(|(e, open)| *open && e.says == Says::Cut)
        .collect();
    let any = |test: &dyn Fn(&DrawingEntity) -> bool| {
        (entities.iter().zip(&cut)).any(|(e, cut)| *cut && e.has_geometry && test(e))
    };
    if !any(&|_| true) {
        return Choice {
            named: false,
            cut: open,
        };
    }
    // Names of single shapes say less than those of layers: with "Front cut 1"
    // and "Gusset" on one layer both are pieces, and so are the holes there.
    let by_shape = !any(&|e| e.home_says == Says::Cut);
    let every = stock || by_shape;
    let strokes = any(&|e| !e.fill_only);
    // Beside the outline of a sheet, bad spots are holes in that.
    let sheet = (entities.iter()).any(|e| e.has_geometry && sheet_layer(options, &e.layer));
    let others = other_rings(entities, options, |i, e| {
        open[i]
            && !cut[i]
            && !sheet_layer(options, &e.layer)
            && !(sheet && !stock && is_defect(&e.layer))
            && !(strokes && e.fill_only)
            && match e.says {
                Says::Page => false,
                Says::Mark | Says::Stock => stock,
                _ => true,
            }
    });
    if every {
        for &e in others.iter().flat_map(|o| &o.entities) {
            cut[e] = true;
        }
        if stock {
            // A line round a bad spot that does not close stops the import, which
            // says where: left out, parts would lie on the spot.
            for ((cut, open), e) in cut.iter_mut().zip(&open).zip(entities) {
                *cut |= *open && is_defect(&e.layer);
            }
        }
        return Choice {
            named: !by_shape,
            cut,
        };
    }
    if others.is_empty() {
        return Choice { named: true, cut };
    }
    let mut taken = vec![false; others.len()];
    let parts_of = |cut: &[bool]| -> Vec<ImportedPart> {
        let pieces = entities
            .iter()
            .zip(cut)
            .filter(|(e, cut)| **cut && !(strokes && e.fill_only))
            .flat_map(|(e, _)| lines(e).iter().cloned())
            .collect();
        let mut scratch = report.clone();
        assemble(
            pieces,
            options,
            &mut Diagnostics::default(),
            &mut scratch,
            true,
            &solid::Wish::default(),
        )
        .unwrap_or_default()
    };
    let names = |test: &dyn Fn(usize, &DrawingEntity) -> bool| -> Vec<String> {
        let found = entities.iter().enumerate().filter(|(i, e)| test(*i, e));
        let names: BTreeSet<&str> = found.map(|(_, e)| e.layer.as_str()).collect();
        names.into_iter().map(str::to_owned).collect()
    };
    let chosen = names(&|i, e| cut[i] && e.has_geometry);
    let mut parts = parts_of(&cut);
    // Parts that others mark are pieces, not cutouts in something larger.
    let places: Vec<_> = others
        .iter()
        .map(|o| rings::place(&o.ring.points, &parts))
        .collect();
    let marked: BTreeSet<usize> = places
        .iter()
        .filter(|(place, _)| *place == Place::On)
        .flat_map(|(_, on)| on.iter().copied())
        .collect();
    let mut borders: BTreeSet<&str> = BTreeSet::new();
    for (other, (place, around)) in others.iter().zip(&places) {
        let whole = |&i: &usize| marked.contains(&i) || !parts[i].holes.is_empty();
        if *place == Place::Around
            && rings::is_upright_rectangle(&other.ring.points)
            && around.iter().any(whole)
        {
            borders.insert(other.home);
        }
    }
    let mut lost = vec![false; others.len()];
    loop {
        let mut more = false;
        for (i, other) in others.iter().enumerate() {
            if taken[i] || borders.contains(other.home) {
                continue;
            }
            if rings::place(&other.ring.points, &parts).0 != Place::On {
                lost[i] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
        let layers: BTreeSet<&str> = (others.iter().zip(&lost))
            .filter(|(_, lost)| **lost)
            .map(|(o, _)| o.layer)
            .collect();
        let homes: BTreeSet<&str> = (others.iter().zip(&lost))
            .filter(|(_, lost)| **lost)
            .map(|(o, _)| o.home)
            .collect();
        for (other, taken) in others.iter().zip(&mut taken) {
            if layers.contains(other.layer)
                || (other.says == Says::Nothing && homes.contains(other.home))
            {
                *taken = true;
                for &e in &other.entities {
                    cut[e] = true;
                }
            }
        }
        let settled = |(o, taken): (&Other, &bool)| *taken || borders.contains(o.home);
        if others.iter().zip(&taken).all(settled) {
            break;
        }
        parts = parts_of(&cut);
    }
    let outlines = outermost(
        others
            .iter()
            .zip(&lost)
            .filter(|(_, l)| **l)
            .map(|(o, _)| o),
    );
    if outlines > 0 {
        let layers = names(&|i, _| {
            let mut found = others.iter().zip(&taken);
            found.any(|(o, taken)| *taken && o.entities.contains(&i))
        });
        let [lie, go] = match outlines {
            1 => ["lies", "goes"],
            _ => ["lie", "go"],
        };
        let message = format!(
            "layers were chosen by name ({}), but {} on {} {lie} outside those parts or {go} round them, so {} cut too. If that is wrong, choose the layers to cut",
            listed(&chosen),
            counted(outlines, "closed outline"),
            listed(&layers),
            match layers.len() {
                1 => "that layer is",
                _ => "those layers are",
            },
        );
        warnings.push(
            ImportEntry::OutlinesTaken {
                cut_layers: chosen.clone(),
                layers,
                outlines,
            },
            message,
        );
    }
    for layer in borders {
        let outlines = others.iter().filter(|o| o.home == layer).count();
        warnings.push(
            ImportEntry::BorderLeftOut {
                layer: layer.to_owned(),
                outlines,
            },
            format!(
                "a rectangle on layer {layer:?} goes round finished parts, as the border of a page does, so that layer is left out ({}). If it is cut, choose the layers to cut",
                counted(outlines, "closed outline")
            ),
        );
    }
    Choice { named: true, cut }
}

/// How many of these closed lines have none of the others round them.
fn outermost<'a>(lines: impl Iterator<Item = &'a Other<'a>>) -> usize {
    let mut rings: Vec<_> = lines
        .map(|o| (o.ring.points.as_slice(), signed_area(&o.ring.points).abs()))
        .collect();
    rings.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut found: Vec<&[Point]> = vec![];
    for (points, _) in rings {
        if !found.iter().any(|round| rings::holds(round, points)) {
            found.push(points);
        }
    }
    found.len()
}

/// Whether a layer is named for what must be kept clear on a sheet or hide.
pub(crate) fn is_defect(name: &str) -> bool {
    const DEFECTS: &str = "defect defects defective flaw flaws bad scar scars brand brands damage \
        damaged damages knot knots stain stains blemish blemishes fault faults crack cracks void \
        voids avoid keepout fehler defekt defekte";
    let name = name.to_lowercase();
    let mut words = name.split(|c: char| !c.is_alphabetic());
    words.any(|w| DEFECTS.split_ascii_whitespace().any(|d| d == w))
}

/// Closed lines, with their layers, that a choice of layers for a sheet outline
/// leaves out although nothing says that they are parts or marks.
pub(super) fn unchosen(entities: &[DrawingEntity], options: &Options) -> Vec<(String, Vec<Point>)> {
    let others = other_rings(entities, options, |_, e| {
        open_to_choice(e, options)
            && !listed_layer(options, &e.layer)
            && matches!(e.says, Says::Nothing | Says::Perhaps)
    });
    (others.into_iter())
        .map(|o| (o.layer.to_owned(), o.ring.points))
        .collect()
}

pub(super) fn listed(names: &[String]) -> String {
    let more = match names.len().saturating_sub(6) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    let first: Vec<_> = names.iter().take(6).map(|n| format!("{n:?}")).collect();
    format!("{}{more}", first.join(", "))
}

/// The closed lines among `usable` entities, layer by layer.
fn other_rings<'a>(
    entities: &'a [DrawingEntity],
    options: &Options,
    usable: impl Fn(usize, &DrawingEntity) -> bool,
) -> Vec<Other<'a>> {
    let mut layers: Vec<(&str, Vec<(usize, &Piece)>)> = vec![];
    let mut position = std::collections::HashMap::new();
    for (i, e) in entities.iter().enumerate() {
        if !usable(i, e) {
            continue;
        }
        let at = *position.entry(e.layer.as_str()).or_insert_with(|| {
            layers.push((e.layer.as_str(), vec![]));
            layers.len() - 1
        });
        layers[at].1.extend(lines(e).iter().map(|p| (i, p)));
    }
    let reach = options.close_gaps_mm.unwrap_or(0.0).max(SILENT_JOIN_MM);
    let mut found = vec![];
    for (layer, pieces) in layers {
        let rings_of = |pieces: &[(usize, &'a Piece)], reach: f64| -> Vec<Other<'a>> {
            let lines: Vec<&Piece> = pieces.iter().map(|(_, p)| *p).collect();
            rings::closed(&lines, reach, options.tolerance)
                .into_iter()
                .map(|ring| {
                    let members: BTreeSet<usize> =
                        ring.pieces.iter().map(|&p| pieces[p].0).collect();
                    let first = &entities[*members.first().expect("a ring has pieces")];
                    Other {
                        entities: members,
                        ring,
                        layer,
                        home: &first.home,
                        says: first.says,
                    }
                })
                .collect()
        };
        let closed = rings_of(&pieces, reach);
        let used: BTreeSet<usize> = closed.iter().flat_map(|o| o.entities.clone()).collect();
        // An outline with a small gap is not left out without a word: taken, it
        // stops the import with the gap that is in the way. Dashes are no outline.
        let rest: Vec<_> = pieces
            .iter()
            .copied()
            .filter(|(e, _)| !used.contains(e))
            .collect();
        let nearly = rings_of(&rest, 1.0)
            .into_iter()
            .filter(|o| o.ring.gaps <= 2);
        found.extend(closed);
        found.extend(nearly);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_whether_lines_are_cut_or_mark_or_belong_to_the_page() {
        for (name, meaning) in [
            ("CUT", Says::Cut),
            ("Outline 3 mm", Says::Cut),
            ("Engrave", Says::Mark),
            ("Stitch line", Says::Mark),
            ("ENGRAVE-TEXT", Says::Mark),
            ("ARTWORK", Says::Mark),
            ("score_lines 2", Says::Mark),
            ("Grain", Says::Mark),
            ("Title block", Says::Page),
            ("CENTER", Says::Page),
            ("Dimensions", Says::Page),
            ("Stock", Says::Stock),
            ("Material area", Says::Stock),
            ("Front stitching", Says::Perhaps),
            ("Stitch holder", Says::Perhaps),
            ("Stitch holes", Says::Nothing),
            ("Centre panel", Says::Nothing),
            ("Label", Says::Nothing),
            ("Front", Says::Nothing),
            ("PERIMETER", Says::Nothing),
            ("Pocket", Says::Nothing),
            ("Layer 1", Says::Nothing),
            ("0", Says::Nothing),
            ("", Says::Nothing),
            ("Notebook", Says::Nothing),
            ("Line", Says::Nothing),
        ] {
            assert_eq!(says(name), meaning, "{name:?}");
        }
    }
}
