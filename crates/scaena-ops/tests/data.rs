//! A data source edited in place (PLAN 2.55, ADR-0014): read as a sheet, a cell set, rows
//! added and taken away, each change one write of the source's file and nothing else in it; a
//! value its column refuses, or edits that would leave the deck invalid, refused with why.

use scaena_ops::data::{DataEdit, DataEdited, data_edit};
use scaena_store::SaveOptions;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const REVENUE: &str = "../../docs/examples/revenue.deck.json";
const CSV: &str = "data/q3-revenue.csv";

/// The revenue example, saved where a test may write it.
fn revenue(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("data-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    let opts = SaveOptions { subset_fonts: false, now: "2026-10-05T00:00:00Z".into(), history: false };
    scaena_ops::open(Path::new(REVENUE)).unwrap().save(&dir, &opts).unwrap();
    dir
}

fn edit(dir: &Path, source: &str, edits: Value, dry_run: bool) -> Result<DataEdited, scaena_ops::OpsError> {
    let req: DataEdit = serde_json::from_value(json!({ "source": source, "edits": edits })).unwrap();
    data_edit(&scaena_ops::open(dir).unwrap(), &req, dry_run)
}

fn csv(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(CSV)).unwrap()
}

#[test]
fn a_source_reads_as_a_sheet() {
    let dir = revenue("read");
    let read = edit(&dir, "q3", json!([]), false).unwrap();
    assert!(!read.edited && !read.refused);
    assert_eq!(read.file.as_deref(), Some(CSV));
    let columns: Vec<(&str, &str)> = read.sheet.columns.iter().map(|c| (c.name.as_str(), c.kind.name())).collect();
    assert_eq!(columns, [("quarter", "string"), ("product", "string"), ("revenue", "number"), ("customers", "number")]);
    assert_eq!(read.sheet.rows.len(), 12);
    assert_eq!(read.sheet.rows[0], ["2025-Q4", "Core", "18.2", "1210"]);
    assert!(read.sheet.problems.is_empty());
    let none = edit(&dir, "q4", json!([]), false).unwrap_err();
    assert_eq!(none.message, "the deck has no data source `q4`: it has q3");
}

#[test]
fn a_cell_set_writes_that_field_and_nothing_else() {
    let dir = revenue("set");
    let was = csv(&dir);
    let deck = std::fs::read(dir.join("deck.json")).unwrap();
    // A dry run says what it would do, and writes nothing.
    let dry = edit(&dir, "q3", json!([{ "op": "set", "row": 0, "column": "revenue", "value": 18.5 }]), true).unwrap();
    assert!(!dry.edited && !dry.refused);
    assert_eq!(dry.sheet.rows[0][2], "18.5");
    assert_eq!(csv(&dir), was);
    let set =
        edit(&dir, "q3", json!([{ "op": "set", "row": 0, "column": "revenue", "value": "18.5" }]), false).unwrap();
    assert!(set.edited, "{set:?}");
    assert_eq!(csv(&dir), was.replacen("2025-Q4,Core,18.2,1210", "2025-Q4,Core,18.5,1210", 1));
    assert_eq!(std::fs::read(dir.join("deck.json")).unwrap(), deck, "the deck is as it was");
    assert_eq!(set.errors, 0);
}

#[test]
fn rows_are_added_and_taken_away_in_one_write() {
    let dir = revenue("rows");
    let was = csv(&dir);
    let edits = json!([
        { "op": "add", "values": { "quarter": "2026-Q4", "product": "Core", "revenue": 25.1, "customers": 1600 } },
        { "op": "remove", "row": 0 },
    ]);
    let done = edit(&dir, "q3", edits, false).unwrap();
    assert!(done.edited, "{done:?}");
    assert_eq!(done.sheet.rows.len(), 12);
    let first = was.lines().nth(1).unwrap();
    assert_eq!(csv(&dir), format!("{}2026-Q4,Core,25.1,1600\n", was.replacen(&format!("{first}\n"), "", 1)));
}

