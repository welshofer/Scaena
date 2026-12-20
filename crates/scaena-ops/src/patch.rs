//! Patch a deck (PLAN 1.16, SPEC §7.3): JSON Patch and semantic ops, compiled against the
//! deck, checked as `validate` checks a bundle, and written canonically unless that adds a
//! validation finding.

use crate::lint::{View, Why, Write, errors, lint, lint_in, lint_validated, write};
use crate::{Bundle, Context, OpsError};
use scaena_core::lint::{Delta, delta};
use scaena_core::model::theme::Furniture;
use scaena_core::patch::{JsonOp, Renamed};
use scaena_core::validate::{BundleFiles, validate_bundle};
use scaena_core::{Deck, Finding};
use scaena_engine::cascade::with_overrides;
use scaena_engine::theme::Theme;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// What a patch did, or would do.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Patched {
    /// Whether the deck was written: not under a dry run, nor when the patch was refused.
    pub applied: bool,
    /// The patch as RFC 6902, in order.
    pub patch: Vec<JsonOp>,
    /// What `validate` and `lint` find after the patch that they did not before.
    pub added: Vec<Finding>,
    /// What they found before that they do not after.
    pub removed: Vec<Finding>,
    /// The findings that are errors, after.
    pub errors: usize,
    /// The states it changes, by id: each whose nodes, resolved with the deck's overrides,
    /// or whose layout, transition, choreography, hold, notes, or slide number and footer are
    /// not as they were, and each it adds. None when it is refused.
    pub states: Vec<String>,
    /// Each beat whose claim its slide said before the patch and says no more, with the patch
    /// that sets the claim to what the slide says now (lift-up FUNC-2). Left out when none; not
    /// worked out for an edit as it is typed, which an editor asks of the whole burst.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restated: Vec<scaena_core::claims::Restated>,
    /// With a `fold_slide`, what it folds where, as the editors' Fold Into Slide N says it
    /// before and after (agent dogfood 7). Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folded: Option<Fold>,
    /// Refused: the patch would have added a validation finding (in `added`).
    #[serde(skip)]
    pub refused: bool,
}

/// What a `fold_slide` folds where: the slide it joins, by its first state, and where the folded
/// slide's words go there, said in a person's words, beforehand on a dry run and as done after.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, JsonSchema)]
pub struct Fold {
    /// The first state of the slide it folds into.
    pub into: String,
    /// Where its words go: that slide's place for words, or, where it has none, its notes.
    pub to: crate::states::FoldsTo,
    /// "Folds slide 7 into slide 6: its words join that slide's place for words, …".
    pub says: String,
}

/// Apply `ops` (a patch: a JSON array of ops) to the bundle's deck, all or none. An op that
/// does not apply stops it with `op`, its index; a patch that would make the deck invalid is
/// refused. Neither, nor a dry run, writes anything.
pub fn patch(b: &Bundle, ops: &Value, dry_run: bool) -> Result<Patched, OpsError> {
    patch_as(b, ops, dry_run, None)
}

/// What `deck_patch` says a patch did (dogfood 3): the semantic ops it was given, as given, and
/// what changed in the deck's slides and its story, with the patch compiled to JSON Patch only
/// when asked for (`verbose`), since a structural op compiles to whole arrays: 59 KB for seven
/// slides removed.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Reported {
    /// Whether the deck was written: not under a dry run, nor when the patch was refused.
    pub applied: bool,
    /// With `verbose`, the semantic ops given (SPEC §7.3), in order, as given: an agent has them
    /// already, and their values (a slide's notes, a text's words) can be long (agent dogfood 2).
    /// JSON Patch ops are counted in `summary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ops: Option<Vec<Value>>,
    /// What changed in the deck's slides and its story.
    pub summary: Summary,
    /// With `verbose`, the patch as RFC 6902, in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<Vec<JsonOp>>,
    /// What `validate` and `lint` find after the patch that they did not before.
    pub added: Vec<Finding>,
    /// What they found before that they do not after.
    pub removed: Vec<Finding>,
    /// The findings that are errors, after.
    pub errors: usize,
    /// The states it changes, by id, as [`Patched`] says them.
    pub states: Vec<String>,
    /// Each beat whose claim its slide said before the patch and says no more, as [`Patched`]
    /// says them (lift-up FUNC-2). Left out when none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restated: Vec<scaena_core::claims::Restated>,
    /// With a `fold_slide`, what it folds where ([`Patched::folded`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folded: Option<Fold>,
}

