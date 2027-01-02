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

    // Without a cutting speed the cuts are neither timed nor priced, and the quote says so.
    // The pierces' time stands on its own line only, never as the time of the job.
    let mut one_cut = request.clone();
    one_cut.keep = Some(layout.clone());
    one_cut.cut_sheets = ["sheet-0".to_owned()].into();
    let no_speed = |machine_rate_per_hour, pierce_seconds| {
        let pricing = Pricing {
            cut_speed_mm_per_min: None,
            machine_rate_per_hour,
            pierce_seconds,
            ..pricing.clone()
        };
        let quote = for_request(&one_cut, &library, &layout, &pricing).unwrap();
        quote.clone().since(&quote)
    };
    let unsaid =
        "The cut length is not in the time or the cost. Give the cutting speed to count it.";
    for pierce_seconds in [0.0, 1.0] {
        let quote = no_speed(Some(60.0), pierce_seconds);
        assert!(quote.cut_uncounted);
        assert_eq!(quote.warnings, [unsaid]);
        assert_eq!(quote.to_markdown().matches("The cut length").count(), 1);
        assert!(
            quote
                .to_markdown()
                .contains(&format!("- **Warning:** {unsaid}"))
        );
    }
    let text = no_speed(Some(60.0), 1.0).to_markdown();
    assert!(text.contains("(3 s), the pierces alone"));
    assert!(!text.contains("both together"));
    assert!(text.contains("2 pierces. The other figures"));
    assert!(text.contains("+0 parts, USD +0.00\n"));
    // Where the machine costs nothing, the cost lacks nothing. Without a pierce time, neither does the time.
    for rate in [None, Some(0.0)] {
        let quote = no_speed(rate, 1.0);
        let words = "The cut length is not in the time. Give the cutting speed to count it.";
        assert!(quote.cut_uncounted);
        assert_eq!(quote.warnings, [words]);
        let quote = no_speed(rate, 0.0);
        assert!(!quote.cut_uncounted && quote.warnings.is_empty());
    }
    assert!(!all.cut_uncounted && all.warnings.is_empty());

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

    // A price for a stock that the order does not have is in no total, and the sheet that it was meant for has another one.
    let mut list = pricing.clone();
    list.stock_costs.insert("oak".to_owned(), 60.0);
    let oak = quote(&list);
    assert_eq!(
        oak.costs.unwrap().total_cost,
        quote(&pricing).costs.unwrap().total_cost
    );
    assert_eq!(
        oak.warnings,
        [
            "stock_costs has a price for oak, but this order has no such sheet. Its sheets: scrap, sheet-type-2."
        ]
    );
    // A shop's price list, with each of these sheets in it, can come with every job.
    list.stock_costs.insert("sheet-type-2".to_owned(), 12.0);
    assert!(quote(&list).warnings.is_empty());

    // What has no price is named, not counted as free. The scrap is free on purpose.
    let mut partly = pricing.clone();
    partly.sheet_cost = None;
    let some = quote(&partly);
    let costs = some.costs.as_ref().unwrap();
    assert_eq!(costs.net_material_cost, 0.0);
    let left_out: Vec<_> = (costs.unpriced_sheets.iter())
        .map(|s| (s.stock_id.as_str(), s.width_mm, s.height_mm, s.sheets))
        .collect();
    assert_eq!(left_out, [("sheet-type-2", 220.0, 110.0, 1)]);
    let words = "1 sheet has no price and is not in the total: 1 of 220 × 110 mm (sheet-type-2). \
        Give their price, or 0 for a sheet that costs nothing.";
    assert_eq!(some.warnings, [words]);
    assert!(
        some.to_markdown()
            .contains(&format!("- **Warning:** {words}"))
    );
    // Other prices, and none for any sheet; a price by area is one for every sheet; 0 is a price too.
    partly.stock_costs.clear();
    let none = quote(&partly);
    assert!(
        none.warnings[0].starts_with("2 sheets have no price and are not in the total: 1 of 120")
    );
    partly.material_cost_per_m2 = Some(0.0);
    assert!(quote(&partly).warnings.is_empty() && all.warnings.is_empty());
    // Without any price there is no total, so nothing is missing from one.
    let work = quote(&Pricing {
        cut_speed_mm_per_min: Some(400.0),
        ..Default::default()
    });
    assert!(work.costs.is_none() && work.warnings.is_empty());

    // Setup alone is shared by piece.
    let setup = quote(&Pricing {
        setup_cost: 9.0,
        ..Default::default()
    });
    let costs = setup.costs.unwrap();
    assert!(costs.parts.iter().all(|p| (p.cost_each - 3.0).abs() < 1e-9));
}