#[test]
fn what_a_column_refuses_and_what_would_leave_the_deck_invalid_are_refused() {
    let dir = revenue("refused");
    let was = csv(&dir);
    // A value its column refuses stops every edit, by its index.
    let edits = json!([
        { "op": "set", "row": 0, "column": "revenue", "value": "19" },
        { "op": "set", "row": 1, "column": "revenue", "value": "lots" },
    ]);
    let refused = edit(&dir, "q3", edits, false).unwrap_err();
    assert_eq!(refused.op, Some(1));
    assert!(refused.message.contains("`lots` is not a number"), "{}", refused.message);
    assert_eq!(csv(&dir), was);
    // A second Core in 2025-Q4: the chart's marks would not be told apart.
    let twice =
        edit(&dir, "q3", json!([{ "op": "set", "row": 1, "column": "product", "value": "Core" }]), false).unwrap();
    assert!(twice.refused && !twice.edited, "{twice:?}");
    assert!(twice.added.iter().any(|f| f.code == "E103"), "{:?}", twice.added);
    assert_eq!(twice.sheet.rows[1][1], "Pro", "the sheet is the source as it is");
    assert_eq!(csv(&dir), was);
}

#[test]
fn rows_written_inline_are_the_decks() {
    let dir = revenue("inline");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    deck["data"]["goals"] =
        json!({ "source": { "inline": [{ "year": "2026", "target": 80 }] }, "schema": { "target": "number" } });
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let set = edit(&dir, "goals", json!([{ "op": "set", "row": 0, "column": "target", "value": 95 }]), false).unwrap();
    assert!(set.edited && set.file.is_none(), "{set:?}");
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(after["data"]["goals"]["source"]["inline"], json!([{ "year": "2026", "target": 95 }]));
    assert_eq!(set.sheet.rows, [["2026", "95"]]);
    // A column renamed is renamed in each row, and in the schema, its place kept.
    let renamed = edit(&dir, "goals", json!([{ "op": "rename", "column": "target", "to": "goal" }]), false).unwrap();
    assert!(renamed.edited, "{renamed:?}");
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(after["data"]["goals"]["source"]["inline"], json!([{ "year": "2026", "goal": 95 }]));
    assert_eq!(after["data"]["goals"]["schema"], json!({ "goal": "number" }));
}

#[test]
fn a_cell_set_to_what_it_holds_writes_nothing() {
    let dir = revenue("same");
    let same =
        edit(&dir, "q3", json!([{ "op": "set", "row": 0, "column": "revenue", "value": "18.2" }]), false).unwrap();
    assert!(!same.edited && !same.refused, "{same:?}");
    assert_eq!(same.sheet.rows[0][2], "18.2");
}

#[test]
fn a_figure_that_quotes_the_data_is_set_again_with_its_claim() {
    // ADR-0019, PLAN 2.72: the title, in `revenue`, quotes Pro's Q3 revenue, and the beat that
    // shows it claims the figure.
    let dir = revenue("quote");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let quote = json!({ "data": "@q3", "row": { "quarter": "2026-Q3", "product": "Pro" }, "column": "revenue", "format": "$.1f" });
    deck["states"][1]["props"]["title"]["runs"] = json!([{ "text": "Pro hit " }, { "text": "$19.4", "quote": quote }]);
    deck["states"][1]["props"]["title"].as_object_mut().unwrap().shift_remove("text");
    deck["spine"]["sections"][1]["beats"][0]["claim"] = json!("Pro hit $19.4M in Q3.");
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let set = edit(&dir, "q3", json!([{ "op": "set", "row": 10, "column": "revenue", "value": 20 }]), false).unwrap();
    assert!(set.edited, "{set:?}");
    assert_eq!(set.quoted, ["title"]);
    let deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(deck["states"][1]["props"]["title"]["runs"][1]["text"], json!("$20.0"));
    assert_eq!(deck["spine"]["sections"][1]["beats"][0]["claim"], json!("Pro hit $20.0M in Q3."));
    assert!(set.added.iter().all(|f| f.code != "W427"), "{:?}", set.added);
}