/// What a patch changed in a deck's slides, each by the id of its first state, and in its
/// spine's beats, each by its id: what was added, taken away, moved among the rest, or, a beat,
/// told otherwise (its claim, states, evidence, notes, or time). Each list is in the deck's order,
/// and left out when empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
pub struct Summary {
    /// How many of the ops given were JSON Patch.
    #[serde(skip_serializing_if = "is_zero")]
    pub json_patch: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slides_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slides_removed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slides_moved: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats_added: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats_removed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats_moved: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats_changed: Vec<String>,
    /// Each field of the brief (`meta.narrative.brief`) the patch set, took away, or changed, by
    /// its name as the deck writes it (`desiredOutcomes`), so a `brief` op says what it took
    /// (agent dogfood 7: one answered `{}`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub brief: Vec<String>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// RFC 6902's ops; every other op is a semantic one.
const JSON_PATCH: [&str; 6] = ["add", "remove", "replace", "move", "copy", "test"];

impl Reported {
    /// `patched`, made of `ops` on `before`, reported: `after` is the deck it made, if it made one.
    pub fn of(before: &Deck, after: Option<&Deck>, ops: &Value, patched: Patched, verbose: bool) -> Reported {
        let given = ops.as_array().map(Vec::as_slice).unwrap_or_default();
        let json_patch = |op: &Value| op.get("op").and_then(Value::as_str).is_some_and(|op| JSON_PATCH.contains(&op));
        let mut summary = after.map(|after| summary(before, after)).unwrap_or_default();
        summary.json_patch = given.iter().filter(|op| json_patch(op)).count();
        Reported {
            applied: patched.applied,
            ops: verbose.then(|| given.iter().filter(|op| !json_patch(op)).cloned().collect()),
            summary,
            patch: verbose.then_some(patched.patch),
            added: patched.added,
            removed: patched.removed,
            errors: patched.errors,
            states: patched.states,
            restated: patched.restated,
            folded: patched.folded,
        }
    }
}

/// [`patch`] as `deck_patch` reports it ([`Reported`]).
pub fn reported(b: &Bundle, ops: &Value, dry_run: bool, verbose: bool) -> Result<Reported, OpsError> {
    let (mut patched, made) = patching(b, ops, None)?;
    let after = made.as_ref().map(|w| w.deck.clone());
    match made {
        Some(made) if !dry_run => write(b, made)?,
        _ => patched.applied &= !dry_run,
    }
    Ok(Reported::of(&b.deck, after.as_ref(), ops, patched, verbose))
}

/// What changed from `before` to `after` in its slides and its beats ([`Summary`]).
pub fn summary(before: &Deck, after: &Deck) -> Summary {
    let slides = |d: &Deck| {
        let mut ids: Vec<String> = Vec::new();
        for s in &d.states {
            let slide = s.slide.clone().unwrap_or_else(|| s.id.clone());
            if !ids.contains(&slide) {
                ids.push(slide);
            }
        }
        ids
    };
    let beats = |d: &Deck| -> Vec<(String, Value)> {
        let all = d.spine.iter().flat_map(|s| &s.sections).flat_map(|s| &s.beats);
        all.map(|b| (b.id.clone(), serde_json::to_value(b).unwrap_or_default())).collect()
    };
    let (was, is) = (slides(before), slides(after));
    let (told, tells) = (beats(before), beats(after));
    let ids = |b: &[(String, Value)]| b.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
    let (slides_moved, beats_moved) = (moved(&was, &is), moved(&ids(&told), &ids(&tells)));
    Summary {
        json_patch: 0,
        slides_added: is.iter().filter(|s| !was.contains(s)).cloned().collect(),
        slides_removed: was.iter().filter(|s| !is.contains(s)).cloned().collect(),
        slides_moved,
        beats_added: tells
            .iter()
            .filter(|(id, _)| !told.iter().any(|(t, _)| t == id))
            .map(|(id, _)| id.clone())
            .collect(),
        beats_removed: told
            .iter()
            .filter(|(id, _)| !tells.iter().any(|(t, _)| t == id))
            .map(|(id, _)| id.clone())
            .collect(),
        beats_moved,
        beats_changed: tells
            .iter()
            .filter(|(id, beat)| told.iter().any(|(t, was)| t == id && was != beat))
            .map(|(id, _)| id.clone())
            .collect(),
        brief: briefed(before, after),
    }
}

/// The fields of the brief that differ from `before` to `after`, in the order `after` writes them,
/// then those `after` took away.
fn briefed(before: &Deck, after: &Deck) -> Vec<String> {
    let brief = |d: &Deck| {
        let meta = serde_json::to_value(&d.meta).unwrap_or_default();
        meta.pointer("/narrative/brief").and_then(Value::as_object).cloned().unwrap_or_default()
    };
    let (was, is) = (brief(before), brief(after));
    let mut changed: Vec<String> =
        (is.iter()).filter(|(k, v)| was.get(*k) != Some(v)).map(|(k, _)| k.clone()).collect();
    changed.extend(was.keys().filter(|k| !is.contains_key(*k)).cloned());
    changed
}

/// Of the ids in both `was` and `is`, those that moved among the rest: each outside the longest
/// run of them both keep in order, in `is`'s order. One slide moved is one id, not every slide it
/// passed.
fn moved(was: &[String], is: &[String]) -> Vec<String> {
    let a: Vec<&String> = was.iter().filter(|id| is.contains(id)).collect();
    let b: Vec<&String> = is.iter().filter(|id| was.contains(id)).collect();
    // The longest common subsequence, by its table of lengths, then walked back.
    let mut table = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut kept) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            kept.push(b[j]);
            (i, j) = (i + 1, j + 1);
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    b.into_iter().filter(|id| !kept.contains(id)).cloned().collect()
}

