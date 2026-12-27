//! What a shop charges: free leftovers, score and engraving lines, and a price
//! for each design that adds up to the total.
#![cfg(feature = "search")]
use nestbolt_core::{
    import::Options,
    project::Library,
    quote::{Pricing, for_request},
};

#[test]
fn each_design_and_each_sheet_size_has_its_own_price() {
    let square = |side: u32, extra: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path d="M0 0H{side}V{side}H0Z" fill="none" stroke="red"/>{extra}</svg>"##
        )
    };
    let files = [
        (
            "big.svg".into(),
            square(100, r##"<path d="M10 50H90" fill="none" stroke="blue"/>"##),
        ),
        ("small.svg".into(), square(50, "")),
    ];
    let options = Options {
        engrave_layers: Some(vec!["#0000ff".into()]),
        ..Default::default()
    };
    let library = Library::import(&files, &options).unwrap();
    assert_eq!(library.mark_length("big-1"), 80.0);
    let request = nestbolt_core::project::read_request(serde_json::json!({
        "parts": [{"id": "big-1", "quantity": 1}, {"id": "small-1", "quantity": 2}],
        "sheets": [{"id": "scrap", "width_mm": 120, "height_mm": 120, "count": 1, "use_first": true},
                   {"width_mm": 220, "height_mm": 110}]
    }))
    .unwrap();
    let place = |part: &str, copy: u32, sheet: &str, x: f64| {
        let drawn = library.parts.iter().find(|p| p.id == part).unwrap();
        let [left, bottom, ..] = drawn.bounds_mm;
        serde_json::json!({"part_id": part, "copy_index": copy, "sheet_id": sheet,
            "transform": {"translation": [x + 5.0 - left, 5.0 - bottom], "rotation_radians": 0.0, "mirrored": false}})
    };
    let layout = serde_json::from_value(serde_json::json!({"version": 1, "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": "scrap"}, {"id": "sheet-1", "stock_id": "sheet-type-2"}],
        "placements": [place("big-1", 0, "sheet-0", 5.0), place("small-1", 0, "sheet-1", 0.0),
            place("small-1", 1, "sheet-1", 100.0)]}))
    .unwrap();
    let mut pricing = Pricing {
        sheet_cost: Some(12.0),
        stock_costs: [("scrap".to_owned(), 0.0)].into(),
        cut_speed_mm_per_min: Some(400.0),
        machine_rate_per_hour: Some(60.0),
        setup_cost: 3.0,
        ..Default::default()
    };
    let quote = |pricing: &Pricing| for_request(&request, &library, &layout, pricing).unwrap();

    // 800 mm of cuts take two minutes at one a minute; the scrap is free.
    let cuts_only = quote(&pricing);
    let costs = cuts_only.costs.as_ref().unwrap();
    assert!((costs.net_material_cost - 12.0).abs() < 1e-9);
    assert!((costs.machine_cost - 2.0).abs() < 1e-9);
    assert_eq!(cuts_only.mark_length_mm, 80.0);
    assert!(cuts_only.estimated_mark_seconds.is_none());
    assert!(
        cuts_only
            .to_markdown()
            .contains("not in the time or the cost")
    );

    pricing.mark_speed_mm_per_min = Some(80.0);
    let all = quote(&pricing);
    let costs = all.costs.as_ref().unwrap();
    assert!(all.to_markdown().contains("both together:** 3.0 min"));
    assert!((costs.machine_cost - 3.0).abs() < 1e-9);
    assert_eq!(all.sheets[0].estimated_mark_seconds, Some(60.0));
    assert_eq!(all.sheets[1].mark_length_mm, 0.0);
    // Big: two thirds of the area, so 8, and 1 + 1 minutes; small: 2 + 0.5 each.
    // Setup follows those: 10 to 2 x 2.5.
    let each: Vec<_> = costs
        .parts
        .iter()
        .map(|p| (p.copies, p.cost_each))
        .collect();
    assert_eq!((each[0].0, each[1].0), (1, 2));
    assert!(
        (each[0].1 - 12.0).abs() < 1e-9 && (each[1].1 - 3.0).abs() < 1e-9,
        "{each:?}"
    );
    let sum: f64 = each.iter().map(|(n, cost)| *n as f64 * cost).sum();
    assert!((sum - costs.total_cost).abs() < 1e-9 && (sum - 18.0).abs() < 1e-9);
    assert!(all.to_markdown().contains("| small-1 | 2 | 3.00 | 6.00 |"));

    // Three passes take three times as long to cut, pierces included, but not to mark.
    let once = quote(&Pricing {
        pierce_seconds: 2.0,
        ..pricing.clone()
    });
    let thrice = quote(&Pricing {
        pierce_seconds: 2.0,
        passes: Some(3),
        ..pricing.clone()
    });
    let cut = |q: &nestbolt_core::quote::JobQuote| q.estimated_cut_seconds.unwrap();
    assert!((cut(&thrice) - 3.0 * cut(&once)).abs() < 1e-9);
    assert_eq!(thrice.estimated_mark_seconds, once.estimated_mark_seconds);
    let costs = thrice.costs.as_ref().unwrap();
    let sum: f64 = (costs.parts.iter())
        .map(|p| p.copies as f64 * p.cost_each)
        .sum();
    assert!((sum - costs.total_cost).abs() < 1e-9);
    let none = Pricing {
        passes: Some(0),
        ..pricing.clone()
    };
    assert!(for_request(&request, &library, &layout, &none).is_err());

    // Without the second small part: a sheet and its half minute less to pay before.
    let mut before: nestbolt_validator::job::Layout = layout.clone();
    before.sheets.pop();
    before.placements.truncate(1);
    let mut fewer = request.clone();
    fewer.parts.retain(|p| p.id == "big-1");
    let before = for_request(&fewer, &library, &before, &pricing).unwrap();
    let now = quote(&pricing).since(&before);
    let change = now.change.as_ref().unwrap();
    assert_eq!((change.sheets, change.placed_parts), (1, 2));
    assert!(
        (change.total_cost.unwrap() - 13.0).abs() < 1e-9,
        "{change:?}"
    );
    assert!((change.material_cost.unwrap() - 12.0).abs() < 1e-9);
    assert!(
        now.to_markdown()
            .contains("earlier layout:** +1 sheets, +2 parts, +1.0 min, USD +13.00")
    );

    // Setup alone is shared by piece.
    let setup = quote(&Pricing {
        setup_cost: 9.0,
        ..Default::default()
    });
    let costs = setup.costs.unwrap();
    assert!(costs.parts.iter().all(|p| (p.cost_each - 3.0).abs() < 1e-9));
}

