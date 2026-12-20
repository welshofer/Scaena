//! Copy that quotes data (SPEC §3.5, ADR-0019, PLAN 2.72): a run's `quote` names a cell of a
//! data source, and its `text` is the figure as last set. [`value`] reads what the data gives
//! now; [`stale`] finds each figure that differs, with the words that hold the old one where the
//! text shows (beats' claims and notes, states' notes, nodes' descriptions), and [`requote`] is
//! the patch that sets them again, which every write through `scaena-ops` makes.

use crate::Deck;
use crate::data::{self, DataError, Datum, SourceFiles};
use crate::format::{DateFormat, Locale, NumberFormat};
use crate::model::values::{Quote, QuoteKey, QuoteRow};
use crate::patch::JsonOp;
use crate::transform;
use serde_json::Value;

/// Why a quote gives no value: a lint code (E102, E103, or E106), where in the quote, from it
/// down (`column`, `row/quarter`, `dataTransform/0/filter`), and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    pub at: String,
    pub message: String,
}

fn problem(code: &'static str, at: impl Into<String>, message: impl Into<String>) -> Problem {
    Problem { code, at: at.into(), message: message.into() }
}

/// The figure `quote` gives in `deck` with its data `files`: its cell, written by its format.
/// `Err(None)` where the source itself does not read (a file not there, or a value that does
/// not fit its column), which validation reports at the source.
pub fn value(deck: &Deck, files: &dyn SourceFiles, quote: &Quote) -> Result<String, Option<Problem>> {
    let name = quote.data.strip_prefix('@').unwrap_or(&quote.data);
    let table = match data::load(deck, files, name) {
        Ok(table) => table,
        Err(DataError::Unknown(_)) => {
            let names: Vec<String> = deck.data.keys().map(|k| format!("`@{k}`")).collect();
            let has = if names.is_empty() { "it has none".into() } else { format!("it has {}", names.join(", ")) };
            return Err(Some(problem("E102", "data", format!("a quote reads unknown data source `@{name}`: {has}"))));
        }
        Err(_) => return Err(None),
    };
    let read = if quote.data_transform.is_some() {
        format!("`@{name}` after its `dataTransform`")
    } else {
        format!("`@{name}`")
    };
    let table = match &quote.data_transform {
        Some(steps) => transform::apply(table, steps).map_err(|e| {
            let rest: String = e.at.iter().map(|k| format!("/{k}")).collect();
            let code = if e.data { "E103" } else { "E106" };
            Some(problem(code, format!("dataTransform/{}{rest}", e.step), format!("`@{name}`: {e}")))
        })?,
        None => table,
    };
    let columns = || table.columns.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ");
    let rows = table.rows.len();
    let row = match &quote.row {
        None if rows == 1 => 0,
        None => {
            return Err(Some(problem(
                "E103",
                "row",
                format!("{read} has {rows} rows: a quote names its `row`, by its values or its index"),
            )));
        }
        Some(QuoteRow::Index(i)) => {
            let at = if *i < 0 { rows as i64 + i } else { *i };
            if at < 0 || at >= rows as i64 {
                return Err(Some(problem("E103", "row", format!("{read} has no row {i}: it has {rows}"))));
            }
            at as usize
        }
        Some(QuoteRow::Keys(keys)) => {
            let mut found: Vec<usize> = (0..rows).collect();
            for (column, key) in keys {
                let Some(c) = table.column(column) else {
                    return Err(Some(problem(
                        "E103",
                        format!("row/{column}"),
                        format!("{read} has no column `{column}`; it has {}", columns()),
                    )));
                };
                found.retain(|&r| holds(&table.rows[r][c], key));
            }
            let said = || {
                keys.iter()
                    .map(|(c, k)| {
                        format!(
                            "`{c}` {}",
                            match k {
                                QuoteKey::Text(t) => format!("`{t}`"),
                                QuoteKey::Number(n) => n.to_string(),
                                QuoteKey::Bool(b) => b.to_string(),
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" and ")
            };
            match found.as_slice() {
                [one] => *one,
                [] => return Err(Some(problem("E103", "row", format!("{read} has no row with {}", said())))),
                many => {
                    return Err(Some(problem(
                        "E103",
                        "row",
                        format!("{read} has {} rows with {}: a quote reads one", many.len(), said()),
                    )));
                }
            }
        }
    };
    let Some(c) = table.column(&quote.column) else {
        return Err(Some(problem(
            "E103",
            "column",
            format!("{read} has no column `{}`; it has {}", quote.column, columns()),
        )));
    };
    let locale = Locale::of(deck.meta.as_ref().and_then(|m| m.lang.as_deref()));
    let datum = &table.rows[row][c];
    let column = &quote.column;
    match (datum, &quote.format) {
        (Datum::Null, _) => Err(Some(problem("E103", "column", format!("`{column}` of that row of {read} is empty")))),
        (Datum::Number(x), Some(spec)) => {
            let format = NumberFormat::parse(spec).map_err(|e| Some(problem("E106", "format", e.0)))?;
            Ok(format.format(*x, locale))
        }
        (Datum::Date(t), Some(spec)) => {
            let format = DateFormat::parse(spec).map_err(|e| Some(problem("E106", "format", e.0)))?;
            Ok(format.format(*t, locale))
        }
        (_, Some(_)) => Err(Some(problem(
            "E103",
            "format",
            format!("`{column}` of {read} is not a number or a date: a `format` writes those"),
        ))),
        (Datum::Number(x), None) => Ok(crate::format::format_number(*x, locale)),
        (datum, None) => Ok(datum.label()),
    }
}

/// Whether `datum` is the value `key` finds a row by: a number equal to it, a boolean, or, for
/// text, a cell that reads as it (a date in ISO 8601, as a chart writes a category).
fn holds(datum: &Datum, key: &QuoteKey) -> bool {
    match (datum, key) {
        (Datum::Number(x), QuoteKey::Number(n)) => x == n,
        (Datum::Bool(x), QuoteKey::Bool(b)) => x == b,
        (Datum::Null, _) => false,
        (datum, QuoteKey::Text(t)) => datum.label() == *t,
        _ => false,
    }
}

/// A run that quotes: the text node it is in, the pointer to the run, and the run.
pub struct Quoted<'a> {
    pub node: &'a str,
    pub path: String,
    pub run: &'a Value,
}

/// Every run with a `quote` in `doc` (a deck as JSON): in a node's own props, each state's
/// delta, and the deck's overrides.
pub fn quoted(doc: &Value) -> Vec<Quoted<'_>> {
    let esc = |s: &str| s.replace('~', "~0").replace('/', "~1");
    let mut texts: Vec<(&str, &Value, String)> = Vec::new();
    for (id, node) in doc.get("nodes").and_then(Value::as_object).into_iter().flatten() {
        texts.push((id, node, format!("/nodes/{}", esc(id))));
    }
    for (i, state) in doc.get("states").and_then(Value::as_array).into_iter().flatten().enumerate() {
        for (id, props) in state.get("props").and_then(Value::as_object).into_iter().flatten() {
            texts.push((id, props, format!("/states/{i}/props/{}", esc(id))));
        }
    }
    for (id, over) in doc.get("overrides").and_then(Value::as_object).into_iter().flatten() {
        texts.push((id, over, format!("/overrides/{}", esc(id))));
    }
    let mut out = Vec::new();
    for (node, props, path) in texts {
        for (k, run) in props.get("runs").and_then(Value::as_array).into_iter().flatten().enumerate() {
            if run.get("quote").is_some_and(Value::is_object) {
                out.push(Quoted { node, path: format!("{path}/runs/{k}"), run });
            }
        }
    }
    out
}

/// A quoted figure the data no longer gives: the run, its text, and the figure now, with the
/// words that hold the old figure as a word where the text shows, written again.
#[derive(Debug, Clone, PartialEq)]
pub struct Stale {
    pub node: String,
    /// Pointer to the run.
    pub path: String,
    pub was: String,
    pub now: String,
    /// Each word that says the figure: the claim and the notes of each beat whose states show the
    /// text (ADR-0019), and (PLAN 2.90) the notes of each state that shows it and the description
    /// (`alt`) of each node shown with it, wherever each is written.
    pub words: Vec<Said>,
}

/// Words that say a quoted figure, written again with the figure as the data now gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// Pointer to the words: `/spine/sections/0/beats/1/claim`, `/states/2/notes`,
    /// `/nodes/rev/alt`.
    pub path: String,
    /// The words with the figure set again.
    pub text: String,
    /// Before any of the figures in this field were updated together.
    original: String,
    /// What they are, as a person reads it: `beat doubled's claim`, `revenue's notes`, `rev's
    /// description`.
    pub what: String,
}