/// [`patch`], recorded in the bundle's history as `what`; without it, by its ops' names.
pub(crate) fn patch_as(b: &Bundle, ops: &Value, dry_run: bool, what: Option<&str>) -> Result<Patched, OpsError> {
    let (mut patched, deck) = patching(b, ops, what)?;
    match deck {
        Some(deck) if !dry_run => write(b, deck)?,
        _ => patched.applied &= !dry_run,
    }
    Ok(patched)
}

/// [`patch`] with nothing written: what the patch does, and the deck to write, if it
/// changes it and is not refused. A client that keeps its bundle in memory writes it there
/// (the web page's assistant, PLAN 2.6). `what` names the change in the bundle's history;
/// without it, its ops' names do.
pub fn patching(b: &Bundle, ops: &Value, what: Option<&str>) -> Result<(Patched, Option<Write>), OpsError> {
    made(b, ops, what, Judge::Whole, None, BTreeMap::new())
}

/// [`patching`] with `files` joining the bundle in the same change: the patch is checked as
/// though they were there, and they are written with the deck (a map's picture, ADR-0030).
pub fn patching_with(
    b: &Bundle,
    ops: &Value,
    what: Option<&str>,
    files: BTreeMap<String, Vec<u8>>,
) -> Result<(Patched, Option<Write>), OpsError> {
    made(b, ops, what, Judge::Whole, None, files)
}

/// [`patching`] in an editor that keeps its engine between edits (ADR-0021): checked, and
/// refused, as a patch is, with validation and the document rules on the whole deck, and the
/// layout rules on the states the patch reaches alone, laid out by `layout` (a deck, its theme,
/// and the states' ids): each state it changes, and each whose cue starts from one it changes
/// or from another state than it did, before it and after. So `added`, `removed`, and `errors`
/// say what lint finds in those states, which every other state shows as it did, and an edit
/// costs what the states it changes cost, however long the deck. A patch that changes what the
/// deck holds besides its states and nodes (its theme, canvas, formats, fonts, data, or
/// furniture), or whether it runs on its own, reaches every state. `validated` is what
/// validation found in `b`'s deck where the editor knows it already, having compiled that deck
/// against these files: it is not validated again.
pub fn editing(
    b: &Bundle,
    ops: &Value,
    what: Option<&str>,
    validated: Option<Vec<Finding>>,
    mut layout: impl FnMut(&Deck, &Theme, &[&str]) -> Result<Vec<Finding>, OpsError>,
) -> Result<(Patched, Option<Write>), OpsError> {
    made(b, ops, what, Judge::Reached(&mut layout), validated, BTreeMap::new())
}

/// [`patching`] for an edit made as it is typed, a keystroke at a time (ADR-0013, PLAN
/// 2.32): validated, and refused as a patch is, but not linted, so `added` and `removed`
/// say only what validation finds. The editor lints the state it shows once the deck is
/// written, as it does after a keystroke in the source. `validated` is as [`editing`] takes it.
pub fn typing(
    b: &Bundle,
    ops: &Value,
    what: Option<&str>,
    validated: Option<Vec<Finding>>,
) -> Result<(Patched, Option<Write>), OpsError> {
    made(b, ops, what, Judge::Valid, validated, BTreeMap::new())
}

/// What lays out the states a patch reaches, in a deck and its theme: what the layout rules find
/// there.
type Layout<'a> = dyn FnMut(&Deck, &Theme, &[&str]) -> Result<Vec<Finding>, OpsError> + 'a;

/// What a patch's findings are judged by, before it and after.
enum Judge<'a> {
    /// Validation alone: an edit as it is typed.
    Valid,
    /// Validation, the document rules, and the layout rules on every state.
    Whole,
    /// Validation and the document rules, and the layout rules on the states the patch
    /// reaches, laid out by an editor's engine ([`editing`]).
    Reached(&'a mut Layout<'a>),
}