/// Prices by stock id are for the sheets of the new order. Its list can hold them in another order.
#[test]
fn a_change_is_priced_by_the_size_of_the_sheets() {
    use nestbolt_core::quote::for_earlier;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path d="M0 0H100V100H0Z"/></svg>"##;
    let library =
        Library::import(&[("plate.svg".into(), svg.into())], &Options::default()).unwrap();
    // One plate on a sheet of each of these stocks.
    let order = |sheets: &serde_json::Value, on: &[&str]| {
        let request = nestbolt_core::project::read_request(serde_json::json!({
            "parts": [{"id": "plate-1", "quantity": on.len()}], "sheets": sheets}))
        .unwrap();
        let [left, bottom, ..] = library.parts[0].bounds_mm;
        let layout: nestbolt_validator::job::Layout = serde_json::from_value(serde_json::json!({
            "version": 1, "units": "mm",
            "sheets": on.iter().enumerate().map(|(i, stock)| serde_json::json!({"id": format!("sheet-{i}"), "stock_id": stock})).collect::<Vec<_>>(),
            "placements": (0..on.len()).map(|i| serde_json::json!({"part_id": "plate-1", "copy_index": i, "sheet_id": format!("sheet-{i}"),
                "transform": {"translation": [5.0 - left, 5.0 - bottom], "rotation_radians": 0.0, "mirrored": false}})).collect::<Vec<_>>()}))
        .unwrap();
        (request, layout)
    };
    let pricing = |sheet_cost: Option<f64>, costs: &[(&str, f64)]| Pricing {
        sheet_cost,
        stock_costs: costs.iter().map(|(id, c)| (id.to_string(), *c)).collect(),
        ..Default::default()
    };
    let change = |before: (serde_json::Value, &str),
                  now: (serde_json::Value, &[&str]),
                  pricing: &Pricing| {
        let (old, old_layout) = order(&before.0, &[before.1]);
        let (request, layout) = order(&now.0, now.1);
        let earlier = for_earlier(&old, &library, &old_layout, (&request, &library), pricing)?;
        let quote = for_request(&request, &library, &layout, pricing)?.since(&earlier);
        anyhow::Ok(quote.change.unwrap().material_cost.unwrap())
    };

    let full = serde_json::json!({"width_mm": 600, "height_mm": 400});
    let upright = serde_json::json!({"width_mm": 400, "height_mm": 600});
    let left =
        serde_json::json!({"width_mm": 300, "height_mm": 200, "count": 1, "use_first": true});
    let both: &[&str] = &["sheet-type-1", "sheet-type-2"];
    let before = || (serde_json::json!([full]), "sheet-type-1");
    let now = |sheets: serde_json::Value| (sheets, both);
    let near = |found: anyhow::Result<f64>, expected: f64| {
        let found = found.unwrap();
        assert!((found - expected).abs() < 1e-9, "{found}, not {expected}");
    };
    // The only new sheet is a free leftover, wherever it is in the list.
    let (first, second) = (
        pricing(None, &[(both[0], 0.0), (both[1], 60.0)]),
        pricing(None, &[(both[0], 60.0), (both[1], 0.0)]),
    );
    near(
        change(before(), now(serde_json::json!([left, full])), &first),
        0.0,
    );
    near(
        change(before(), now(serde_json::json!([full, left])), &second),
        0.0,
    );
    near(
        change(before(), now(serde_json::json!([left, upright])), &first),
        0.0,
    );
    // The other way round: a full sheet more than the leftover alone.
    let leftover_only = || (serde_json::json!([left]), "sheet-type-1");
    near(
        change(
            leftover_only(),
            now(serde_json::json!([full, left])),
            &second,
        ),
        60.0,
    );
    // One price for every size, and one stock's own.
    near(
        change(
            before(),
            now(serde_json::json!([left, full])),
            &pricing(Some(60.0), &[(both[0], 0.0)]),
        ),
        0.0,
    );
    near(
        change(
            before(),
            now(serde_json::json!([left, full])),
            &pricing(Some(60.0), &[]),
        ),
        60.0,
    );
    // A price by area is for the sheets without one of their own.
    let by_area = Pricing {
        material_cost_per_m2: Some(100.0),
        ..pricing(None, &[(both[0], 0.0)])
    };
    near(
        change(before(), now(serde_json::json!([left, full])), &by_area),
        0.0,
    );

    // A leftover of the full size is told apart by its count, and sheets with names by those.
    let scrap = serde_json::json!({"width_mm": 600, "height_mm": 400, "count": 1});
    near(
        change(before(), now(serde_json::json!([scrap, full])), &first),
        0.0,
    );
    let named =
        |id: &str, width: u32| serde_json::json!({"id": id, "width_mm": width, "height_mm": 400});
    let names: &[&str] = &["birch", "oak"];
    let woods = pricing(None, &[("birch", 40.0), ("oak", 90.0)]);
    let sheets = serde_json::json!([named("birch", 600), named("oak", 600)]);
    near(
        change(
            (serde_json::json!([named("oak", 600)]), "oak"),
            (sheets.clone(), names),
            &woods,
        ),
        40.0,
    );
    // Without a name nobody can tell which of the two it was.
    let error = change(before(), (sheets, names), &woods)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("600 × 400 mm, which has more than one price now"),
        "{error}"
    );

    // A size that is gone has the price for sizes without their own, or none that is known.
    let gone = || (serde_json::json!([named("oak", 500)]), "oak");
    let sheets = || serde_json::json!([named("birch", 300), named("oak", 600)]);
    let error = change(gone(), (sheets(), names), &woods)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("500 × 400 mm, which this request has no more"),
        "{error}"
    );
    let woods = pricing(Some(75.0), &[("birch", 40.0), ("oak", 90.0)]);
    near(change(gone(), (sheets(), names), &woods), 55.0);
    // What is free by its name was free at its earlier size.
    near(
        change(
            gone(),
            (sheets(), names),
            &pricing(Some(38.0), &[("oak", 0.0)]),
        ),
        38.0,
    );
}