#[test]
fn swapping_two_quotes_updates_the_original_words_once() {
    let dir = revenue("swap-quotes");
    let original = csv(&dir);
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let quote = |row| json!({ "data": "@q3", "row": row, "column": "revenue", "format": "$.1f" });
    let title = &mut deck["states"][1]["props"]["title"];
    title.as_object_mut().unwrap().shift_remove("text");
    title["runs"] = json!([
        { "text": "$23.9", "quote": quote(9) }, { "text": " vs " }, { "text": "$19.4", "quote": quote(10) }
    ]);
    deck["spine"]["sections"][1]["beats"][0]["claim"] = json!("Core $23.9M vs Pro $19.4M.");
    deck["states"][1]["notes"] = json!("Pro $19.4M, Core $23.9M. Repeat: $19.4M.");
    std::fs::write(&path, serde_json::to_vec(&deck).unwrap()).unwrap();
    let swap = json!([
        { "op": "set", "row": 9, "column": "revenue", "value": 19.4 },
        { "op": "set", "row": 10, "column": "revenue", "value": 23.9 }
    ]);
    let edited = edit(&dir, "q3", swap, false).unwrap();
    assert!(edited.edited, "{edited:?}");
    assert_eq!(edited.errors, 0);
    let deck: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let runs = &deck["states"][1]["props"]["title"]["runs"];
    assert_eq!(runs[0]["text"], "$19.4");
    assert_eq!(runs[2]["text"], "$23.9");
    assert_eq!(deck["spine"]["sections"][1]["beats"][0]["claim"], "Core $19.4M vs Pro $23.9M.", "cascaded swap");
    assert_eq!(deck["states"][1]["notes"], "Pro $23.9M, Core $19.4M. Repeat: $23.9M.");

    // Restoring the file outside the editor takes the reverse path through W427.
    std::fs::write(dir.join(CSV), original).unwrap();
    let fixed = scaena_ops::lint::lint_fix(&scaena_ops::open(&dir).unwrap()).unwrap();
    assert!(fixed.fixed.iter().any(|f| f.code == "W427"));
    assert!(fixed.findings.iter().all(|f| f.code != "W427"));
    let deck: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let runs = &deck["states"][1]["props"]["title"]["runs"];
    assert_eq!(runs[0]["text"], "$23.9");
    assert_eq!(runs[2]["text"], "$19.4");
    assert_eq!(deck["spine"]["sections"][1]["beats"][0]["claim"], "Core $23.9M vs Pro $19.4M.", "lost claim fix");
    assert_eq!(deck["states"][1]["notes"], "Pro $19.4M, Core $23.9M. Repeat: $19.4M.");
}

/// A quote that names its row by index keeps to that row as rows are added before it or taken
/// away (R1's agent dogfood 10: a month added at the top of a sheet set "Burn fell to $290K in
/// April", March's burn), and one on a row taken away quotes no more, its words as they were.
#[test]
fn a_figure_quoted_by_its_rows_index_keeps_to_its_row() {
    let dir = revenue("quote-index");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let quote = json!({ "data": "@q3", "row": 10, "column": "revenue", "format": "$.1f" });
    deck["states"][1]["props"]["title"]["runs"] = json!([{ "text": "Pro hit " }, { "text": "$19.4", "quote": quote }]);
    deck["states"][1]["props"]["title"].as_object_mut().unwrap().shift_remove("text");
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let read = || -> Value { serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap() };
    let run = |deck: &Value| deck["states"][1]["props"]["title"]["runs"][1].clone();
    // A row added at the top: the quote names row 11, and the figure is Pro's as it was.
    let row = json!({ "quarter": "2025-Q3", "product": "Pro", "revenue": 1 });
    let added = edit(&dir, "q3", json!([{ "op": "add", "row": 0, "values": row }]), false).unwrap();
    assert!(added.edited && added.quoted.is_empty() && added.unquoted.is_empty(), "{added:?}");
    assert_eq!((run(&read())["quote"]["row"].clone(), run(&read())["text"].clone()), (json!(11), json!("$19.4")));
    // Taken away again, and a row added after it: row 10 again, untouched by the second.
    let back = edit(&dir, "q3", json!([{ "op": "remove", "row": 0 }, { "op": "add", "values": row }]), false).unwrap();
    assert!(back.edited, "{back:?}");
    assert_eq!(run(&read())["quote"]["row"], json!(10));
    // Its own row taken away: the words stay, quoting nothing, and the result says so.
    let gone = edit(&dir, "q3", json!([{ "op": "remove", "row": 10 }]), false).unwrap();
    let said: Vec<(&str, &[usize], &str)> =
        gone.unquoted.iter().map(|u| (u.node.as_str(), u.slides.as_slice(), u.words.as_str())).collect();
    assert_eq!(said, [("title", &[2][..], "$19.4")], "{gone:?}");
    assert_eq!(gone.unquoted[0].said, "Slide 2's “$19.4” quotes the data no more");
    assert_eq!(run(&read()), json!({ "text": "$19.4" }));
}