/// A `fold_slide`, alone in its patch, made as `states::folding` makes the editors' fold, and
/// patched as that fold's patch is, with what it folds where (agent dogfood 7).
fn folding(
    b: &Bundle,
    list: &[Value],
    at: usize,
    what: Option<&str>,
    judge: Judge,
    validated: Option<Vec<Finding>>,
    pending: BTreeMap<String, Vec<u8>>,
) -> Result<(Patched, Option<Write>), OpsError> {
    let refused = |message: String| OpsError { message, plan: None, op: Some(at) };
    if list.len() != 1 {
        return Err(refused("a `fold_slide` stands alone in its patch: send the other ops in a patch after it".into()));
    }
    let Some(slide) = list[at].get("slide").and_then(Value::as_str) else {
        return Err(refused(format!(
            "`fold_slide` is written {}",
            scaena_core::patch::shape("fold_slide").unwrap_or_default()
        )));
    };
    let into = list[at].get("into").and_then(Value::as_str);
    let folded = crate::states::folding(b, slide, into).map_err(|e| refused(e.message))?;
    if let Some(why) = folded.refused {
        return Err(refused(why));
    }
    let what = what.unwrap_or("patch: fold_slide");
    let ops = Value::Array(folded.patch);
    let (mut patched, write) = made(b, &ops, Some(what), judge, validated, pending)?;
    let into = folded.said.strip_prefix("Folded ").unwrap_or(&folded.said);
    let rest = match folded.to {
        crate::states::FoldsTo::Place => {
            "its words join that slide's place for words, its notes follow that slide's, and its beat's \
             claim joins that slide's beat's notes"
        }
        crate::states::FoldsTo::Notes => "its words lead that slide's notes, and its own notes follow them",
    };
    let says = format!("Folds {into}: {rest}");
    patched.folded = Some(Fold { into: folded.into, to: folded.to, says });
    Ok((patched, write))
}

/// Each `focus` and `walk` of `list` made into the ops the editors' Focus on These Lines and Walk
/// Through Lines… make of it (`coding::focusing`, `coding::walking`, PLAN 2.140), each against the
/// deck as the ops before it leave it, so the patch is applied whole as those ops are, and an agent
/// walks through code as a person does (W1 dogfood 18). Each span is read in the gutter's numbers,
/// from the text's `code.start`, and an op that does not read is refused at its index.
fn coded(doc: &Value, list: &[Value], view: &View) -> Result<Vec<Value>, OpsError> {
    fn named(op: &Value) -> Option<&str> {
        op.get("op").and_then(Value::as_str)
    }
    if !list.iter().any(|op| matches!(named(op), Some("focus" | "walk"))) {
        return Ok(list.to_vec());
    }
    let mut out: Vec<Value> = Vec::new();
    for (at, op) in list.iter().enumerate() {
        let Some(name @ ("focus" | "walk")) = named(op) else {
            out.push(op.clone());
            continue;
        };
        let refused = |message: String| OpsError { message, plan: None, op: Some(at) };
        let written = || format!("`{name}` is written {}", scaena_core::patch::shape(name).unwrap_or_default());
        let field = |k: &str| op.get(k).and_then(Value::as_str);
        let (Some(node), Some(state)) = (field("node"), field("state")) else {
            return Err(refused(written()));
        };
        // The deck as the ops before it leave it.
        let now = scaena_core::patch::compile(doc, &out, view).map_err(|e| refused(e.to_string()))?;
        let deck = Deck::from_json(&now.doc.to_string()).map_err(|e| refused(e.to_string()))?;
        let (start, lines) = crate::coding::numbered(&deck, state, node).map_err(|e| refused(e.message))?;
        let spans = |words: &Value| match words {
            Value::Null => Ok(Vec::new()),
            Value::String(words) => scaena_core::code::focus::read(words, start, lines).map_err(refused),
            _ => Err(refused(written())),
        };
        let made = match name {
            "focus" => crate::coding::focusing(&deck, state, node, &spans(op.get("lines").unwrap_or(&Value::Null))?),
            _ => {
                let Some(steps) = op.get("steps").and_then(Value::as_array) else {
                    return Err(refused(written()));
                };
                let steps = steps.iter().map(spans).collect::<Result<Vec<_>, _>>()?;
                crate::coding::walking(&deck, state, node, &steps)
            }
        };
        out.extend(made.map_err(|e| refused(e.message))?);
    }
    Ok(out)
}