/// Prices by stock id are for the sheets of the new order. An earlier sheet takes one only from the
/// sheet that it surely is; otherwise the quote asks, since a wrong amount goes to a customer.
#[test]
fn an_earlier_sheet_costs_what_the_same_sheet_costs_now() {
    use nestbolt_core::quote::for_earlier;
    use serde_json::{Value, json};
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100"><path d="M0 0H100V100H0Z"/></svg>"##;
    let library =
        Library::import(&[("plate.svg".into(), svg.into())], &Options::default()).unwrap();
    // One plate on each of the named rows of the sheet list.
    let order = |sheets: &Value, on: &[usize]| {
        let id = |i: usize| match sheets[i]["id"].as_str() {
            Some(id) => id.to_owned(),
            None => format!("sheet-type-{}", i + 1),
        };
        let request = nestbolt_core::project::read_request(json!({
            "parts": [{"id": "plate-1", "quantity": on.len().max(1)}], "sheets": sheets,
            // Only a fill may leave every sheet empty.
            "mode": if on.is_empty() { "fill_area" } else { "all" }}))
        .unwrap();
        let [left, bottom, ..] = library.parts[0].bounds_mm;
        let used: Vec<_> = (on.iter().enumerate())
            .map(|(n, &i)| json!({"id": format!("sheet-{n}"), "stock_id": id(i)}))
            .collect();
        let placed: Vec<_> = (0..on.len())
            .map(|n| json!({"part_id": "plate-1", "copy_index": n, "sheet_id": format!("sheet-{n}"),
                "transform": {"translation": [5.0 - left, 5.0 - bottom], "rotation_radians": 0.0, "mirrored": false}}))
            .collect();
        let layout: nestbolt_validator::job::Layout = serde_json::from_value(
            json!({"version": 1, "units": "mm", "sheets": used, "placements": placed}),
        )
        .unwrap();
        (request, layout)
    };
    let sheet = |w: u32, h: u32, more: Value| {
        let mut sheet = json!({"width_mm": w, "height_mm": h});
        (sheet.as_object_mut().unwrap()).extend(more.as_object().unwrap().clone());
        sheet
    };
    let plain = |w, h| sheet(w, h, json!({}));
    let named = |id: &str, w, h| sheet(w, h, json!({"id": id}));
    let first = |w, h| sheet(w, h, json!({"count": 1, "use_first": true}));
    let scrap = |w, h| sheet(w, h, json!({"id": "scrap", "count": 1, "use_first": true}));
    let few = |n: u32| sheet(600, 400, json!({"count": n}));
    let corner = |more: Value| {
        let mut sheet = sheet(600, 400, more);
        sheet["outline_mm"] = json!([{"outer": [[0, 0], [600, 0], [600, 200], [200, 200], [200, 400], [0, 400]], "holes": []}]);
        sheet
    };
    let full = || plain(600, 400);
    // The prices: of a sheet without its own, by area, and by stock id.
    let ids = |costs: &[f64]| -> Value {
        let id = |(i, c): (usize, &f64)| (format!("sheet-type-{}", i + 1), json!(c));
        Value::Object(costs.iter().enumerate().map(id).collect())
    };
    let by_id = |costs: Value| json!({"stock_costs": costs});
    let and_sheet = |cost: f64, costs: Value| json!({"sheet_cost": cost, "stock_costs": costs});
    let (gone, several) = (
        Err("no sheet that is surely the same"),
        Err("more than one like it, at different prices"),
    );

    #[rustfmt::skip]
    let cases = [
        // (what, sheets then, used, sheets now, used, prices, what the material costs more)
        ("a free leftover listed first", vec![full()], vec![0], vec![first(300, 200), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("a free leftover listed second", vec![full()], vec![0], vec![full(), first(300, 200)], vec![0, 1], by_id(ids(&[60.0, 0.0])), Ok(0.0)),
        ("the full sheet at the price of all", vec![full()], vec![0], vec![first(300, 200), full()], vec![0, 1], and_sheet(60.0, ids(&[0.0])), Ok(0.0)),
        ("no price by id at all", vec![full()], vec![0], vec![first(300, 200), full()], vec![0, 1], json!({"sheet_cost": 60}), Ok(60.0)),
        ("a price by area beside the leftover's", vec![full()], vec![0], vec![first(300, 200), full()], vec![0, 1], json!({"material_cost_per_m2": 250, "stock_costs": {"sheet-type-1": 0}}), Ok(0.0)),
        ("the sheet turned", vec![full()], vec![0], vec![first(300, 200), plain(400, 600)], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("a leftover of the full size", vec![full()], vec![0], vec![first(600, 400), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("the full sheets counted now", vec![full()], vec![0], vec![few(5), first(600, 400)], vec![0, 1], by_id(ids(&[60.0, 0.0])), gone),
        ("the same at the price of all", vec![full()], vec![0], vec![few(5), first(600, 400)], vec![0, 1], and_sheet(60.0, ids(&[60.0, 0.0])), Ok(0.0)),
        ("the same at another price", vec![full()], vec![0], vec![few(5), first(600, 400)], vec![0, 1], and_sheet(50.0, ids(&[60.0, 0.0])), gone),
        ("a leftover of the full size with a count only", vec![full()], vec![0], vec![few(1), plain(1000, 500)], vec![0, 1], and_sheet(60.0, ids(&[0.0, 110.0])), Ok(50.0)),
        ("the other way round", vec![few(1)], vec![0], vec![full()], vec![0], by_id(ids(&[60.0])), gone),
        ("a counted leftover, and as many full ones", vec![few(1)], vec![0], vec![few(1), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), several),
        ("fewer of a counted sheet", vec![few(5)], vec![0], vec![few(4), first(300, 200)], vec![0, 1], by_id(ids(&[60.0, 0.0])), gone),
        ("a counted sheet, and a leftover to use first of its size", vec![few(1)], vec![0], vec![first(600, 400), few(1)], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("a counted sheet that stays", vec![few(5)], vec![0], vec![first(300, 200), few(5)], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("a counted leftover used up", vec![few(1), full()], vec![0], vec![full(), first(300, 200)], vec![0], by_id(ids(&[45.0, 0.0])), gone),
        ("only a leftover of the full size now", vec![full()], vec![0], vec![first(600, 400), plain(1000, 500)], vec![0, 1], and_sheet(60.0, ids(&[0.0, 110.0])), Ok(50.0)),
        ("told apart by a count alone", vec![full()], vec![0], vec![few(1), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("the same two, the other way round now", vec![full(), few(1)], vec![0], vec![few(1), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("both counted now, at two prices", vec![full()], vec![0], vec![few(5), few(1)], vec![0, 1], and_sheet(38.0, ids(&[60.0, 0.0])), gone),
        ("a remnant with the size of the sheet around it", vec![full()], vec![0], vec![corner(json!({})), full()], vec![0, 1], by_id(ids(&[20.0, 60.0])), Ok(20.0)),
        ("the same list, two alike but for the count", vec![few(2), few(1)], vec![0], vec![few(2), few(1)], vec![0, 1], by_id(ids(&[60.0, 0.0])), Ok(0.0)),
        ("the same with other counts, or swapped", vec![few(2), few(1)], vec![0], vec![few(1), few(2)], vec![0, 1], by_id(ids(&[60.0, 0.0])), several),
        ("two of one size without names", vec![full()], vec![0], vec![full(), full()], vec![0, 1], by_id(ids(&[60.0, 40.0])), several),
        ("the same at one price", vec![full()], vec![0], vec![full(), full()], vec![0, 1], by_id(ids(&[60.0, 60.0])), Ok(60.0)),
        ("two of one size by name", vec![named("oak", 600, 400)], vec![0], vec![named("birch", 600, 400), named("oak", 600, 400)], vec![0, 1], by_id(json!({"birch": 40, "oak": 90})), Ok(40.0)),
        ("by name, beside one without", vec![named("oak", 600, 400)], vec![0], vec![full(), named("oak", 600, 400)], vec![0, 1], by_id(json!({"sheet-type-1": 40, "oak": 90})), Ok(40.0)),
        ("another name is another sheet", vec![named("ply3", 600, 400)], vec![0], vec![named("ply6", 600, 400)], vec![0], and_sheet(38.0, json!({"ply6": 60})), Ok(22.0)),
        ("another name, no price for the first", vec![named("ply3", 600, 400)], vec![0], vec![named("ply6", 600, 400)], vec![0], by_id(json!({"ply6": 60})), gone),
        ("one name for another size", vec![named("ply", 600, 400)], vec![0], vec![named("ply", 1200, 600)], vec![0], and_sheet(38.0, json!({"ply": 110})), gone),
        ("a size that is gone, at the price of all", vec![plain(500, 400)], vec![0], vec![first(300, 200), full()], vec![1], and_sheet(45.0, ids(&[0.0, 60.0])), Ok(15.0)),
        ("a size that is gone, by area", vec![plain(500, 400)], vec![0], vec![full()], vec![0], json!({"material_cost_per_m2": 250, "stock_costs": {"sheet-type-1": 60}}), Ok(10.0)),
        ("a size that is gone", vec![plain(500, 400)], vec![0], vec![first(300, 200), full()], vec![1], by_id(ids(&[0.0, 60.0])), gone),
        ("the same, on no sheet then", vec![plain(500, 400), full()], vec![1], vec![first(300, 200), full()], vec![1], by_id(ids(&[0.0, 60.0])), Ok(0.0)),
        ("a free leftover measured again", vec![first(300, 200), full()], vec![0, 1], vec![first(290, 200), full()], vec![0, 1, 1], and_sheet(60.0, ids(&[0.0])), Ok(60.0)),
        ("a leftover with a name and a price, measured again", vec![scrap(300, 200), full()], vec![0, 1], vec![scrap(290, 200), full()], vec![0, 1, 1], and_sheet(60.0, json!({"scrap": 5})), Ok(60.0)),
        ("a name marked to be used first now", vec![named("oak", 600, 400)], vec![0], vec![sheet(600, 400, json!({"id": "oak", "count": 1, "use_first": true})), full()], vec![0, 1], by_id(json!({"oak": 20, "sheet-type-2": 60})), Ok(60.0)),
        ("a leftover that stays, and another that is free", vec![first(300, 200), full()], vec![0, 1], vec![first(300, 200), first(500, 300), full()], vec![0, 1, 2], by_id(ids(&[20.0, 0.0, 60.0])), Ok(0.0)),
        ("a counted sheet that is gone", vec![few(5)], vec![0], vec![plain(1000, 500)], vec![0], and_sheet(60.0, ids(&[110.0])), gone),
        ("a remnant that is gone", vec![corner(json!({}))], vec![0], vec![plain(1000, 500)], vec![0], and_sheet(60.0, ids(&[110.0])), gone),
        ("another leftover, and not free", vec![first(300, 200), full()], vec![0, 1], vec![first(500, 300), full()], vec![0, 1, 1], by_id(ids(&[20.0, 60.0])), gone),
        ("the same at the price of all", vec![first(300, 200), full()], vec![0, 1], vec![first(500, 300), full()], vec![0, 1, 1], and_sheet(60.0, ids(&[20.0])), gone),
        ("a named size that changed, at the price of all", vec![full(), named("ply", 500, 400)], vec![1], vec![full(), named("ply", 700, 400)], vec![1], and_sheet(60.0, json!({"ply": 70})), gone),
        ("nothing on a sheet then", vec![full()], vec![], vec![first(300, 200), full()], vec![0, 1], by_id(ids(&[0.0, 60.0])), Ok(60.0)),
        ("a leftover used up", vec![full(), first(300, 200)], vec![0, 1], vec![full()], vec![0, 0], and_sheet(60.0, ids(&[60.0])), gone),
    ];
    let change =
        |then: &(Value, Vec<usize>), now: &(Value, Vec<usize>), pricing: &Pricing, costs: Value| {
            let ((old, old_layout), (request, layout)) =
                (order(&then.0, &then.1), order(&now.0, &now.1));
            let costs = serde_json::from_value(costs).unwrap();
            let now = (&request, &library);
            let earlier = for_earlier(&old, &library, &old_layout, now, pricing, &costs)?;
            let quote = for_request(&request, &library, &layout, pricing)?.since(&earlier);
            anyhow::Ok(quote.change.unwrap().material_cost.unwrap())
        };
    for (what, then, used, sheets, used_now, prices, expected) in cases {
        let (then, now) = ((json!(then), used), (json!(sheets), used_now));
        let pricing: Pricing = serde_json::from_value(prices).unwrap();
        match (change(&then, &now, &pricing, json!({})), expected) {
            (Ok(found), Ok(expected)) => {
                assert!(
                    (found - expected).abs() < 1e-9,
                    "{what}: {found}, not {expected}"
                )
            }
            (Err(error), Err(expected)) => {
                assert!(error.to_string().contains(expected), "{what}: {error}");
                // The answer it asks for settles it: by the id that it names, at 7 a sheet.
                let id = error.to_string();
                let id = id.split("--since-stock-cost \"").nth(1).unwrap();
                let id = id.split('=').next().unwrap();
                change(&then, &now, &pricing, json!({id: 7})).unwrap();
            }
            (found, expected) => panic!("{what}: {found:?}, not {expected:?}"),
        }
    }
    // That answer is a price of the earlier sheet, whatever this order would say.
    let (then, now) = (
        (json!([full()]), vec![0]),
        (json!([first(300, 200), full()]), vec![0, 1]),
    );
    let pricing: Pricing = serde_json::from_value(by_id(ids(&[0.0, 60.0]))).unwrap();
    let more = change(&then, &now, &pricing, json!({"sheet-type-1": 45})).unwrap();
    assert!((more - 15.0).abs() < 1e-9, "{more}");
    // Neither does a change say nothing of an earlier sheet without a price.
    let ((old, old_layout), (request, layout)) = (order(&then.0, &then.1), order(&now.0, &now.1));
    let free: Pricing = serde_json::from_value(by_id(ids(&[0.0]))).unwrap();
    let earlier = for_earlier(
        &old,
        &library,
        &old_layout,
        (&request, &library),
        &free,
        &Default::default(),
    )
    .unwrap();
    let quote = for_request(&request, &library, &layout, &free).unwrap();
    assert_eq!(
        quote.since(&earlier).warnings[1],
        "Sheets of the earlier layout have no price, and the change in cost leaves them out: 1 of 600 × 400 mm (sheet-type-1)."
    );
    let error = change(&then, &now, &pricing, json!({"oak": 45})).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the earlier layout has no stock \"oak\"; it has sheet-type-1"
    );
}