#[test]
fn a_quoted_total_is_not_a_quote_of_the_first_input_row() {
    let dir = revenue("quote-count");
    let path = dir.join("deck.json");
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };
    let mut deck = read();
    deck["data"]["orders"] = json!({ "source": { "inline": [{ "id": "A" }, { "id": "B" }] } });
    let quote = json!({
        "data": "@orders", "dataTransform": [{ "aggregate": { "n": "count()" } }], "row": 0, "column": "n"
    });
    let title = &mut deck["states"][1]["props"]["title"];
    title.as_object_mut().unwrap().shift_remove("text");
    title["runs"] = json!([{ "text": "Orders: " }, { "text": "2", "quote": quote }]);
    deck["spine"]["sections"][1]["beats"][0]["claim"] = json!("Orders: 2");
    std::fs::write(&path, serde_json::to_vec(&deck).unwrap()).unwrap();
    for (change, count) in
        [(json!({ "op": "remove", "row": 0 }), "1"), (json!({ "op": "add", "row": 0, "values": { "id": "C" } }), "2")]
    {
        let result = edit(&dir, "orders", json!([change]), false).unwrap();
        assert!(result.edited && result.unquoted.is_empty(), "aggregate quote lost: {result:?}");
        let deck = read();
        let run = &deck["states"][1]["props"]["title"]["runs"][1];
        assert_eq!(run["quote"], quote);
        assert_eq!(run["text"], count);
        assert_eq!(deck["spine"]["sections"][1]["beats"][0]["claim"], format!("Orders: {count}"));
    }
}

#[test]
fn notes_and_descriptions_that_say_a_figure_follow_it() {
    // PLAN 2.90: where the quoted figure shows (`revenue`), its notes, the beat's notes, and the
    // chart's description say $19.4M too, and follow it; `intro`, where the title shows no figure,
    // keeps its notes.
    let dir = revenue("quote-words");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let quote = json!({ "data": "@q3", "row": { "quarter": "2026-Q3", "product": "Pro" }, "column": "revenue", "format": "$.1f" });
    deck["states"][1]["props"]["title"]["runs"] = json!([{ "text": "Pro hit " }, { "text": "$19.4", "quote": quote }]);
    deck["states"][1]["props"]["title"].as_object_mut().unwrap().shift_remove("text");
    deck["states"][1]["notes"] = json!("Pause on $19.4M: Pro's best quarter.");
    deck["states"][0]["notes"] = json!("Last year Pro was nowhere near $19.4M.");
    deck["spine"]["sections"][1]["beats"][0]["notes"] = json!("Say $19.4M slowly.");
    deck["nodes"]["rev"]["alt"] = json!("Quarterly revenue by product; Pro leads at $19.4M in Q3.");
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let set = edit(&dir, "q3", json!([{ "op": "set", "row": 10, "column": "revenue", "value": 20 }]), false).unwrap();
    assert!(set.edited, "{set:?}");
    let deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(deck["states"][1]["notes"], json!("Pause on $20.0M: Pro's best quarter."));
    assert_eq!(deck["spine"]["sections"][1]["beats"][0]["notes"], json!("Say $20.0M slowly."));
    assert_eq!(deck["nodes"]["rev"]["alt"], json!("Quarterly revenue by product; Pro leads at $20.0M in Q3."));
    assert_eq!(deck["states"][0]["notes"], json!("Last year Pro was nowhere near $19.4M."), "intro shows no figure");
}

