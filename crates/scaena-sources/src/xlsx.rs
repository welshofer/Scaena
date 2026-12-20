//! An Excel workbook as grounding: each sheet under its name, a row a line, its cells apart by
//! tabs, as Vzestup asks its transcription to set a spreadsheet; and each sheet's rows, which a
//! chart can plot.

use crate::SourceError;
use crate::ooxml::Package;
use crate::xml::Element;
use std::collections::{BTreeMap, BTreeSet};

/// A sheet: its name and its rows, each cell's text as the sheet holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

impl Sheet {
    /// The sheet as a CSV a data source reads (SPEC §3.10): its first row that holds anything is
    /// its header, each column named (`column 3` where its header is empty, a name taken twice
    /// numbered), each row as wide as the header, and a row that holds nothing left out. None
    /// where no row stands under the header.
    pub fn csv(&self) -> Option<Vec<u8>> {
        let filled = |r: &&Vec<String>| r.iter().any(|c| !c.trim().is_empty());
        let mut rows = self.rows.iter().filter(filled);
        let header = rows.next()?;
        let body: Vec<&Vec<String>> = rows.collect();
        if body.is_empty() {
            return None;
        }
        let held = |r: &Vec<String>, c: usize| r.get(c).is_some_and(|v| !v.trim().is_empty());
        let width = body.iter().map(|r| r.len()).chain([header.len()]).max().unwrap_or(0);
        let used = (0..width).rev().find(|&c| held(header, c) || body.iter().any(|r| held(r, c))).map_or(0, |c| c + 1);
        // The names taken, and each base's next number: a header of thousands of cells that read
        // alike is named in time linear in its width, never asked again from 2 each time
        // (lift-up 20261110 SEC-2).
        let mut names: Vec<String> = Vec::new();
        let mut taken: BTreeSet<String> = BTreeSet::new();
        let mut next: BTreeMap<String, usize> = BTreeMap::new();
        for c in 0..used {
            let own = header.get(c).map(|h| h.trim()).filter(|h| !h.is_empty());
            let base = own.map_or_else(|| format!("column {}", c + 1), str::to_string);
            let mut name = base.clone();
            let n = next.entry(base.clone()).or_insert(2);
            while taken.contains(&name) {
                name = format!("{base} {n}");
                *n += 1;
            }
            taken.insert(name.clone());
            names.push(name);
        }
        let mut w = csv::Writer::from_writer(Vec::new());
        w.write_record(&names).ok()?;
        for r in body {
            w.write_record((0..used).map(|c| r.get(c).map_or("", |v| v.trim()))).ok()?;
        }
        w.into_inner().ok()
    }
}

/// The most rows of a sheet read: a sheet past it is cut there.
const MOST_ROWS: usize = 20_000;

/// The most cells of a sheet read, each row as wide as its last cell: a sheet past it is cut
/// there, at the row that reaches it.
const MOST_CELLS: usize = 1 << 21;

/// The most cells of a workbook read, its sheets together: a sheet past it is cut there, and
/// the sheets after it are left out (lift-up 20261110 SEC-2).
const MOST_WORKBOOK_CELLS: usize = 2 * MOST_CELLS;

/// The most columns a sheet has, as Excel's own: A to XFD.
const MOST_COLUMNS: usize = 16_384;

