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