/// Each quoted figure in `deck` (`doc`, as JSON) that its data, `files`, no longer gives. A
/// quote that gives no value is validation's to report, and is passed over here.
pub fn stale(deck: &Deck, doc: &Value, files: &dyn SourceFiles) -> Vec<Stale> {
    let runs = quoted(doc);
    if runs.is_empty() {
        return Vec::new();
    }
    let snapshots = crate::resolve_states(deck).unwrap_or_default();
    let mut out: Vec<Stale> = Vec::new();
    for q in runs {
        let Some(quote) = q.run.get("quote").and_then(|v| serde_json::from_value::<Quote>(v.clone()).ok()) else {
            continue;
        };
        let Ok(now) = value(deck, files, &quote) else { continue };
        let was = q.run.get("text").and_then(Value::as_str).unwrap_or_default();
        if now == was {
            continue;
        }
        // The words where the text shows: each beat's claim and notes, each state's notes, and
        // the description of each node shown with it.
        let says = |props: &crate::document::Props| {
            let runs = props.get("runs").and_then(Value::as_array);
            runs.is_some_and(|runs| runs.iter().any(|r| r.get("quote") == q.run.get("quote")))
        };
        let showing: Vec<&str> =
            (snapshots.iter()).filter(|s| s.nodes.get(q.node).is_some_and(says)).map(|s| s.state_id.as_str()).collect();
        let mut words = Vec::new();
        let mut say = |path: String, written: Option<&str>, what: String| {
            if let Some(original) = written
                && let Some(text) = replaced(original, was, &now)
            {
                words.push(Said { path, text, original: original.to_string(), what });
            }
        };
        for (si, section) in deck.spine.iter().flat_map(|s| s.sections.iter()).enumerate() {
            for (bi, beat) in section.beats.iter().enumerate() {
                if !beat.states.iter().any(|s| showing.contains(&s.as_str())) {
                    continue;
                }
                let at = format!("/spine/sections/{si}/beats/{bi}");
                say(format!("{at}/claim"), Some(&beat.claim), format!("beat {}'s claim", beat.id));
                say(format!("{at}/notes"), beat.notes.as_deref(), format!("beat {}'s notes", beat.id));
            }
        }
        let esc = |s: &str| s.replace('~', "~0").replace('/', "~1");
        let mut shown: Vec<&str> = Vec::new();
        for (i, state) in doc.get("states").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let Some(id) = state.get("id").and_then(Value::as_str) else { continue };
            if !showing.contains(&id) {
                continue;
            }
            say(format!("/states/{i}/notes"), state.get("notes").and_then(Value::as_str), format!("{id}'s notes"));
            let snap = snapshots.iter().find(|s| s.state_id == id);
            for node in snap.into_iter().flat_map(|s| s.nodes.keys()) {
                if !shown.contains(&node.as_str()) {
                    shown.push(node);
                }
                let delta = state.get("props").and_then(|p| p.get(node));
                let path = format!("/states/{i}/props/{}/alt", esc(node));
                say(path, alt(delta), format!("{node}'s description in {id}"));
            }
        }
        for node in shown {
            let own = doc.get("nodes").and_then(|n| n.get(node));
            say(format!("/nodes/{}/alt", esc(node)), alt(own), format!("{node}'s description"));
            let over = doc.get("overrides").and_then(|o| o.get(node));
            say(format!("/overrides/{}/alt", esc(node)), alt(over), format!("{node}'s description"));
        }
        out.push(Stale { node: q.node.to_string(), path: q.path, was: was.to_string(), now, words });
    }
    out
}