/// The weather example, saved where a test may write it.
fn weather(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("data-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    let opts = SaveOptions { subset_fonts: false, now: "2026-10-15T20:00:00Z".into(), history: false };
    scaena_ops::open(Path::new("../../docs/examples/weather.deck.json")).unwrap().save(&dir, &opts).unwrap();
    dir
}

/// Rows fetched from a service and edited since say so (ADR-0030): `data_edit` sets the record's
/// `edited` in the same change, which the credit says, as CC BY asks.
#[test]
fn an_edit_of_fetched_rows_marks_them_edited() {
    let dir = weather("fetched");
    let edited = |dir: &Path| scaena_ops::open(dir).unwrap().deck.data["boston"].fetched().unwrap().edited;
    assert!(!edited(&dir));
    // A cell set to what it holds changes nothing, and marks nothing.
    let same =
        edit(&dir, "boston", json!([{ "op": "set", "row": 0, "column": "high", "value": 17.4 }]), false).unwrap();
    assert!(!same.edited && !edited(&dir), "{same:?}");
    let set = edit(&dir, "boston", json!([{ "op": "set", "row": 0, "column": "high", "value": 18 }]), false).unwrap();
    assert!(set.edited, "{set:?}");
    assert!(edited(&dir));
}

/// Lint judges a forecast's date only at a moment it is handed (ADR-0030, decision 8): the example
/// is kept as of its date, and once it is not, its days pass.
#[test]
fn lint_judges_a_forecasts_date_only_when_handed_one() {
    let dir = weather("dated");
    let later = scaena_core::fetched::moment("2026-10-20").unwrap();
    let w428 = |b: &scaena_ops::Bundle, now| {
        let linted = scaena_ops::lint::lint_at(b, now).unwrap();
        linted.findings.into_iter().filter(|f| f.code == "W428").collect::<Vec<_>>()
    };
    let b = scaena_ops::open(&dir).unwrap();
    assert!(w428(&b, Some(later)).is_empty(), "kept as of its date");
    let mut deck: Value = serde_json::from_slice(&std::fs::read(dir.join("deck.json")).unwrap()).unwrap();
    deck["data"]["boston"]["fetched"]["kept"] = json!(false);
    std::fs::write(dir.join("deck.json"), serde_json::to_vec_pretty(&deck).unwrap()).unwrap();
    let b = scaena_ops::open(&dir).unwrap();
    assert!(w428(&b, None).is_empty(), "no date without `now`");
    let at_fetch = scaena_core::fetched::moment("2026-10-15T23:00:00Z").unwrap();
    assert!(w428(&b, Some(at_fetch)).is_empty(), "the 15th still, in Boston");
    let found = w428(&b, Some(later));
    assert_eq!(found.len(), 1, "{found:#?}");
    let f = &found[0];
    assert_eq!(
        (f.node.as_deref(), f.state.as_deref(), f.refresh.as_deref(), f.fix.is_none()),
        (Some("week"), Some("week"), Some("boston"), true)
    );
}

#[test]
fn a_rename_cannot_switch_an_ascending_sort_to_a_different_column() {
    let dir = revenue("rename-sort");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    deck["nodes"]["rev"]["dataTransform"] = json!([{ "sort": ["quarter", "revenue"] }]);
    let original = serde_json::to_vec(&deck).unwrap();
    std::fs::write(&path, &original).unwrap();
    let data = csv(&dir);
    let edits = json!([
        { "op": "set", "row": 0, "column": "revenue", "value": 21 },
        { "op": "rename", "column": "revenue", "to": "-customers" }
    ]);
    let Err(why) = edit(&dir, "q3", edits, false) else { panic!("rename changed the sort") };
    assert_eq!(why.op, Some(1));
    assert!(why.message.contains("sort") && why.message.contains("-customers"), "{why}");
    assert_eq!(std::fs::read(path).unwrap(), original);
    assert_eq!(csv(&dir), data);
}

#[test]
fn a_column_renamed_is_renamed_through_the_deck() {
    // R1's dogfood 10, F7: a header renamed in its file left every chart that read it E103. A
    // rename names it anew in the file's header, the schema, the chart, its transform, and the
    // quote, in one edit, every other byte of the file as it was.
    let dir = revenue("rename");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let quote = json!({ "data": "@q3", "row": { "quarter": "2026-Q3", "product": "Pro" }, "column": "revenue", "format": "$.1f" });
    deck["states"][1]["props"]["title"]["runs"] = json!([{ "text": "Pro hit " }, { "text": "$19.4", "quote": quote }]);
    deck["states"][1]["props"]["title"].as_object_mut().unwrap().shift_remove("text");
    deck["nodes"]["rev"]["dataTransform"] = json!([{ "filter": "revenue > 0" }]);
    deck["overrides"] = json!({
        "rev": { "y": { "field": "revenue" }, "dataTransform": [{ "filter": "revenue >= 0" }] },
        "title": { "runs": [{ "text": "$19.4", "quote": quote }] }
    });
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let was = csv(&dir);
    let renamed =
        edit(&dir, "q3", json!([{ "op": "rename", "column": "revenue", "to": "revenue_musd" }]), false).unwrap();
    assert!(renamed.edited && !renamed.refused, "{renamed:?}");
    assert!(renamed.added.iter().all(|f| f.code != "E103"), "{:?}", renamed.added);
    assert_eq!(csv(&dir), was.replacen("revenue", "revenue_musd", 1), "the header alone");
    let deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(deck["data"]["q3"]["schema"]["revenue_musd"], json!("number"));
    assert!(deck["data"]["q3"]["schema"].get("revenue").is_none());
    assert_eq!(deck["nodes"]["rev"]["y"]["field"], json!("revenue_musd"));
    assert_eq!(deck["nodes"]["rev"]["dataTransform"], json!([{ "filter": "revenue_musd > 0" }]));
    assert_eq!(deck["states"][1]["props"]["title"]["runs"][1]["quote"]["column"], json!("revenue_musd"));
    assert_eq!(deck["overrides"]["rev"]["y"]["field"], "revenue_musd");
    assert_eq!(deck["overrides"]["rev"]["dataTransform"][0]["filter"], "revenue_musd >= 0");
    assert_eq!(deck["overrides"]["title"]["runs"][0]["quote"]["column"], "revenue_musd");
    // A name the source has already, or a column it has not, is refused, naming why.
    let taken = edit(&dir, "q3", json!([{ "op": "rename", "column": "product", "to": "quarter" }]), false);
    assert!(taken.unwrap_err().message.contains("has a column `quarter` already"));
    let none = edit(&dir, "q3", json!([{ "op": "rename", "column": "revenue", "to": "r" }]), false);
    assert!(none.unwrap_err().message.contains("has no column `revenue`"));
}

#[test]
fn words_that_still_write_an_edited_cells_old_value_are_said_and_left() {
    // R1's dogfood 10: a figure written in words, not quoted, is not set again by a data edit;
    // the edit says where it still stands, by slide, and changes no word of it.
    let dir = revenue("stale");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    deck["states"][1]["notes"] = json!("Core opened at 18.2 in Q4.");
    deck["spine"]["sections"][1]["beats"][0]["claim"] = json!("Core began at 18.2 and Pro drove the rest.");
    deck["states"][3]["notes"] = json!("18.25 is another figure, and 118.2 another.");
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let set =
        edit(&dir, "q3", json!([{ "op": "set", "row": 0, "column": "revenue", "value": "18.5" }]), false).unwrap();
    assert!(set.edited, "{set:?}");
    let said: Vec<&str> = set.stale.iter().map(|s| s.said.as_str()).collect();
    assert_eq!(said, ["Slide 2's notes still say 18.2", "Slide 2's claim still says 18.2"], "{:?}", set.stale);
    assert_eq!((set.stale[0].was.as_str(), set.stale[0].now.as_str()), ("18.2", "18.5"));
    // No word is changed.
    let after: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(after["states"][1]["notes"], json!("Core opened at 18.2 in Q4."));
    // A cell set to what it held, or a figure no word writes, says nothing.
    let none = edit(&dir, "q3", json!([{ "op": "set", "row": 1, "column": "customers", "value": "999" }]), false);
    assert!(none.unwrap().stale.is_empty());
}

#[test]
fn a_number_is_found_with_its_thousands_grouped_too() {
    let dir = revenue("stale-grouped");
    let path = dir.join("deck.json");
    let mut deck: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    deck["states"][2]["notes"] = json!("We closed with 1,210 customers on Core.");
    std::fs::write(&path, serde_json::to_string_pretty(&deck).unwrap()).unwrap();
    let set =
        edit(&dir, "q3", json!([{ "op": "set", "row": 0, "column": "customers", "value": "1250" }]), false).unwrap();
    let said: Vec<&str> = set.stale.iter().map(|s| s.said.as_str()).collect();
    assert_eq!(said, ["Slide 2's notes still say 1,210"], "{:?}", set.stale);
}
