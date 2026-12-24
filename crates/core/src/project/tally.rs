//! How many of each part are on each sheet, and the same as a table for a
//! spreadsheet.
use std::collections::{HashMap, HashSet};

use nestbolt_validator::job::Layout;

use super::*;

/// A part and how many copies of it there are somewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PartCount {
    #[serde(flatten)]
    pub part: PartName,
    pub copies: u32,
}

impl Library {
    /// The copies of each part on every sheet of a layout, in the layout's order of
    /// sheets and by the parts' numbers.
    pub fn parts_per_sheet(
        &self,
        request: &Request,
        layout: &Layout,
    ) -> Result<Vec<Vec<PartCount>>> {
        let names = self.names(request);
        let place: HashMap<&str, usize> = (names.iter().enumerate())
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let sheet: HashMap<&str, usize> = (layout.sheets.iter().enumerate())
            .map(|(i, s)| (s.id.as_str(), i))
            .collect();
        let mut copies = vec![vec![0; names.len()]; layout.sheets.len()];
        for p in &layout.placements {
            let on = (sheet.get(p.sheet_id.as_str()))
                .with_context(|| format!("the layout has no sheet {:?}", p.sheet_id))?;
            let part = (place.get(p.part_id.as_str()))
                .with_context(|| format!("the request has no part {:?}", p.part_id))?;
            copies[*on][*part] += 1;
        }
        Ok((copies.into_iter())
            .map(|on_sheet| {
                (names.iter().zip(on_sheet))
                    .filter(|(_, copies)| *copies > 0)
                    .map(|(part, copies)| PartCount {
                        part: part.clone(),
                        copies,
                    })
                    .collect()
            })
            .collect())
    }

    /// A table for a spreadsheet: which parts are on which sheet, how many, and how
    /// large they are. Sheets count from 1; a part that is on none has a row
    /// without a sheet. It is UTF-8 with a byte order mark, by which Excel knows
    /// the letters. `decimal_comma` writes 1,5 and semicolons between the columns,
    /// as spreadsheets expect it in most countries of Europe and South America.
    pub fn parts_csv(
        &self,
        request: &Request,
        layout: &Layout,
        decimal_comma: bool,
    ) -> Result<String> {
        let by_id: HashMap<&str, &LibraryPart> =
            self.parts.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut rows: Vec<(Option<usize>, PartCount)> = vec![];
        for (i, parts) in self
            .parts_per_sheet(request, layout)?
            .into_iter()
            .enumerate()
        {
            rows.extend(parts.into_iter().map(|p| (Some(i + 1), p)));
        }
        let placed: HashSet<String> = rows.iter().map(|(_, p)| p.part.id.clone()).collect();
        let on_none = self
            .names(request)
            .into_iter()
            .filter(|n| !placed.contains(&n.id));
        rows.extend(on_none.map(|part| (None, PartCount { part, copies: 0 })));
        let separator = if decimal_comma { ';' } else { ',' };
        let row = |cells: [&str; 7]| {
            let cells = cells.map(|c| {
                if c.contains([separator, '"', '\t', '\r', '\n']) {
                    format!("\"{}\"", c.replace('"', "\"\""))
                } else {
                    c.to_owned()
                }
            });
            cells.join(separator.to_string().as_str()) + "\r\n"
        };
        let mut out = String::from("\u{feff}");
        out += &row([
            "sheet",
            "number",
            "name",
            "id",
            "copies",
            "width_mm",
            "height_mm",
        ]);
        for (sheet, PartCount { part, copies }) in rows {
            let [x0, y0, x1, y1] = by_id
                .get(part.id.as_str())
                .map_or([0.0; 4], |p| p.bounds_mm);
            let [width, height] = [x1 - x0, y1 - y0].map(|v| {
                let v = ((v * 100.0).round() / 100.0).to_string();
                if decimal_comma {
                    v.replace('.', ",")
                } else {
                    v
                }
            });
            out += &row([
                &sheet.map_or(String::new(), |s| s.to_string()),
                &part.number.to_string(),
                &as_text(&part.name),
                &as_text(&part.id),
                &copies.to_string(),
                &width,
                &height,
            ]);
        }
        Ok(out)
    }
}

/// A name that a spreadsheet shows as it is: with an apostrophe in front where it
/// would run it as a formula or make another number or a date of it.
fn as_text(name: &str) -> String {
    let formula = name.trim_start().starts_with(['=', '+', '-', '@']);
    let digits = name.chars().all(|c| c.is_ascii_digit());
    let same = digits && name.len() < 16 && !(name.len() > 1 && name.starts_with('0'));
    let number = name.contains(|c: char| c.is_ascii_digit())
        && (name.chars()).all(|c| c.is_ascii_digit() || " .,:/-+%eE".contains(c));
    if formula || number && !same {
        format!("'{name}")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_no_formula_number_or_date_in_a_spreadsheet() {
        for name in [
            "=1+1", "\t=1+1", "+49", "-side", "@home", "0012", "3-1", "1/2", "12.5", "1E5", "10:30",
        ] {
            assert_eq!(as_text(name), format!("'{name}"));
        }
        for name in [
            "Tür links",
            "4711",
            "BR-101",
            "0",
            "Side, \"left\"",
            "2x4",
            "e",
        ] {
            assert_eq!(as_text(name), name);
        }
    }
}