/// `bytes`, an `.xlsx`, as its sheets.
pub fn sheets(bytes: &[u8]) -> Result<Vec<Sheet>, SourceError> {
    let mut pkg = Package::open(bytes)?;
    let workbook = pkg.part("xl/workbook.xml", "it has no xl/workbook.xml: not a workbook")?;
    let rels = pkg.rels("xl/workbook.xml");
    let strings: Vec<String> =
        pkg.optional_part("xl/sharedStrings.xml")?.map(|sst| sst.all("si").map(rich).collect()).unwrap_or_default();
    let mut out = Vec::new();
    // Each part read once, and the cells read counted across the workbook: sheets that all name
    // one dense part are not read again and again (lift-up 20261110 SEC-2).
    let mut read: BTreeSet<String> = BTreeSet::new();
    let mut held = 0usize;
    for sheet in workbook.child("sheets").into_iter().flat_map(|s| s.all("sheet")) {
        let name = sheet.attr("name").unwrap_or("Sheet").to_string();
        let Some(target) = sheet.rel_id().and_then(|id| rels.iter().find(|r| r.id == id)).map(|r| r.target.clone())
        else {
            continue;
        };
        if held >= MOST_WORKBOOK_CELLS || !read.insert(target.clone()) {
            continue;
        }
        let Some(doc) = pkg.optional_part(&target)? else { continue };
        out.push(Sheet { name, rows: rows(&doc, &strings, &mut held)? });
    }
    Ok(out)
}

/// `bytes`, an `.xlsx`, as grounding text.
pub fn read(bytes: &[u8]) -> Result<String, SourceError> {
    Ok(text(&sheets(bytes)?))
}

/// Sheets as grounding text: `## Sheet: name`, then each row.
pub fn text(sheets: &[Sheet]) -> String {
    let mut out = Vec::new();
    for sheet in sheets.iter().filter(|s| !s.rows.is_empty()) {
        out.push(format!("## Sheet: {}", sheet.name));
        out.extend(sheet.rows.iter().map(|r| r.join("\t")));
        out.push(String::new());
    }
    out.join("\n").trim().to_string()
}

/// A string item's text: its own, or its runs' (rich text), its phonetic reading left out.
fn rich(si: &Element) -> String {
    match si.child("t") {
        Some(t) => t.text(),
        None => si.all("r").filter_map(|r| r.child("t")).map(|t| t.text()).collect(),
    }
}

/// A cell reference's column, from 0: `C7` → 2. None where it names no column, and an error
/// where it names one past `XFD`, which no workbook has.
fn column(reference: &str) -> Result<Option<usize>, SourceError> {
    let letters = reference.bytes().take_while(u8::is_ascii_alphabetic);
    let mut n = 0usize;
    for b in letters {
        n = n * 26 + (b.to_ascii_uppercase() - b'A' + 1) as usize;
        if n > MOST_COLUMNS {
            return Err(SourceError::Unreadable(format!(
                "its cell {reference} is past column XFD, the last a sheet has"
            )));
        }
    }
    Ok(n.checked_sub(1))
}

/// A number as Excel shows it: at 15 significant digits, the most it keeps, so the
/// `70.09999999999999` a sum of tenths is stored as reads `70.1`, as its sheet shows it (R1's
/// dogfood 10). A value those digits hold as stored, or one that does not read as a number,
/// stays as written.
fn shown(v: String) -> String {
    let t = v.trim();
    let mantissa = t.split(['e', 'E']).next().unwrap_or(t);
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).skip_while(|&b| b == b'0').count();
    if digits <= 15 {
        return v;
    }
    let Ok(x) = t.parse::<f64>() else { return v };
    if !x.is_finite() {
        return v;
    }
    format!("{x:.14e}").parse::<f64>().map_or(v, |held| held.to_string())
}

