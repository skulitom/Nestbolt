use nestbolt_core::import::{
    ImportEntry, Options, SkipReason, import_dxf, import_svg, inspect_svg,
};

const SVG: &str = r##"<?xml version="1.0"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" viewBox="0 0 100 100">
<style>.cut { fill:none;stroke:#000 } .score {stroke:rgb(255,0,0);fill:none}</style>
<g inkscape:groupmode="layer" inkscape:label="CUT" class="cut"><rect width="20" height="20"/><circle cx="10" cy="10" r="2"/></g>
<g id="score" class="score"><rect x="40" width="8" height="8"/><text x="60">label</text></g>
<g id="BEND" stroke="blue"><rect x="60" width="8" height="8"/></g>
<g id="hidden" style="display:none;stroke:green"><rect x="80" width="8" height="8"/></g>
</svg>"##;

#[test]
fn svg_defaults_and_explicit_filters_preserve_inventory() {
    let r = import_svg(SVG, &Options::default()).unwrap();
    assert_eq!(r.parts.len(), 1);
    assert_eq!(r.parts[0].holes.len(), 1);
    assert_eq!(r.report.selection_mode, "named_cut_layers");
    assert_eq!(
        r.report
            .layers
            .iter()
            .find(|l| l.name == "score")
            .unwrap()
            .entities,
        2
    );
    assert_eq!(
        r.report
            .layers
            .iter()
            .find(|l| l.name == "hidden")
            .unwrap()
            .entities,
        1
    );
    assert!(r.warnings.iter().any(|s| s.contains("BEND")));
    assert!(
        r.warnings
            .iter()
            .any(|s| s.contains("text") && s.contains("convert"))
    );
    let r = import_svg(
        SVG,
        &Options {
            colors: Some(vec!["red".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.parts.len(), 1);
    assert!(r.parts[0].holes.is_empty());
    assert_eq!(r.parts[0].bounds, [40.0, -8.0, 48.0, 0.0]);
    assert_eq!(
        r.report
            .colors
            .iter()
            .find(|c| c.name == "#ff0000")
            .unwrap()
            .selected_entities,
        1
    );
    let e = import_svg(
        SVG,
        &Options {
            layers: Some(vec!["CUT".into()]),
            colors: Some(vec!["red".into()]),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("choose a layer/colour"));
    let e = import_svg(
        SVG,
        &Options {
            layers: Some(vec!["misspelled".into()]),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("unknown layer"));
    assert!(e.to_string().contains("CUT"));
}

#[test]
fn inventory_is_available_for_open_only_drawings() {
    let svg = r#"<svg><g id="cut"><path stroke="red" d="M0 0 L10 10"/></g></svg>"#;
    assert!(import_svg(svg, &Options::default()).is_err());
    let r = inspect_svg(svg, &Options::default()).unwrap();
    assert_eq!(
        r.layers.iter().find(|l| l.name == "cut").unwrap().entities,
        1
    );
    assert_eq!(r.colors[0].name, "#ff0000");
}

#[test]
fn svg_css_specificity_and_use_inheritance_choose_the_right_colour() {
    let svg = r##"<svg width="50mm" viewBox="0 0 50 50"><style>#r {stroke:blue}.x {stroke:red}rect {stroke:green}* {stroke:purple}</style>
        <defs><rect id="symbol" width="10" height="10"/></defs>
        <g id="cut" stroke="purple"><use href="#symbol" x="20"/></g>
        <rect id="r" class="x" width="10" height="10" stroke="black" style="stroke:orange"/>
        </svg>"##;
    let r = import_svg(
        svg,
        &Options {
            colors: Some(vec!["orange".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.parts.len(), 1);
    assert_eq!(r.parts[0].bounds, [0.0, -10.0, 10.0, 0.0]);
    // An element's tag stylesheet rule overrides inherited <use> stroke.
    assert_eq!(
        r.report
            .colors
            .iter()
            .find(|c| c.name == "#008000")
            .unwrap()
            .entities,
        1
    );
    let bad = svg.replace("rect {stroke:green}", "g rect {stroke:green}");
    assert!(
        import_svg(&bad, &Options::default())
            .unwrap_err()
            .to_string()
            .contains("presentation attributes")
    );
}

fn dxf(entities: &str, blocks: &str) -> String {
    dxf_with_layers(
        "0\nLAYER\n2\nCUT\n62\n7\n0\nLAYER\n2\nSCORE\n62\n1\n",
        entities,
        blocks,
    )
}

fn dxf_with_layers(layers: &str, entities: &str, blocks: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n{layers}0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// A LAYER table record. A negative colour turns the layer off, and flag 1
/// freezes it.
fn layer(name: &str, color: i32, flags: u32) -> String {
    format!("0\nLAYER\n2\n{name}\n70\n{flags}\n62\n{color}\n")
}

fn rectangle(layer: &str, [x0, y0, x1, y1]: [f64; 4]) -> String {
    format!(
        "0\nLWPOLYLINE\n8\n{layer}\n90\n4\n70\n1\n10\n{x0}\n20\n{y0}\n10\n{x1}\n20\n{y0}\n10\n{x1}\n20\n{y1}\n10\n{x0}\n20\n{y1}\n"
    )
}

fn listed(layers: &[&str]) -> Options {
    Options {
        layers: Some(layers.iter().map(|&l| l.into()).collect()),
        ..Default::default()
    }
}

fn colour_7() -> Options {
    Options {
        colors: Some(vec!["7".into()]),
        ..Default::default()
    }
}

/// A layer named in `Options::layers` is read even when it is off (negative
/// colour) or frozen (flag 1). Automatic and colour-only selection still skip
/// it.
#[test]
fn listed_off_or_frozen_layer_is_imported() {
    for table in [layer("CUT", -7, 0), layer("CUT", 7, 1)] {
        let text = dxf_with_layers(&table, &rectangle("CUT", [0.0, 0.0, 100.0, 50.0]), "");
        // The list matches the layer table without case sensitivity.
        let r = import_dxf(&text, &listed(&["cut"])).unwrap();
        assert_eq!(r.parts.len(), 1, "{table:?}: {:?}", r.warnings);
        assert_eq!(r.parts[0].bounds, [0.0, 0.0, 100.0, 50.0]);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.report.entries.is_empty(), "{:?}", r.report.entries);
        let cut = r.report.layers.iter().find(|l| l.name == "CUT").unwrap();
        assert_eq!((cut.entities, cut.selected_entities), (1, 1));
        let white = r.report.colors.iter().find(|c| c.name == "aci:7").unwrap();
        assert_eq!(white.selected_entities, 1);
        for options in [Options::default(), colour_7()] {
            let e = import_dxf(&text, &options).unwrap_err().to_string();
            assert!(
                e.contains("ignored 1 LWPOLYLINE on layer \"CUT\": hidden DXF entity or layer"),
                "{table:?}: {e}"
            );
        }
    }
}

/// The 100 x 50 mm part keeps its 20 x 20 mm hole when the hole's layer is off
/// but listed. Not listed, the hole layer is still skipped with a warning.
#[test]
fn listed_hidden_hole_layer_gives_the_part_its_hole() {
    let tables = format!("{}{}", layer("CUT", 7, 0), layer("HOLES", -7, 0));
    let entities = format!(
        "{}{}",
        rectangle("CUT", [0.0, 0.0, 100.0, 50.0]),
        rectangle("HOLES", [10.0, 10.0, 30.0, 30.0])
    );
    let text = dxf_with_layers(&tables, &entities, "");
    let r = import_dxf(&text, &listed(&["CUT", "HOLES"])).unwrap();
    assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
    assert_eq!(r.parts[0].holes.len(), 1, "{:?}", r.warnings);
    let area = r.parts[0].area;
    assert!((area - 4600.0).abs() < 1e-9, "{area}");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(r.report.entries.is_empty(), "{:?}", r.report.entries);
    let holes = r.report.layers.iter().find(|l| l.name == "HOLES").unwrap();
    assert_eq!((holes.entities, holes.selected_entities), (1, 1));
    let white = r.report.colors.iter().find(|c| c.name == "aci:7").unwrap();
    assert_eq!((white.entities, white.selected_entities), (2, 2));
    let warning = "ignored 1 LWPOLYLINE on layer \"HOLES\": hidden DXF entity or layer";
    for options in [listed(&["CUT"]), Options::default(), colour_7()] {
        let r = import_dxf(&text, &options).unwrap();
        assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
        assert!(r.parts[0].holes.is_empty());
        assert!(r.warnings.iter().any(|w| w == warning), "{:?}", r.warnings);
        let holes = r.report.layers.iter().find(|l| l.name == "HOLES").unwrap();
        assert_eq!((holes.entities, holes.selected_entities), (1, 0));
    }
}

/// A listed DXF layer is read even when its name marks bend, extent or
/// construction lines. Automatic and colour-only selection still skip it, and
/// so does SVG import.
#[test]
fn listed_bend_extent_or_construction_layer_is_imported() {
    for name in ["Bend relief cut", "Extents", "CONSTRUCTION 2"] {
        let text = dxf_with_layers(
            &layer(name, 7, 0),
            &rectangle(name, [0.0, 0.0, 10.0, 10.0]),
            "",
        );
        let r = import_dxf(&text, &listed(&[name])).unwrap();
        assert_eq!(r.parts.len(), 1, "{name}: {:?}", r.warnings);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let channel = r.report.layers.iter().find(|l| l.name == name).unwrap();
        assert_eq!((channel.entities, channel.selected_entities), (1, 1));
        for options in [Options::default(), colour_7()] {
            let e = import_dxf(&text, &options).unwrap_err().to_string();
            assert!(
                e.contains(&format!(
                    "ignored 1 LWPOLYLINE on layer {name:?}: bend/extent/construction layer"
                )),
                "{name}: {e}"
            );
        }
    }
    let svg = r#"<svg width="10mm" viewBox="0 0 10 10"><g id="BEND" stroke="black"><rect width="10" height="10"/></g></svg>"#;
    let e = import_svg(svg, &listed(&["BEND"])).unwrap_err().to_string();
    assert!(e.contains("bend/extent/construction layer"), "{e}");
}

/// Listing a layer overrides only that layer's own off or frozen state. An
/// entity hidden on its own (60=1), or inside an INSERT that is hidden on its
/// own or sits on a hidden layer that isn't listed, stays hidden.
#[test]
fn listed_layer_keeps_entities_hidden_on_their_own_or_by_their_insert() {
    let tables = format!(
        "{}{}{}",
        layer("CUT", 7, 0),
        layer("PARTS", -7, 0),
        layer("OFF", -7, 0)
    );
    // A layer-0 circle that takes the INSERT's layer and a circle on CUT.
    let blocks = "0\nBLOCK\n2\nA\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n5\n\
        0\nCIRCLE\n8\nCUT\n10\n0\n20\n20\n40\n5\n0\nENDBLK\n";
    let entities = "0\nCIRCLE\n8\nPARTS\n60\n1\n10\n0\n20\n0\n40\n5\n\
        0\nINSERT\n8\nOFF\n2\nA\n10\n100\n20\n0\n\
        0\nINSERT\n8\nPARTS\n2\nA\n10\n200\n20\n0\n\
        0\nINSERT\n8\nCUT\n60\n1\n2\nA\n10\n300\n20\n0\n";
    let text = dxf_with_layers(&tables, entities, blocks);
    let r = import_dxf(&text, &listed(&["CUT", "PARTS"])).unwrap();
    let mut centers: Vec<_> = r
        .parts
        .iter()
        .map(|p| {
            let nestbolt_core::curves::Segment::Arc { center, .. } = p.outer.segments[0] else {
                panic!("exact circle lost")
            };
            center
        })
        .collect();
    centers.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // Only the INSERT on the listed PARTS layer places its circles.
    assert_eq!(centers, [[200.0, 0.0], [200.0, 20.0]], "{:?}", r.warnings);
    for (count, layer) in [(3, "CUT"), (1, "OFF"), (1, "PARTS")] {
        let warning =
            format!("ignored {count} CIRCLE on layer {layer:?}: hidden DXF entity or layer");
        assert!(r.warnings.contains(&warning), "{warning}: {:?}", r.warnings);
    }
    for (name, entities, selected) in [("CUT", 5, 1), ("PARTS", 3, 1), ("OFF", 2, 0)] {
        let channel = r.report.layers.iter().find(|l| l.name == name).unwrap();
        assert_eq!(
            (channel.entities, channel.selected_entities),
            (entities, selected),
            "{name}"
        );
    }
}

/// An INSERT's hiding reaches entities two block levels down. Block `OUTER`
/// holds an INSERT on the listed, visible `CUT` layer that places block
/// `INNER`'s circle on `CUT`. That circle stays hidden when the INSERT of
/// `OUTER` sits on a hidden layer that isn't listed, is hidden on its own
/// (60=1), or has a negative colour on a layer that isn't listed.
#[test]
fn listed_layer_keeps_entities_hidden_by_an_insert_two_blocks_up() {
    let tables = format!(
        "{}{}{}{}",
        layer("CUT", 7, 0),
        layer("PARTS", -7, 0),
        layer("OFF", -7, 0),
        layer("SPARE", 7, 0)
    );
    let blocks = "0\nBLOCK\n2\nINNER\n10\n0\n20\n0\n0\nCIRCLE\n8\nCUT\n10\n0\n20\n0\n40\n5\n0\nENDBLK\n\
        0\nBLOCK\n2\nOUTER\n10\n0\n20\n0\n0\nINSERT\n8\nCUT\n2\nINNER\n10\n0\n20\n0\n0\nENDBLK\n";
    let entities = "0\nINSERT\n8\nOFF\n2\nOUTER\n10\n100\n20\n0\n\
        0\nINSERT\n8\nPARTS\n2\nOUTER\n10\n200\n20\n0\n\
        0\nINSERT\n8\nCUT\n60\n1\n2\nOUTER\n10\n300\n20\n0\n\
        0\nINSERT\n8\nSPARE\n62\n-7\n2\nOUTER\n10\n400\n20\n0\n";
    let text = dxf_with_layers(&tables, entities, blocks);
    let r = import_dxf(&text, &listed(&["CUT", "PARTS"])).unwrap();
    let centers: Vec<_> = r
        .parts
        .iter()
        .map(|p| {
            let nestbolt_core::curves::Segment::Arc { center, .. } = p.outer.segments[0] else {
                panic!("exact circle lost")
            };
            center
        })
        .collect();
    // Only the INSERT on the listed PARTS layer places the circle.
    assert_eq!(centers, [[200.0, 0.0]], "{:?}", r.warnings);
    let warning = "ignored 3 CIRCLE on layer \"CUT\": hidden DXF entity or layer";
    assert!(r.warnings.iter().any(|w| w == warning), "{:?}", r.warnings);
    // CUT has the hidden top-level INSERT and, under each top-level INSERT,
    // the nested INSERT and its circle.
    for (name, entities, selected) in [("CUT", 9, 1), ("PARTS", 1, 0), ("OFF", 1, 0)] {
        let channel = r.report.layers.iter().find(|l| l.name == name).unwrap();
        assert_eq!(
            (channel.entities, channel.selected_entities),
            (entities, selected),
            "{name}"
        );
    }
}

/// An entity's own negative colour turns its layer off, like the layer
/// table's, so listing the layer reads the entity and lets an INSERT place its
/// block. Not listed, both stay hidden.
#[test]
fn listed_layer_reads_entities_whose_own_colour_is_negative() {
    let tables = format!("{}{}", layer("CUT", 7, 0), layer("HOLES", 7, 0));
    // A layer-0 circle that takes the INSERT's layer.
    let blocks = "0\nBLOCK\n2\nA\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n5\n0\nENDBLK\n";
    // The square hole and the INSERT of the round hole have colour -7.
    let entities = format!(
        "{}{}0\nINSERT\n8\nHOLES\n62\n-7\n2\nA\n10\n50\n20\n25\n",
        rectangle("CUT", [0.0, 0.0, 100.0, 50.0]),
        rectangle("HOLES", [10.0, 10.0, 30.0, 30.0]).replacen(
            "8\nHOLES\n",
            "8\nHOLES\n62\n-7\n",
            1
        ),
    );
    let text = dxf_with_layers(&tables, &entities, blocks);
    let r = import_dxf(&text, &listed(&["CUT", "HOLES"])).unwrap();
    assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
    assert_eq!(r.parts[0].holes.len(), 2, "{:?}", r.warnings);
    assert!(r.parts[0].holes.iter().any(|h| matches!(
        h.segments[0],
        nestbolt_core::curves::Segment::Arc { center, .. } if center == [50.0, 25.0]
    )));
    // The area comes from the flattened round hole, so it's close, not exact.
    let area = r.parts[0].area;
    let expected = 4600.0 - std::f64::consts::PI * 25.0;
    assert!((area - expected).abs() < 0.5, "{area}");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(r.report.entries.is_empty(), "{:?}", r.report.entries);
    let holes = r.report.layers.iter().find(|l| l.name == "HOLES").unwrap();
    assert_eq!((holes.entities, holes.selected_entities), (3, 2));
    for options in [listed(&["CUT"]), Options::default(), colour_7()] {
        let r = import_dxf(&text, &options).unwrap();
        assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
        assert!(r.parts[0].holes.is_empty());
        for kind in ["LWPOLYLINE", "INSERT", "CIRCLE"] {
            let warning =
                format!("ignored 1 {kind} on layer \"HOLES\": hidden DXF entity or layer");
            assert!(r.warnings.contains(&warning), "{warning}: {:?}", r.warnings);
        }
        let holes = r.report.layers.iter().find(|l| l.name == "HOLES").unwrap();
        assert_eq!((holes.entities, holes.selected_entities), (3, 0));
    }
}

/// A hidden model-space entity counts as geometry in the inventory whatever its
/// kind, as a hidden POLYLINE and a hidden SVG element already did. Reading it
/// for the count adds no warning and fails nothing; a chosen layer reads it
/// for real.
#[test]
fn hidden_dxf_geometry_stays_in_the_layer_inventory() {
    let tables = format!("{}{}", layer("CUT", 7, 0), layer("OFF", -7, 0));
    let hidden = [
        "0\nLINE\n8\nOFF\n10\n0\n20\n0\n11\n10\n21\n0\n",
        "0\nCIRCLE\n8\nOFF\n10\n0\n20\n0\n40\n5\n",
        "0\nARC\n8\nOFF\n10\n0\n20\n0\n40\n5\n50\n0\n51\n90\n",
        "0\nELLIPSE\n8\nOFF\n10\n0\n20\n0\n11\n10\n21\n0\n40\n0.5\n",
        // A polyline width warns only once its layer is read.
        "0\nLWPOLYLINE\n8\nOFF\n90\n2\n43\n2\n10\n0\n20\n0\n10\n10\n20\n0\n",
        "0\nPOLYLINE\n8\nOFF\n66\n1\n0\nVERTEX\n8\nOFF\n10\n0\n20\n0\n\
         0\nVERTEX\n8\nOFF\n10\n10\n20\n0\n0\nSEQEND\n8\nOFF\n",
        // Unreadable geometry stays in the inventory and fails only once read.
        "0\nLINE\n8\nOFF\n10\n0\n20\n0\n",
        // Neither text nor paper-space entities are geometry.
        "0\nTEXT\n8\nOFF\n10\n0\n20\n0\n40\n2\n1\nlabel\n",
        "0\nLINE\n8\nOFF\n67\n1\n10\n0\n20\n0\n11\n10\n21\n0\n",
    ];
    let entities = format!(
        "{}{}",
        rectangle("CUT", [0.0, 0.0, 100.0, 50.0]),
        hidden.concat()
    );
    let text = dxf_with_layers(&tables, &entities, "");
    for options in [Options::default(), listed(&["CUT"]), colour_7()] {
        let r = import_dxf(&text, &options).unwrap();
        assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
        let off = r.report.layers.iter().find(|l| l.name == "OFF").unwrap();
        assert_eq!(
            (off.entities, off.geometry_entities, off.selected_entities),
            (9, 7, 0)
        );
        let warning = "ignored 2 LINE on layer \"OFF\": hidden DXF entity or layer";
        assert!(r.warnings.iter().any(|w| w == warning), "{:?}", r.warnings);
        let warning =
            "ignored 1 LINE on layer \"OFF\": paper-space entity; move cut outlines to model space";
        assert!(r.warnings.iter().any(|w| w == warning), "{:?}", r.warnings);
        assert!(
            !r.warnings.iter().any(|w| w.contains("widths ignored")),
            "{:?}",
            r.warnings
        );
    }
    let e = import_dxf(&text, &listed(&["CUT", "OFF"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("LINE without endpoints"), "{e}");
    let svg = inspect_svg(SVG, &Options::default()).unwrap();
    let group = svg.layers.iter().find(|l| l.name == "hidden").unwrap();
    assert_eq!((group.entities, group.geometry_entities), (1, 1));
}

#[test]
fn fit_point_spline_diagnostics_follow_layer_selection() {
    let tables = format!("{}{}", layer("CUT", 7, 0), layer("OFF", -7, 0));
    let cut = rectangle("CUT", [0.0, 0.0, 10.0, 10.0]);
    let spline = "0\nSPLINE\n8\nOFF\n11\n20\n21\n0\n11\n30\n21\n0\n11\n30\n21\n10\n11\n20\n21\n0\n";
    let selected = listed(&["CUT", "OFF"]);
    for extra in ["", "11\n40\n"] {
        let text = dxf_with_layers(&tables, &format!("{cut}{spline}{extra}"), "");
        let hidden = import_dxf(&text, &Options::default()).unwrap();
        assert_eq!(hidden.parts.len(), 1);
        let off = hidden
            .report
            .layers
            .iter()
            .find(|l| l.name == "OFF")
            .unwrap();
        assert_eq!((off.geometry_entities, off.selected_entities), (1, 0));
        let read = import_dxf(&text, &selected);
        if extra.is_empty() {
            assert_eq!(read.unwrap().parts.len(), 2);
        } else {
            assert!(
                read.unwrap_err()
                    .to_string()
                    .contains("paired X and Y coordinates")
            );
        }
    }
}

#[test]
fn dxf_layer_and_color_inherit_through_blocks_with_base_points() {
    let blocks = "0\nBLOCK\n2\nA\n10\n10\n20\n20\n0\nCIRCLE\n8\n0\n62\n0\n10\n12\n20\n23\n40\n2\n0\nENDBLK\n";
    let entities = "0\nINSERT\n8\nCUT\n62\n1\n2\nA\n10\n100\n20\n200\n0\nCIRCLE\n8\nSCORE\n10\n20\n20\n20\n40\n1\n0\nTEXT\n8\nSCORE\n1\nlabel\n";
    let text = dxf(entities, blocks);
    let r = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(r.parts.len(), 1);
    let nestbolt_core::curves::Segment::Arc { center, radii, .. } = r.parts[0].outer.segments[0]
    else {
        panic!("exact circle lost")
    };
    assert_eq!(center, [102.0, 203.0]);
    assert_eq!(radii, [2.0, 2.0]);
    assert_eq!(
        r.report
            .layers
            .iter()
            .find(|l| l.name == "CUT")
            .unwrap()
            .entities,
        2
    );
    assert_eq!(
        r.report
            .colors
            .iter()
            .find(|c| c.name == "aci:1")
            .unwrap()
            .entities,
        4
    );
    let r = import_dxf(
        &text,
        &Options {
            colors: Some(vec!["1".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.parts.len(), 2);
    let r = import_dxf(
        &text,
        &Options {
            layers: Some(vec!["score".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    let nestbolt_core::curves::Segment::Arc { center, .. } = r.parts[0].outer.segments[0] else {
        panic!("exact circle lost")
    };
    assert_eq!(center, [20.0, 20.0]);
}

#[test]
fn insert_extrusion_mirrors_its_position_after_local_scale_and_rotation() {
    let blocks =
        "0\nBLOCK\n2\nA\n10\n10\n20\n20\n0\nCIRCLE\n8\n0\n10\n12\n20\n23\n40\n2\n0\nENDBLK\n";
    let entity = "0\nINSERT\n8\nCUT\n2\nA\n10\n100\n20\n200\n41\n2\n42\n2\n50\n90\n210\n0\n220\n0\n230\n-1\n";
    let r = import_dxf(&dxf(entity, blocks), &Options::default()).unwrap();
    let nestbolt_core::curves::Segment::Arc { center, radii, .. } = r.parts[0].outer.segments[0]
    else {
        panic!("exact circle lost")
    };
    assert_eq!(center, [-94.0, 204.0]);
    assert_eq!(radii, [4.0, 4.0]);
    for (a, b) in r.parts[0].bounds.iter().zip([-98.0, 200.0, -90.0, 208.0]) {
        assert!((a - b).abs() <= 0.005, "{:?}", r.parts[0].bounds);
    }
}

/// A paper-space INSERT places its block in paper space too, as GDAL reports
/// it, so neither the INSERT nor the block's entities are cut.
#[test]
fn paper_space_insert_ignores_its_block() {
    let blocks = "0\nBLOCK\n2\nA\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n5\n0\nENDBLK\n";
    let entities =
        "0\nINSERT\n8\nCUT\n2\nA\n10\n20\n20\n0\n0\nINSERT\n8\nCUT\n67\n1\n2\nA\n10\n50\n20\n0\n";
    let r = import_dxf(&dxf(entities, blocks), &Options::default()).unwrap();
    assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
    let nestbolt_core::curves::Segment::Arc { center, .. } = r.parts[0].outer.segments[0] else {
        panic!("exact circle lost")
    };
    assert_eq!(center, [20.0, 0.0]);
    for kind in ["INSERT", "CIRCLE"] {
        let warning = format!(
            "ignored 1 {kind} on layer \"CUT\": paper-space entity; move cut outlines to model space"
        );
        assert!(r.warnings.contains(&warning), "{:?}", r.warnings);
    }
    let cut = r.report.layers.iter().find(|l| l.name == "CUT").unwrap();
    assert_eq!((cut.entities, cut.selected_entities), (4, 1));
}

/// Paper space takes precedence over hiding and non-cut kinds, including block
/// children placed by a paper-space INSERT. Model-space reasons and the layer
/// inventory stay unchanged.
#[test]
fn paper_space_reason_precedes_hidden_and_not_cut_geometry() {
    let blocks = "0\nBLOCK\n2\nNOTES\n10\n0\n20\n0\n\
        0\nTEXT\n8\n0\n10\n10\n20\n10\n40\n2\n1\nblock note\n\
        0\nCIRCLE\n8\n0\n60\n1\n10\n20\n20\n20\n40\n5\n0\nENDBLK\n";
    let entities = format!(
        "{}\
        0\nCIRCLE\n8\nCUT\n67\n1\n60\n1\n10\n20\n20\n20\n40\n5\n\
        0\nTEXT\n8\nCUT\n67\n1\n10\n10\n20\n10\n40\n2\n1\npaper note\n\
        0\nCIRCLE\n8\nCUT\n60\n1\n10\n20\n20\n20\n40\n5\n\
        0\nTEXT\n8\nCUT\n10\n10\n20\n10\n40\n2\n1\nmodel note\n\
        0\nINSERT\n8\nCUT\n67\n1\n2\nNOTES\n10\n0\n20\n0\n",
        rectangle("CUT", [0.0, 0.0, 100.0, 50.0])
    );
    let text = dxf_with_layers(&layer("CUT", 7, 0), &entities, blocks);
    let r = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(r.parts.len(), 1, "{:?}", r.warnings);
    assert_eq!(r.parts[0].bounds, [0.0, 0.0, 100.0, 50.0]);
    assert!(r.parts[0].holes.is_empty());
    let cut = r.report.layers.iter().find(|l| l.name == "CUT").unwrap();
    assert_eq!(
        (cut.entities, cut.geometry_entities, cut.selected_entities),
        (8, 2, 1)
    );
    let skipped: Vec<_> = r
        .report
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ImportEntry::Skipped {
                source,
                reason,
                count,
            } => Some((
                source.layer.as_str(),
                source.entity.as_str(),
                *reason,
                *count,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        skipped,
        [
            ("CUT", "CIRCLE", SkipReason::Hidden, 1),
            ("CUT", "CIRCLE", SkipReason::PaperSpace, 2),
            ("CUT", "INSERT", SkipReason::PaperSpace, 1),
            ("CUT", "TEXT", SkipReason::NotCutGeometry, 1),
            ("CUT", "TEXT", SkipReason::PaperSpace, 2),
        ]
    );
    for (kind, count) in [("CIRCLE", 2), ("TEXT", 2), ("INSERT", 1)] {
        let warning = format!(
            "ignored {count} {kind} on layer \"CUT\": paper-space entity; move cut outlines to model space"
        );
        assert!(r.warnings.contains(&warning), "{:?}", r.warnings);
    }
}

/// A MINSERT places a copy of its block at every row and column, spaced along
/// its rotated axes without scaling, as in ezdxf's `Insert.multi_insert` and
/// GDAL's `additional-entities.dxf` test. A count of 0 reads as 1, and a
/// spacing of 0 keeps one copy along its axis.
#[test]
fn minsert_places_a_copy_at_every_grid_position() {
    let blocks = "0\nBLOCK\n2\nA\n10\n0\n20\n0\n0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n5\n0\nENDBLK\n";
    // 3 columns 30 apart and 2 rows 40 apart, turned 90 degrees: columns run
    // along +Y and rows along -X.
    let grid = "0\nINSERT\n8\nCUT\n2\nA\n10\n100\n20\n50\n41\n2\n42\n2\n50\n90\n\
        70\n3\n71\n2\n44\n30\n45\n40\n";
    // No columns, and 3 rows with no spacing between them: one copy.
    let single = "0\nINSERT\n8\nCUT\n2\nA\n10\n300\n20\n0\n70\n0\n71\n3\n44\n30\n45\n0\n";
    let r = import_dxf(
        &dxf(&format!("{grid}{single}"), blocks),
        &Options::default(),
    )
    .unwrap();
    let circles: Vec<_> = r
        .parts
        .iter()
        .map(|p| {
            let nestbolt_core::curves::Segment::Arc { center, radii, .. } = p.outer.segments[0]
            else {
                panic!("exact circle lost")
            };
            (center, radii[0])
        })
        .collect();
    let expected = [
        ([100.0, 50.0], 10.0),
        ([100.0, 80.0], 10.0),
        ([100.0, 110.0], 10.0),
        ([60.0, 50.0], 10.0),
        ([60.0, 80.0], 10.0),
        ([60.0, 110.0], 10.0),
        ([300.0, 0.0], 5.0),
    ];
    assert_eq!(circles.len(), expected.len(), "{:?}", r.warnings);
    for (center, radius) in expected {
        assert!(
            circles
                .iter()
                .any(|(c, rad)| (c[0] - center[0]).abs() < 1e-9
                    && (c[1] - center[1]).abs() < 1e-9
                    && (rad - radius).abs() < 1e-9),
            "{center:?} missing from {circles:?}"
        );
    }
    let cut = r.report.layers.iter().find(|l| l.name == "CUT").unwrap();
    assert_eq!(cut.entities, 2 + expected.len());
}

#[test]
fn malformed_polyline_has_a_reexport_fix() {
    let entity = "0\nPOLYLINE\n8\nCUT\n70\n1\n0\nVERTEX\n10\n0\n20\n0\n";
    assert!(
        import_dxf(&dxf(entity, ""), &Options::default())
            .unwrap_err()
            .to_string()
            .contains("re-export")
    );
}

/// LightBurn's "Convert Arcs to Lines" export ends only some of its polylines with SEQEND.
#[test]
fn polylines_without_seqend_read_like_finished_ones() {
    let square = |x: f64, size: f64| {
        let corners = [[x, 0.0], [x + size, 0.0], [x + size, size], [x, size]];
        corners.iter().fold(
            String::from("0\nPOLYLINE\n8\nCUT\n70\n1\n"),
            |all, [x, y]| all + &format!("0\nVERTEX\n8\nCUT\n10\n{x}\n20\n{y}\n"),
        )
    };
    let circle = "0\nCIRCLE\n8\nCUT\n10\n5\n20\n5\n40\n3\n";
    let drawing = |end: &str| {
        let entities = [
            square(0.0, 10.0),
            square(20.0, 30.0),
            circle.into(),
            square(60.0, 5.0),
        ];
        entities
            .map(|e| if e == circle { e } else { e + end })
            .concat()
    };
    let read = |end: &str| import_dxf(&dxf(&drawing(end), ""), &Options::default()).unwrap();
    let (open, ended) = (read(""), read("0\nSEQEND\n8\nCUT\n"));
    assert_eq!((open.parts.len(), open.parts[0].holes.len()), (3, 1));
    assert_eq!(
        serde_json::to_value(&open.parts).unwrap(),
        serde_json::to_value(&ended.parts).unwrap()
    );
    assert_eq!(open.warnings, ended.warnings);

    // A file that breaks off, at any letter, can lack corners. It is never read as a smaller part.
    let whole = dxf(&drawing(""), "");
    let finished = dxf(&drawing("0\nSEQEND\n8\nCUT\n"), "");
    for (text, last) in [(&whole, "0\nENDSEC"), (&finished, "EQEND\n8")] {
        let polyline = text.rfind("POLYLINE").unwrap() + "POLYLINE".len();
        for end in polyline..text.rfind(last).unwrap() {
            assert!(
                import_dxf(&text[..end], &Options::default()).is_err(),
                "{:?}",
                &text[polyline..end]
            );
        }
    }
    // Nor are corners that stand behind something else in the middle of a polyline.
    let corner = "0\nVERTEX\n8\nCUT\n10\n50\n20\n0\n";
    let line = "0\nLINE\n8\nCUT\n10\n0\n20\n0\n11\n9\n21\n0\n";
    for strange in ["0\nVertex\n10\n50\n20\n9\n", "0\nFOO\n", line] {
        let broken = whole.replacen(corner, &format!("{corner}{strange}"), 1);
        assert_ne!(broken, whole);
        let e = import_dxf(&broken, &Options::default())
            .unwrap_err()
            .to_string();
        assert!(e.contains("missing its SEQEND"), "{strange}: {e}");
    }
}

#[test]
fn incomplete_polyline_in_paper_block_keeps_model_geometry() {
    let block = "0\nBLOCK\n2\nPAGE\n0\nPOLYLINE\n8\n0\n0\nVERTEX\n10\n12\n20\n5\n0\nENDBLK\n";
    let entities = "0\nCIRCLE\n8\nCUT\n10\n5\n20\n5\n40\n3\n0\nINSERT\n8\nLAYOUT\n67\n1\n2\nPAGE\n";
    let import = import_dxf(&dxf(entities, block), &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1);
    assert!(
        import
            .warnings
            .iter()
            .any(|w| w.contains("POLYLINE") && w.contains("paper-space"))
    );
}

#[test]
#[cfg(feature = "search")]
fn drawings_with_different_cut_layers_import_together() {
    use nestbolt_core::project::Library;
    let drawing = |layer: &str| {
        let shape = |layer: &str, x: u32| {
            format!(r#"<g id="{layer}"><rect x="{x}" width="10" height="20"/></g>"#)
        };
        let shapes = shape(layer, 0) + &shape("NOTES", 30);
        format!(r#"<svg width="50mm" height="50mm" viewBox="0 0 50 50">{shapes}</svg>"#)
    };
    let files = [("side.svg", "CUT"), ("leftover.svg", "Outline")]
        .map(|(name, layer)| (name.to_owned(), drawing(layer)));
    let import = |layers: &[&str]| {
        let options = Options {
            layers: Some(layers.iter().map(|l| l.to_string()).collect()),
            ..Default::default()
        };
        Library::import(&files, &options).map_err(|e| format!("{e:#}"))
    };
    let library = import(&["cut", "OUTLINE"]).unwrap();
    let ids: Vec<_> = library.parts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["side-1", "leftover-1"]);
    let told = |w: &str| library.warnings.iter().any(|x| x == w);
    assert!(told(
        r#"side.svg: has no layer ["OUTLINE"]; its cut outlines are from ["cut"] only"#
    ));
    // A layer that no drawing has is still refused, and so is a drawing with none of them.
    let error = import(&["CUT", "Outline", "misspelled"]).unwrap_err();
    assert!(error.contains("unknown layer \"misspelled\""), "{error}");
    let error = import(&["CUT"]).unwrap_err();
    assert!(
        error.contains("leftover.svg") && error.contains("unknown layer"),
        "{error}"
    );
}

fn plates(entities: &[(&str, [f64; 4])]) -> String {
    let entities: String = entities.iter().map(|&(l, r)| rectangle(l, r)).collect();
    dxf_with_layers("", &entities, "")
}

fn line(layer: &str, [x0, y0, x1, y1]: [f64; 4]) -> String {
    format!("0\nLINE\n8\n{layer}\n10\n{x0}\n20\n{y0}\n11\n{x1}\n21\n{y1}\n")
}

/// The holes, their layers, and the layers that parts are drawn on too.
fn other_holes(text: &str, options: &Options) -> Option<(usize, String, String)> {
    let report = import_dxf(text, options).unwrap().report;
    let found = report.holes_from_other_layers?;
    Some((found.holes, found.layers.join(","), found.shared.join(",")))
}

const PLATE: [f64; 4] = [0.0, 0.0, 120.0, 80.0];
const FRAME: [f64; 4] = [10.0, 10.0, 35.0, 30.0];

/// A closed engraving frame is cut out of the plate when no layer name settles
/// what is cut. That stays, since the outlines can as well be holes, but the
/// import has to say it.
#[test]
fn holes_from_other_layers_are_named_when_no_layer_name_settles_the_cut() {
    let automatic = Options::default();
    let some = |n, layers: &str, shared: &str| Some((n, layers.to_owned(), shared.to_owned()));
    let text = plates(&[
        ("切割", PLATE),
        ("切割", [100.0, 60.0, 110.0, 70.0]),
        ("雕刻", FRAME),
    ]);
    let import = import_dxf(&text, &automatic).unwrap();
    assert_eq!(import.parts[0].holes.len(), 2);
    assert_eq!(
        import.report.notes(),
        [
            "1 closed outline on layer \"雕刻\" is cut out of parts drawn on another layer. No layer name settles which lines are cut, so every closed outline is. If these are engraving or pockets, choose their layer for engraving (--engrave-layers, or engrave_layers in MCP). If parts are drawn inside a frame, choose the layers to cut"
        ]
    );
    // Each import message still has its entry, and the note is not one of them.
    assert_eq!(import.warnings.len(), import.report.entries.len());

    let many: Vec<String> = (0..10).map(|i| format!("L{i}")).collect();
    let mut entities = vec![("0", PLATE)];
    for (i, name) in many.iter().enumerate() {
        let x = 5.0 + 11.0 * i as f64;
        entities.push((name, [x, 10.0, x + 8.0, 20.0]));
    }
    let import = import_dxf(&plates(&entities), &automatic).unwrap();
    let note = &import.report.notes()[0];
    assert!(
        note.starts_with("10 closed outlines on layers \"L0\", ")
            && note.contains("\"L7\" and 2 more are cut out")
    );

    // One layer, whatever its case, and names that say hole need no question,
    // but `whole` is no hole and engraving stays engraving.
    for quiet in ["Plate", "HOLES", "hole2", "INNER_CONTOUR"] {
        assert_eq!(
            other_holes(&plates(&[("plate", PLATE), (quiet, FRAME)]), &automatic),
            None,
            "{quiet}"
        );
    }
    for asked in [
        "ENGRAVE_INSIDE",
        "Pocket inner",
        "whole plate engraving",
        "2",
    ] {
        assert_eq!(
            other_holes(&plates(&[("plate", PLATE), (asked, FRAME)]), &automatic),
            some(1, asked, "")
        );
    }
    // Nor does a drawing whose names settle the cut, a choice by hand, or a sheet.
    assert_eq!(
        other_holes(&plates(&[("CUT", PLATE), ("雕刻", FRAME)]), &automatic),
        None
    );
    assert_eq!(other_holes(&text, &listed(&["切割", "雕刻"])), None);
    assert_eq!(
        other_holes(&plates(&[("SHEET", PLATE), ("PLATE", FRAME)]), &automatic),
        None
    );

    // What the note advises keeps the frame on the plate.
    let engraved = Options {
        engrave_layers: Some(vec!["雕刻".into()]),
        ..Default::default()
    };
    let import = import_dxf(&text, &engraved).unwrap();
    assert_eq!((import.parts.len(), import.parts[0].holes.len()), (1, 1));
    assert!(import.parts[0].artwork.is_some() && import.report.notes().is_empty());
}

/// Engraving a whole layer must not take a part, or a piece of its outline, with it.
#[test]
fn a_layer_that_parts_are_drawn_on_too_is_not_offered_for_engraving() {
    let automatic = Options::default();
    let some = |n, layers: &str, shared: &str| Some((n, layers.to_owned(), shared.to_owned()));
    // A second plate on the frame's layer.
    let second = [200.0, 0.0, 300.0, 80.0];
    let text = plates(&[
        ("1", PLATE),
        ("2", FRAME),
        ("2", second),
        ("1", [240.0, 30.0, 250.0, 40.0]),
    ]);
    assert_eq!(other_holes(&text, &automatic), some(2, "1,2", "1,2"));
    let note = &import_dxf(&text, &automatic).unwrap().report.notes()[0];
    assert!(note.contains("give them a layer of their own in the drawing, since parts are drawn on layers \"1\", \"2\" too"));
    // The second plate's outline crosses itself, so the plate is skipped: it is still drawn there.
    let bow = "0\nLWPOLYLINE\n8\n2\n90\n4\n70\n1\n10\n200\n20\n0\n10\n300\n20\n70\n10\n300\n20\n0\n10\n200\n20\n80\n";
    let crossed = rectangle("1", PLATE) + &rectangle("2", FRAME) + bow;
    assert_eq!(
        other_holes(&dxf_with_layers("", &crossed, ""), &automatic),
        some(1, "2", "2")
    );
    // One side of the plate is drawn on the frame's layer.
    let [x0, y0, x1, y1] = PLATE;
    let side = |layer: &str| {
        line("1", [x0, y0, x1, y0])
            + &line("1", [x1, y0, x1, y1])
            + &line("1", [x1, y1, x0, y1])
            + &line(layer, [x0, y1, x0, y0])
            + &rectangle("2", FRAME)
    };
    assert_eq!(
        other_holes(&dxf_with_layers("", &side("2"), ""), &automatic),
        some(1, "2", "2")
    );
    assert_eq!(
        other_holes(&dxf_with_layers("", &side("1"), ""), &automatic),
        some(1, "2", "")
    );
    // The same side, short of its corners by a gap that Close gaps joins.
    let gapped = side("2").replace(
        &line("2", [x0, y1, x0, y0]),
        &line("2", [x0, y1 - 0.3, x0, y0 + 0.3]),
    );
    let close = Options {
        close_gaps_mm: Some(0.5),
        ..Default::default()
    };
    let gapped = dxf_with_layers("", &gapped, "");
    assert_eq!(import_dxf(&gapped, &close).unwrap().parts.len(), 1);
    assert_eq!(other_holes(&gapped, &close), some(1, "2", "2"));
    // A line on layer 1 doubles a stretch of the plate's edge, so the outline is read as layer 1's.
    let doubled =
        line("1", [20.0, 0.0, 60.0, 0.0]) + &rectangle("2", PLATE) + &rectangle("2", FRAME);
    assert_eq!(
        other_holes(&dxf_with_layers("", &doubled, ""), &automatic),
        some(1, "2", "2")
    );
    // The tenth layer with a hole draws a plate too.
    let names: Vec<String> = (0..10).map(|i| format!("L{i}")).collect();
    let mut entities = vec![("0", PLATE), ("L9", second)];
    for (i, name) in names.iter().enumerate() {
        let x = 5.0 + 11.0 * i as f64;
        entities.push((name, [x, 10.0, x + 8.0, 20.0]));
    }
    let (holes, _, shared) = other_holes(&plates(&entities), &automatic).unwrap();
    assert_eq!((holes, shared.as_str()), (10, "L9"));
    // The inner line of a double frame is a loose piece as the import reads it, and still engraving.
    let double = plates(&[("1", PLATE), ("2", FRAME), ("2", [12.0, 12.0, 33.0, 28.0])]);
    assert_eq!(import_dxf(&double, &automatic).unwrap().parts.len(), 2);
    assert_eq!(other_holes(&double, &automatic), some(1, "2", ""));
}

/// A rectangle with a DXF colour number of its own.
fn coloured(layer: &str, aci: u8, sides: [f64; 4]) -> String {
    let on = format!("8\n{layer}\n");
    rectangle(layer, sides).replacen(&on, &format!("{on}62\n{aci}\n"), 1)
}

/// Each colour that broke parts up: its outlines, its other holes, and whether parts are drawn in it.
fn splits(entities: &[String], options: &Options) -> Vec<(String, usize, usize, bool)> {
    let text = dxf_with_layers("", &entities.concat(), "");
    let report = import_dxf(&text, options).unwrap().report;
    (report.splitting_colors.into_iter())
        .map(|c| (c.color, c.outlines, c.holes, c.shared))
        .collect()
}

/// Marking on the layer of the cuts that only its colour tells apart: a square
/// around the holes of a flange was cut out, and the holes became parts.
#[test]
fn an_outline_in_another_colour_that_breaks_a_part_up_is_named() {
    const HOLE: [f64; 4] = [15.0, 15.0, 20.0, 20.0];
    const CORNER: [f64; 4] = [100.0, 60.0, 110.0, 70.0];
    let automatic = Options::default();
    let split = |holes, shared| vec![("aci:1".to_owned(), 1, holes, shared)];
    let plate = || rectangle("0", PLATE);
    let red = |sides| coloured("0", 1, sides);
    let marked = [plate(), red(FRAME), rectangle("0", HOLE)];

    let text = dxf_with_layers("", &marked.concat(), "");
    let import = import_dxf(&text, &automatic).unwrap();
    // What is cut stays as it was.
    assert_eq!((import.parts.len(), import.parts[0].holes.len()), (2, 1));
    assert_eq!(
        import.report.notes(),
        [
            "1 closed outline in colour aci:1 is cut out of a part drawn in another colour, and the shapes inside it became separate parts. If this is marking or engraving, choose its colour for engraving (--engrave-layers, or engrave_layers in MCP). If parts are drawn inside a frame, choose the colours to cut"
        ]
    );
    assert_eq!(import.report.splitting_colors[0].rgb, "#ff0000");
    // What the note advises keeps the plate whole, with its hole.
    let engraved = Options {
        engrave_layers: Some(vec!["aci:1".into()]),
        ..Default::default()
    };
    let import = import_dxf(&text, &engraved).unwrap();
    assert_eq!((import.parts.len(), import.parts[0].holes.len()), (1, 1));
    assert!(import.parts[0].artwork.is_some() && import.report.notes().is_empty());

    // A layer's name, or a choice of layers, says nothing about its colours.
    let on_cut = [
        rectangle("CUT", PLATE),
        coloured("CUT", 1, FRAME),
        rectangle("CUT", HOLE),
    ];
    assert_eq!(splits(&on_cut, &automatic), split(0, false));
    assert_eq!(splits(&marked, &listed(&["0"])), split(0, false));
    // A choice of colours does.
    let colors = Options {
        colors: Some(vec!["1".into(), "7".into()]),
        ..Default::default()
    };
    assert_eq!(splits(&marked, &colors), []);

    // Plain holes in a colour of their own are ordinary, and only count beside such an outline.
    assert_eq!(splits(&[plate(), red(FRAME), red(CORNER)], &automatic), []);
    let beside = [marked.concat(), red(CORNER)];
    assert_eq!(splits(&beside, &automatic), split(1, false));
    // Nor is a part in a hole of the plate's own colour a question, however that is written.
    assert_eq!(
        splits(&[plate(), rectangle("0", FRAME), red(HOLE)], &automatic),
        []
    );
    let rgb = red(FRAME).replacen("62\n1\n", "420\n16711680\n", 1);
    assert_eq!(
        splits(&[red(PLATE), rgb.clone(), red(HOLE)], &automatic),
        []
    );
    // Nor are the holes of a sheet, or an SVG drawing.
    let sheet = [
        rectangle("SHEET", PLATE),
        coloured("SHEET", 1, FRAME),
        rectangle("SHEET", HOLE),
    ];
    assert_eq!(splits(&sheet, &automatic), []);
    let svg = r##"<svg width="120mm" height="80mm" viewBox="0 0 120 80" fill="none" stroke="#000"><path d="M0 0h120v80h-120z"/><path stroke="#f00" d="M10 10h25v20h-25z"/><path d="M15 15h5v5h-5z"/></svg>"##;
    let import = import_svg(svg, &automatic).unwrap();
    assert!(import.parts.len() == 2 && import.report.splitting_colors.is_empty());
    // Many colours are not named one by one.
    let many: Vec<String> = (0..10u8)
        .flat_map(|i| {
            let x = 5.0 + 11.0 * f64::from(i);
            [
                coloured("0", 30 + i, [x, 10.0, x + 8.0, 20.0]),
                rectangle("0", [x + 2.0, 12.0, x + 4.0, 14.0]),
            ]
        })
        .chain([plate()])
        .collect();
    let import = import_dxf(&dxf_with_layers("", &many.concat(), ""), &automatic).unwrap();
    let notes = import.report.notes();
    assert_eq!((import.report.splitting_colors.len(), notes.len()), (10, 9));
    assert!(notes[8].starts_with("closed outlines in 2 more colours are cut out"));
    // On a layer of its own the layer is asked about, and not the colour too.
    let layers = [plate(), coloured("MARK", 1, FRAME), rectangle("0", HOLE)];
    assert_eq!(splits(&layers, &automatic), []);
    assert_eq!(
        other_holes(&dxf_with_layers("", &layers.concat(), ""), &automatic),
        Some((1, "MARK".into(), String::new()))
    );

    // Engraving all that is red must not take a part with it, or one side of the plate. With an
    // automatic selection, the import asks about the outline without its colour then.
    let chosen = listed(&["0"]);
    let second = [marked.concat(), red([200.0, 0.0, 300.0, 80.0])];
    assert_eq!(splits(&second, &chosen), split(0, true));
    assert_eq!(splits(&second, &automatic), []);
    // Nor with one that is red by its number, when the outline is so by its value: the value names both.
    let by_value = [
        plate(),
        rgb.clone(),
        rectangle("0", HOLE),
        red(CORNER),
        red([200.0, 0.0, 300.0, 80.0]),
    ];
    let value = |shared| vec![("#ff0000".to_owned(), 1, 1, shared)];
    assert_eq!(splits(&by_value, &chosen), value(true));
    assert_eq!(splits(&by_value[..4], &automatic), value(false));
    let [x0, y0, x1, y1] = PLATE;
    let side = |tail: &str| {
        let red_side = line("0", [x0, y1, x0, y0]).replacen("8\n0\n", tail, 1);
        let black = line("0", [x0, y0, x1, y0])
            + &line("0", [x1, y0, x1, y1])
            + &line("0", [x1, y1, x0, y1]);
        [black, red_side, red(FRAME), rectangle("0", HOLE)]
    };
    assert_eq!(splits(&side("8\n0\n62\n1\n"), &chosen), split(0, true));
    assert_eq!(splits(&side("8\n0\n"), &automatic), split(0, false));
}