fn made(
    b: &Bundle,
    ops: &Value,
    what: Option<&str>,
    judge: Judge,
    validated: Option<Vec<Finding>>,
    pending: BTreeMap<String, Vec<u8>>,
) -> Result<(Patched, Option<Write>), OpsError> {
    let mut view = View::of(b);
    for (path, bytes) in &pending {
        view = view.with(path.clone(), bytes.clone());
    }
    let Some(list) = ops.as_array() else {
        return Err(OpsError::new("a patch is a JSON array of ops (SPEC §7.3, docs/schema/patch.schema.json)"));
    };
    let op_named = |op: &Value| op.get("op").and_then(Value::as_str).map(str::to_string);
    if let Some(at) = list.iter().position(|op| op_named(op).as_deref() == Some("fold_slide")) {
        return folding(b, list, at, what, judge, validated, pending);
    }
    let doc = b.deck.to_value()?;
    let expanded = coded(&doc, list, &view)?;
    let compiled = scaena_core::patch::compile(&doc, &expanded, &view).map_err(|e| OpsError {
        message: e.to_string(),
        plan: None,
        op: Some(e.index),
    })?;
    let was: Vec<&str> = b.deck.states.iter().map(|s| s.id.as_str()).collect();
    let is: Vec<&str> =
        compiled.doc["states"].as_array().into_iter().flatten().map(|s| s["id"].as_str().unwrap_or_default()).collect();
    // The deck it makes, checked as `validate` checks a bundle: a validation error it adds
    // refuses the whole patch.
    let text = serde_json::to_string_pretty(&compiled.doc)?;
    let invalid = match validated {
        Some(found) => found,
        None => validate_bundle(&b.deck.to_json()?, &b.files)?,
    };
    let invalid_after = validate_bundle(&text, &view)?;
    let refused = !delta(&invalid, &was, &invalid_after, &is, &compiled.renamed).added.is_empty();
    let mut write = None;
    let mut states = Vec::new();
    let mut restated = Vec::new();
    let (before, after) = if refused {
        (invalid, invalid_after)
    } else {
        let next = Deck::from_json(&text).context("the patched deck")?;
        states = changed(&b.deck, &next, placed(b.theme_json.as_deref(), &b.deck, &next).as_ref())?;
        if !matches!(judge, Judge::Valid) {
            restated = between(&b.deck, &next);
        }
        let (before, after) = match judge {
            Judge::Valid => (invalid, invalid_after),
            Judge::Whole => (lint(b)?.findings, lint_in(&next, &view)?.findings),
            Judge::Reached(layout) => {
                let (then, now) = reached((&b.deck, &doc), (&next, &compiled.doc), &states, &compiled.renamed);
                let files = View::of(b);
                let (then, now): (Vec<&str>, Vec<&str>) =
                    (then.iter().map(String::as_str).collect(), now.iter().map(String::as_str).collect());
                let theme = files.theme(&b.deck)?;
                let before = lint_validated(&b.deck, invalid, theme.as_deref(), |t| layout(&b.deck, t, &then))?;
                let theme = files.theme(&next)?;
                let after = lint_validated(&next, invalid_after, theme.as_deref(), |t| layout(&next, t, &now))?;
                (before.findings, after.findings)
            }
        };
        if compiled.doc != doc {
            // Each op by its name, a run of one op by its name and how many (`remove_slide ×3`), so
            // the history says three slides deleted, not one (agent dogfood 7).
            let mut names: Vec<(&str, usize)> = Vec::new();
            for name in list.iter().filter_map(|op| op.get("op").and_then(Value::as_str)) {
                match names.last_mut() {
                    Some((last, n)) if *last == name => *n += 1,
                    _ => names.push((name, 1)),
                }
            }
            let names: Vec<String> =
                names.iter().map(|&(name, n)| if n > 1 { format!("{name} ×{n}") } else { name.to_string() }).collect();
            let mut why = Why::new(what.map_or_else(|| format!("patch: {}", names.join(", ")), String::from));
            for renamed in &compiled.renamed {
                match renamed {
                    Renamed::Node { from, to } => why.renamed_nodes.push((from.clone(), to.clone())),
                    Renamed::State { from, to } => why.renamed_states.push((from.clone(), to.clone())),
                }
            }
            let mut w = Write::new(next, why);
            w.files = pending.clone();
            write = Some(w);
        }
        (before, after)
    };
    let Delta { added, removed } = delta(&before, &was, &after, &is, &compiled.renamed);
    let patched = Patched {
        applied: !refused,
        patch: compiled.patch,
        added: added.into_iter().cloned().collect(),
        removed: removed.into_iter().cloned().collect(),
        errors: errors(&after),
        states,
        restated,
        refused,
        folded: None,
    };
    Ok((patched, write))
}

/// Each beat whose claim its slide said in `before` and says no more in `after` (lift-up
/// FUNC-2): [`scaena_core::claims::restated`], the two decks' states resolved; none where either
/// does not resolve.
pub fn between(before: &Deck, after: &Deck) -> Vec<scaena_core::claims::Restated> {
    match (scaena_core::resolve_states(before), scaena_core::resolve_states(after)) {
        (Ok(then), Ok(now)) => scaena_core::claims::restated(before, &then, after, &now),
        _ => Vec::new(),
    }
}

/// The states `ops` would change what shows in, by id, as [`Patched::states`] says, with
/// nothing validated, linted, or written: what an editor says of a drag before it is dropped
/// ("in 3 states", ADR-0013). `files` is the bundle, for the ops that read the theme, and
/// `places` the theme's furniture, where it places the slides' numbers and footers.
pub fn reach(
    deck: &Deck,
    files: &dyn BundleFiles,
    places: Option<&Furniture>,
    ops: &[Value],
) -> Result<Vec<String>, OpsError> {
    let doc = deck.to_value()?;
    let compiled = scaena_core::patch::compile(&doc, ops, files).map_err(|e| OpsError {
        message: e.to_string(),
        plan: None,
        op: Some(e.index),
    })?;
    changed(deck, &Deck::from_value(&compiled.doc).map_err(OpsError::new)?, places)
}

/// The furniture `theme`, a theme's JSON, places (ADR-0028), read only where `before` or `after`
/// shows a slide's number or footer.
pub(crate) fn placed(theme: Option<&str>, before: &Deck, after: &Deck) -> Option<Furniture> {
    if before.furniture.is_none() && after.furniture.is_none() {
        return None;
    }
    let theme: Value = serde_json::from_str(theme?).ok()?;
    serde_json::from_value(theme.get("furniture")?.clone()).ok()
}