/// A sheet's rows, each cell where its reference puts it, the empty cells at a row's end left
/// out; `workbook` counts the cells the workbook's sheets have read so far, these among them.
fn rows(doc: &Element, strings: &[String], workbook: &mut usize) -> Result<Vec<Vec<String>>, SourceError> {
    let mut out = Vec::new();
    let mut held = 0usize;
    for row in doc.child("sheetData").into_iter().flat_map(|d| d.all("row")).take(MOST_ROWS) {
        let mut cells: Vec<String> = Vec::new();
        let mut next_col = 0usize;
        let mut peak = 0usize;
        for c in row.all("c") {
            let at = match c.attr("r") {
                Some(r) => column(r)?.unwrap_or(next_col),
                None => next_col,
            };
            if at >= MOST_COLUMNS {
                return Err(SourceError::Unreadable("a row runs past column XFD, the last a sheet has".into()));
            }
            next_col = at + 1;
            let v = c.child("v").map(|v| v.text()).unwrap_or_default();
            let text = match c.attr("t") {
                Some("s") if v.trim().is_empty() => String::new(),
                Some("s") => v.trim().parse::<usize>().ok().and_then(|i| strings.get(i)).cloned().ok_or_else(|| {
                    let cell = c.attr("r").map_or_else(|| "a cell".into(), |r| format!("cell {r}"));
                    SourceError::Unreadable(format!("{cell} refers to a shared string the workbook does not provide"))
                })?,
                Some("inlineStr") => c.child("is").map(rich).unwrap_or_default(),
                Some("b") => match v.trim() {
                    "1" | "true" => "TRUE".into(),
                    "0" | "false" => "FALSE".into(),
                    "" => String::new(),
                    _ => v,
                },
                Some("n") | None => shown(v),
                _ => v,
            };
            if text.is_empty() {
                if at < cells.len() {
                    cells[at] = text;
                }
            } else {
                if at >= cells.len() {
                    cells.resize(at + 1, String::new());
                    peak = peak.max(cells.len());
                }
                cells[at] = text;
            }
        }
        while cells.last().is_some_and(String::is_empty) {
            cells.pop();
        }
        held = held.saturating_add(peak);
        *workbook = workbook.saturating_add(peak);
        if held > MOST_CELLS || *workbook > MOST_WORKBOOK_CELLS {
            break;
        }
        out.push(cells);
    }
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_names_its_column() {
        assert_eq!(column("A1").unwrap(), Some(0));
        assert_eq!(column("C7").unwrap(), Some(2));
        assert_eq!(column("AA10").unwrap(), Some(26));
        assert_eq!(column("xfd3").unwrap(), Some(16_383));
        assert_eq!(column("7").unwrap(), None);
        // Past the last column a sheet has, however many letters: an error, never an overflow.
        assert!(column("XFE1").is_err());
        assert!(column(&"Z".repeat(40)).is_err());
    }

    #[test]
    fn a_number_reads_as_excel_shows_it() {
        let s = |v: &str| shown(v.to_string());
        assert_eq!(s("70.09999999999999"), "70.1");
        assert_eq!(s("0.30000000000000004"), "0.3");
        assert_eq!(s("-1234.5600000000002"), "-1234.56");
        // Held as stored: kept as written, an integer, a date's serial, and an exponent alike.
        assert_eq!(s("12"), "12");
        assert_eq!(s("45838"), "45838");
        assert_eq!(s("1.5E-7"), "1.5E-7");
        assert_eq!(s("0.1234567890123"), "0.1234567890123");
        assert_eq!(s("n/a"), "n/a");
    }

    #[test]
    fn a_sheet_is_a_csv_under_its_first_row() {
        let rows = |r: &[&[&str]]| r.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect();
        let sheet = Sheet {
            name: "Revenue".into(),
            rows: rows(&[&["", ""], &["Quarter", "Revenue", ""], &["Q1", "12.5"], &["", ""], &["Q2", "", "x", ""]]),
        };
        let csv = String::from_utf8(sheet.csv().unwrap()).unwrap();
        assert_eq!(csv, "Quarter,Revenue,column 3\nQ1,12.5,\nQ2,,x\n");
        let twice = Sheet { name: "s".into(), rows: rows(&[&["a", "a"], &["1", "2"]]) };
        assert_eq!(String::from_utf8(twice.csv().unwrap()).unwrap(), "a,a 2\n1,2\n");
        assert_eq!(Sheet { name: "s".into(), rows: rows(&[&["only", "a header"]]) }.csv(), None);
    }

    /// A header of thousands of cells that read alike is named in time linear in its width, each
    /// name as before: the next number free for its base (lift-up 20261110 SEC-2).
    #[test]
    fn a_wide_header_of_one_name_is_named_at_once() {
        let named = |header: Vec<String>| {
            let sheet = Sheet { name: "s".into(), rows: vec![header.clone(), vec!["1".into(); header.len()]] };
            let csv = String::from_utf8(sheet.csv().unwrap()).unwrap();
            csv.lines().next().unwrap().to_string()
        };
        let three = ["x", "x 2", "x"].map(String::from).to_vec();
        assert_eq!(named(three), "x,x 2,x 3");
        let started = std::time::Instant::now();
        let wide = named(vec!["x".to_string(); MOST_COLUMNS]);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        let names: Vec<&str> = wide.split(',').collect();
        assert_eq!(names.len(), MOST_COLUMNS);
        assert_eq!((names[0], names[1], names[MOST_COLUMNS - 1]), ("x", "x 2", "x 16384"));
    }

    /// Sparse empty `XFD` cells, write-then-clear `XFD` rows, and cells omitting `r` stay within
    /// `MOST_COLUMNS`, `MOST_CELLS`, and `MOST_WORKBOOK_CELLS` (lift-up 20261130-2 SEC-1).
    #[test]
    fn empty_xfd_cleared_xfd_and_omitted_ref_rows_stay_within_bounds() {
        let parse_rows = |sheet_xml: &str, workbook: &mut usize| -> Result<Vec<Vec<String>>, SourceError> {
            let doc = crate::xml::parse(sheet_xml).unwrap();
            rows(&doc, &[], workbook)
        };

        // Omitted `r` cells with an empty cell between them preserve column positions.
        let mut held = 0;
        let sparse = parse_rows(
            "<worksheet><sheetData><row><c><v>A</v></c><c/><c><v>C</v></c></row></sheetData></worksheet>",
            &mut held,
        )
        .unwrap();
        assert_eq!(sparse, vec![vec!["A".to_string(), String::new(), "C".to_string()]]);

        // More than MOST_COLUMNS cells omitting `r` must be refused, just like XFE1.
        let mut many_cells = String::from("<worksheet><sheetData><row>");
        for _ in 0..=MOST_COLUMNS {
            many_cells.push_str("<c><v>1</v></c>");
        }
        many_cells.push_str("</row></sheetData></worksheet>");
        let mut held = 0;
        assert!(parse_rows(&many_cells, &mut held).is_err(), "row past MOST_COLUMNS without r must fail");

        // Writing then clearing XFD1 on every row still charges peak allocated cells against
        // MOST_CELLS and stops instead of charging 0 across all rows.
        let mut write_clear = String::from("<worksheet><sheetData>");
        for _ in 0..200 {
            write_clear.push_str("<row><c r=\"XFD1\"><v>1</v></c><c r=\"XFD1\"/></row>");
        }
        write_clear.push_str("</sheetData></worksheet>");
        let mut held = 0;
        let out = parse_rows(&write_clear, &mut held).unwrap();
        assert!(out.is_empty());
        assert!(
            held > MOST_CELLS && held < 200 * MOST_COLUMNS,
            "cleared XFD rows must charge peak cells and stop at MOST_CELLS, got {held}"
        );

        // And respect MOST_WORKBOOK_CELLS across sheets.
        let mut wb = MOST_WORKBOOK_CELLS - MOST_COLUMNS;
        let out = parse_rows(&write_clear, &mut wb).unwrap();
        assert!(out.is_empty());
        assert_eq!(wb, MOST_WORKBOOK_CELLS + MOST_COLUMNS);

        // Pure empty XFD cells never allocate sparse rows at all.
        let mut empty_xfd = String::from("<worksheet><sheetData>");
        for _ in 0..2_000 {
            empty_xfd.push_str("<row><c r=\"XFD1\"/></row>");
        }
        empty_xfd.push_str("</sheetData></worksheet>");
        let mut held = 0;
        let out = parse_rows(&empty_xfd, &mut held).unwrap();
        assert!(out.is_empty() && held == 0, "empty XFD cells should not allocate or count: held={held}");
    }
}