/// A node's description where `props` (its own, a state's delta, or its overrides) write one.
fn alt(props: Option<&Value>) -> Option<&str> {
    props.and_then(|p| p.get("alt")).and_then(Value::as_str)
}

/// The patch that sets each figure `stale` found again, and each word that says it with it.
pub fn requote(stale: &[Stale]) -> Vec<JsonOp> {
    let mut ops = Vec::new();
    for s in stale {
        ops.push(JsonOp::Replace { path: format!("{}/text", s.path), value: Value::String(s.now.clone()) });
    }
    for (path, text) in requoted_words(stale) {
        ops.push(JsonOp::Replace { path: path.to_string(), value: Value::String(text) });
    }
    ops
}

/// Each field with all its figures updated. W427 reports the figures individually,
/// but fixes that replace the same field must all write the same words.
pub fn requoted_words(stale: &[Stale]) -> indexmap::IndexMap<&str, String> {
    let mut words = indexmap::IndexMap::<&str, (&Said, Vec<&Stale>)>::new();
    for s in stale {
        for said in &s.words {
            words.entry(&said.path).or_insert_with(|| (said, Vec::new())).1.push(s);
        }
    }
    let mut updated = indexmap::IndexMap::new();
    for (path, (said, changes)) in words {
        let text = if changes.len() == 1 {
            said.text.clone()
        } else {
            // A swap must not rewrite the figure just inserted. Match the original words,
            // preferring the longest match at the same position, then the first quote.
            let mut spans = Vec::new();
            for change in changes {
                for at in places(&said.original, &change.was) {
                    spans.push((at, at + change.was.len(), change.now.as_str()));
                }
            }
            crate::sort::by_key(&mut spans, |&(at, end, _)| (at, std::cmp::Reverse(end)));
            rewritten(&said.original, spans)
        };
        updated.insert(path, text);
    }
    updated
}