/// The states a patch reaches, by id, before it and after: each it changes (`changed`, ids of
/// `after`), and each whose cue starts from one it changes or from another state than it did,
/// in the order each deck has them; and before it, each it takes away. Every state, where it
/// changes what the deck holds besides its states and nodes, which every state is drawn from,
/// or whether the deck runs on its own, which every state is judged by (W323, SPEC §2.4).
fn reached(
    (before, was): (&Deck, &Value),
    (after, is): (&Deck, &Value),
    changed: &[String],
    renamed: &[Renamed],
) -> (Vec<String>, Vec<String>) {
    // What a state's snapshot does not say: the deck's theme, canvas, formats, fonts, data, and
    // furniture.
    let drawn = |doc: &Value| {
        let mut doc = doc.clone();
        if let Some(doc) = doc.as_object_mut() {
            for key in ["nodes", "states", "overrides", "spine", "comment"] {
                doc.remove(key);
            }
        }
        doc
    };
    // Whether a deck runs on its own: one of its states holds.
    let runs = |deck: &Deck| deck.states.iter().any(|s| s.hold.is_some_and(|hold| hold > 0.0));
    let every = drawn(was) != drawn(is) || runs(before) != runs(after);
    // The id a state of `after` had in `before`.
    let then = |id: &str| -> String {
        (renamed.iter().rev()).fold(id.to_string(), |id, r| match r {
            Renamed::State { from, to } if *to == id => from.clone(),
            _ => id,
        })
    };
    let had: Vec<&str> = before.states.iter().map(|s| s.id.as_str()).collect();
    let before_it = |id: &str| -> Option<&str> {
        let at = had.iter().position(|h| *h == id)?;
        at.checked_sub(1).map(|p| had[p])
    };
    let mut now = Vec::new();
    for (i, s) in after.states.iter().enumerate() {
        let prior = i.checked_sub(1).map(|p| after.states[p].id.as_str());
        let reaches = every
            || changed.contains(&s.id)
            || prior.is_some_and(|p| changed.iter().any(|c| c == p))
            || prior.map(then) != before_it(&then(&s.id)).map(String::from);
        if reaches {
            now.push(s.id.clone());
        }
    }
    let kept: Vec<String> = after.states.iter().map(|s| then(&s.id)).collect();
    let mut was_reached: Vec<String> = Vec::new();
    for id in had {
        let reaches = every || !kept.iter().any(|k| k == id) || now.iter().any(|n| then(n) == id);
        if reaches {
            was_reached.push(id.to_string());
        }
    }
    (was_reached, now)
}

/// The states of `after` that show otherwise than the same state of `before`, and those
/// `before` does not have, in `after`'s order: its nodes, resolved with the overrides, or its
/// layout; or how it comes in and holds, its own transition, choreography, hold, and notes; or
/// what its slide draws at its foot, its number and footer, where `places`, the theme's
/// furniture, puts them (ADR-0028).
pub(crate) fn changed(before: &Deck, after: &Deck, places: Option<&Furniture>) -> Result<Vec<String>, OpsError> {
    let was = scaena_core::resolve_states(before).context("tracking")?;
    let is = scaena_core::resolve_states(after).context("tracking")?;
    let own = |deck: &Deck, id: &str| {
        let s = deck.states.iter().find(|s| s.id == id)?;
        Some((s.transition.clone(), s.choreography.clone(), s.hold, s.notes.clone()))
    };
    let differs = |s: &scaena_core::Snapshot| {
        let then = was.iter().find(|w| w.state_id == s.state_id);
        then.is_none_or(|w| {
            w.layout != s.layout
                || own(before, &w.state_id) != own(after, &s.state_id)
                || furnished(before, places, w) != furnished(after, places, s)
                || with_overrides(before, w).nodes != with_overrides(after, s).nodes
        })
    };
    Ok(is.iter().filter(|s| differs(s)).map(|s| s.state_id.clone()).collect())
}

/// What the state `snap` draws at its slide's foot, as the engine draws it (ADR-0028): its
/// number, as `places` writes it, and the deck's footer, each where the theme places one and
/// the slide shows them.
fn furnished(
    deck: &Deck,
    places: Option<&Furniture>,
    snap: &scaena_core::Snapshot,
) -> (Option<String>, Option<String>) {
    let (Some(wants), Some(places)) = (deck.furniture.as_ref(), places) else { return (None, None) };
    let Some(slide) = scaena_core::furniture::slide(deck, &snap.state_id) else { return (None, None) };
    if !slide.shown(places, snap.layout.as_deref()) {
        return (None, None);
    }
    let number = (places.number.as_ref()).filter(|_| wants.number).map(|item| slide.written(item.pattern.as_deref()));
    let footer = wants.footer.clone().filter(|_| places.footer.is_some());
    (number, footer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A patch that numbers the slides, sets their footer, or hides a slide's, changes what each
    /// state of a slide that shows them draws at its foot (ADR-0028), and `states` says so; a
    /// state in a layout the theme leaves them off is not among them.
    #[test]
    fn a_patch_that_furnishes_the_slides_changes_the_states_that_draw_it() {
        let b = crate::open(std::path::Path::new("../../docs/examples/revenue.deck.json")).unwrap();
        let states = |b: &Bundle, ops: Value| patching(b, &ops, None).unwrap().0.states;
        assert_eq!(states(&b, json!([{ "op": "furnish", "number": true }])), ["revenue", "mix"]);
        assert_eq!(states(&b, json!([{ "op": "furnish", "footer": "Board" }])), ["revenue", "mix"]);
        // On a deck that draws neither, a slide that hides them changes nothing drawn.
        let hide = json!([{ "op": "set_state", "id": "revenue", "prop": "furniture", "value": false }]);
        assert!(states(&b, hide.clone()).is_empty());
        let (_, write) = patching(&b, &json!([{ "op": "furnish", "number": true }]), None).unwrap();
        let numbered = Bundle { deck: write.unwrap().deck, ..b.clone() };
        assert_eq!(states(&numbered, hide), ["revenue", "mix"]);
        // The title slide, which Dusk leaves them off, draws them when it asks.
        let show = json!([{ "op": "set_state", "id": "intro", "prop": "furniture", "value": true }]);
        assert_eq!(states(&numbered, show), ["intro"]);
    }

    /// `walk` and `focus` walk an agent through code as the editors' Walk Through Lines… and Focus
    /// on These Lines do (W1 dogfood 18): one patch, each op made against the deck as the ops
    /// before it leave it, its lines read in the gutter's numbers; a line the code has not is
    /// refused at its op, saying which lines it has; and the core alone refuses either.
    #[test]
    fn walk_and_focus_step_through_code_as_the_editors_do() {
        let b = crate::open(std::path::Path::new("../../docs/examples/code.deck.json")).unwrap();
        let ops = json!([
            { "op": "walk", "node": "snippet", "state": "rank", "steps": ["1", "3–5", ""] },
            { "op": "focus", "node": "snippet", "state": "ties", "lines": "8-9" },
        ]);
        let (_, write) = patching(&b, &ops, None).unwrap();
        let deck = write.unwrap().deck;
        let ids: Vec<&str> = deck.states.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["rank", "rank-2", "rank-3", "ties"], "two steps after the slide's first, then its own");
        let snaps = scaena_core::resolve_states(&deck).unwrap();
        let focus = |k: usize| snaps[k].nodes["snippet"]["code"].get("focus").cloned().unwrap_or(Value::Null);
        assert_eq!(focus(0), json!([1]));
        assert_eq!(focus(1), json!([[3, 5]]));
        assert_eq!(focus(2), Value::Null, "the whole block");
        assert_eq!(focus(3), json!([[8, 9]]), "the focus made after the walk, on the deck it left");
        assert!(deck.states[1..3].iter().all(|s| s.slide.as_deref() == Some("rank") && s.transition.is_some()));
        // A line the code has not is refused at its op, saying which it has.
        let past = json!([{ "op": "focus", "node": "snippet", "state": "rank", "lines": "12" }]);
        let refused = patching(&b, &past, None).unwrap_err();
        assert_eq!((refused.op, refused.message.as_str()), (Some(0), "The code has no line 12: its lines are 1 to 10"));
        // Written without its state, it says its shape.
        let shapeless = json!([{ "op": "walk", "node": "snippet", "steps": ["1"] }]);
        assert!(patching(&b, &shapeless, None).unwrap_err().message.starts_with("`walk` is written {"));
        // The core makes neither: the operations read the code's lines.
        let core = scaena_core::patch::compile(&b.deck.to_value().unwrap(), past.as_array().unwrap(), &View::of(&b));
        assert!(core.unwrap_err().to_string().contains("made by the operations"));
    }

    #[test]
    fn walk_and_focus_read_the_lines_the_overrides_show() {
        let b = crate::open(std::path::Path::new("../../docs/examples/code.deck.json")).unwrap();
        let ops = json!([
            { "op": "add", "path": "/overrides", "value": {
                "snippet": { "text": "one\r\ntwo\nthree", "code": { "numbers": true, "start": 41 } }
            } },
            { "op": "focus", "node": "snippet", "state": "rank", "lines": "42" },
        ]);
        let (_, write) = patching(&b, &ops, None).unwrap();
        let mut b = Bundle { deck: write.unwrap().deck, ..b };
        let before = scaena_core::resolve_states(&b.deck).unwrap();
        assert_eq!(before[0].nodes["snippet"]["code"]["focus"], json!([2]));

        let walk = json!([{ "op": "walk", "node": "snippet", "state": "rank", "steps": ["41–43", "42–43"] }]);
        let (_, write) = patching(&b, &walk, None).unwrap();
        let deck = write.unwrap().deck;
        let after = scaena_core::resolve_states(&deck).unwrap();
        assert!(after[0].nodes["snippet"]["code"].get("focus").is_none(), "the whole block");
        assert_eq!(after[1].nodes["snippet"]["code"]["focus"], json!([[2, 3]]));
        assert_eq!(after[2].nodes, before[1].nodes, "the later step as it was");
        assert_eq!(deck.overrides, b.deck.overrides);

        let past = json!([{ "op": "focus", "node": "snippet", "state": "rank", "lines": "44" }]);
        assert_eq!(patching(&b, &past, None).unwrap_err().message, "The code has no line 44: its lines are 41 to 43");
        b.deck.overrides["snippet"]["code"]["focus"] = json!([1]);
        assert!(patching(&b, &walk, None).unwrap_err().message.contains("in every state"));
        b.deck.overrides["snippet"]["code"] = Value::Null;
        assert!(patching(&b, &walk, None).unwrap_err().message.contains("is no code"));
    }

    #[test]
    fn walk_and_focus_keep_a_states_code_reset_under_an_override() {
        let mut b = crate::open(std::path::Path::new("../../docs/examples/code.deck.json")).unwrap();
        b.deck.nodes["snippet"].props["code"] = json!({ "language": "rust", "start": 10, "card": false });
        b.deck.states[0].props["snippet"].insert("code".into(), Value::Null);
        b.deck.overrides.entry("snippet".into()).or_default().insert("code".into(), json!({ "language": "go" }));
        let before = scaena_core::resolve_states(&b.deck).unwrap();
        for op in [
            json!({ "op": "focus", "node": "snippet", "state": "rank", "lines": "2" }),
            json!({ "op": "walk", "node": "snippet", "state": "rank", "steps": ["2", "3"] }),
        ] {
            let (_, write) = patching(&b, &json!([op]), None).unwrap();
            let deck = write.unwrap().deck;
            let after = scaena_core::resolve_states(&deck).unwrap();
            let shown = with_overrides(&deck, &after[0]);
            assert_eq!(shown.nodes["snippet"]["code"], json!({ "language": "go", "focus": [2] }));
            assert_eq!(after.last().unwrap().nodes, before[1].nodes, "the next state still resets code");
        }
    }

    /// A `brief` op is said by the fields of the brief it set (agent dogfood 7: its summary was
    /// `{}`, and nothing said it took).
    #[test]
    fn a_brief_op_is_reported_by_the_fields_it_set() {
        let b = crate::open(std::path::Path::new("../../docs/examples/revenue.deck.json")).unwrap();
        let ops = json!([{ "op": "brief", "audience": "The board", "desiredOutcomes": "Fund the pilot" }]);
        let set = reported(&b, &ops, true, false).unwrap();
        assert_eq!(set.summary.brief, ["audience", "desiredOutcomes"], "{:?}", set.summary);
        let (_, made) = patching(&b, &ops, None).unwrap();
        let briefed = Bundle { deck: made.unwrap().deck, ..b.clone() };
        let again = json!([{ "op": "brief", "audience": "The board", "desiredOutcomes": "Fund the pilot now" }]);
        assert_eq!(reported(&briefed, &again, true, false).unwrap().summary.brief, ["desiredOutcomes"]);
        let cut = reported(&b, &json!([{ "op": "remove_slide", "slide": "revenue" }]), true, false).unwrap();
        assert!(cut.summary.brief.is_empty());
    }

    /// A structural patch is said by its ops and what they changed, not the arrays it compiles to
    /// (dogfood 3): a slide removed with its beat, a slide moved with its beat as one move each,
    /// and the JSON Patch only when asked for.
    #[test]
    fn a_patch_is_reported_by_its_ops_and_what_they_changed() {
        let b = crate::open(std::path::Path::new("../../docs/examples/revenue.deck.json")).unwrap();
        let report = |ops: Value, verbose: bool| reported(&b, &ops, true, verbose).unwrap();
        let cut = report(json!([{ "op": "remove_slide", "slide": "revenue" }]), false);
        // The ops given are the agent's own: echoed only when asked for (agent dogfood 2).
        assert!(cut.ops.is_none());
        assert_eq!(
            cut.summary,
            Summary {
                slides_removed: vec!["revenue".into()],
                beats_removed: vec!["doubled".into()],
                ..Summary::default()
            }
        );
        assert!(cut.patch.is_none() && !cut.applied);
        let moved = report(json!([{ "op": "move_slide", "slide": "intro", "after": "close" }]), true);
        assert_eq!(
            moved.summary,
            Summary { slides_moved: vec!["intro".into()], beats_moved: vec!["opening".into()], ..Summary::default() }
        );
        assert!(moved.patch.is_some_and(|p| !p.is_empty()));
        assert_eq!(moved.ops, Some(vec![json!({ "op": "move_slide", "slide": "intro", "after": "close" })]));
        let told =
            report(json!([{ "op": "replace", "path": "/spine/sections/1/beats/0/claim", "value": "Up." }]), false);
        assert!(told.ops.is_none());
        assert_eq!(
            told.summary,
            Summary { json_patch: 1, beats_changed: vec!["doubled".into()], ..Summary::default() }
        );
    }
}