/// `text` with each place `was` stands as a word in it written `now`, or `None` where it stands
/// nowhere (see [`places`]).
pub fn replaced(text: &str, was: &str, now: &str) -> Option<String> {
    let at = places(text, was);
    (!at.is_empty()).then(|| rewritten(text, at.into_iter().map(|i| (i, i + was.len(), now))))
}

fn rewritten<'a>(text: &str, spans: impl IntoIterator<Item = (usize, usize, &'a str)>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    for (at, end, now) in spans {
        if at >= rest {
            out.push_str(&text[rest..at]);
            out.push_str(now);
            rest = end;
        }
    }
    out.push_str(&text[rest..]);
    out
}

/// Whether a digit before `mark` continues into `rest`. A nonbreaking space can
/// also introduce a unit, so count it only before a group of three digits.
fn continues_number(mark: char, rest: &str) -> bool {
    match mark {
        '.' | ',' => rest.as_bytes().first().is_some_and(u8::is_ascii_digit),
        '\u{a0}' | '\u{202f}' => rest.bytes().take(4).take_while(u8::is_ascii_digit).count() == 3,
        _ => false,
    }
}

/// Where `was` stands as a word in `text`, by byte, each after the last. A word is not inside
/// another, nor a number inside a longer one (`4.2` in `14.25`); a unit may follow a number
/// (`$4.2M`).
pub fn places(text: &str, was: &str) -> Vec<usize> {
    if was.is_empty() {
        return Vec::new();
    }
    let word = |c: char| c.is_alphanumeric();
    let mut out = Vec::new();
    let mut rest = 0;
    for (at, _) in text.match_indices(was) {
        if at < rest {
            continue;
        }
        let mut before = text[..at].chars().rev();
        let mut after = text[at + was.len()..].chars();
        let next = after.next();
        let joined_before = match before.next() {
            Some(c) if continues_number(c, &text[at..]) => before.next().is_some_and(|c| c.is_ascii_digit()),
            Some(c) => word(c) && was.chars().next().is_some_and(word),
            None => false,
        };
        // A figure that ends in a digit may take a unit after it (`$4.2M`, `12%`), not more digits.
        let last = was.chars().next_back();
        let joined_after = match next {
            Some(c) if c.is_numeric() => last.is_some_and(word),
            Some(c) if c.is_alphabetic() => last.is_some_and(char::is_alphabetic),
            Some(c) if matches!(c, '.' | ',') || last.is_some_and(|c| c.is_ascii_digit()) => {
                continues_number(c, after.as_str())
            }
            _ => false,
        };
        if joined_before || joined_after {
            continue;
        }
        out.push(at);
        rest = at + was.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::replaced;

    #[test]
    fn a_fraction_or_group_of_digits_is_not_a_separate_figure() {
        let sentence = "1.25, 1,25 and 25%. Then 25M.";
        assert_eq!(replaced(sentence, "25", "30").as_deref(), Some("1.25, 1,25 and 30%. Then 30M."), "fraction");
        for gap in [",", ".", "\u{a0}", "\u{202f}"] {
            let grouped = format!("12{gap}345");
            assert_eq!(replaced(&grouped, "345", "7"), None);
            assert_eq!(replaced(&grouped, "12", "7"), None);
        }
        assert_eq!(replaced("12 345 or 12\u{a0}days", "12", "8").as_deref(), Some("8 345 or 8\u{a0}days"));
    }

    #[test]
    fn a_figure_is_replaced_as_a_word() {
        assert_eq!(replaced("Revenue hit $4.2M in Q3.", "$4.2M", "$5.1M").as_deref(), Some("Revenue hit $5.1M in Q3."));
        assert_eq!(replaced("Up 14.25 points", "4.2", "5"), None);
        assert_eq!(replaced("4.2 then 4.25", "4.2", "5").as_deref(), Some("5 then 4.25"));
        assert_eq!(replaced("Q3 and Q30", "Q3", "Q4").as_deref(), Some("Q4 and Q30"));
        assert_eq!(replaced("nothing here", "4.2", "5"), None);
        assert_eq!(replaced("Pro hit $19.4M.", "$19.4", "$20.0").as_deref(), Some("Pro hit $20.0M."));
    }
}
