//! # scaena-session
//!
//! One bundle open for editing, in memory (ADR-0021): the deck, its theme, every file of the
//! bundle handed over, and the engine built from the fonts and images the deck names. A client
//! hands the files over by their paths in the bundle, then asks for frames and edits:
//!
//! - [`Session::frame`] gives a state's display list (SPEC §6), the same bytes natively and in
//!   the browser; [`Session::pixels`] paints it with `vello_cpu` (feature `cpu`), the painter
//!   the goldens hold. A frame can also be held while its shaders' rows are worked out in bands
//!   elsewhere ([`Session::shading`], [`shader_rows`]).
//! - With the `editor` feature, a session compiles `.scn` as it is typed, lints it with its
//!   engine, applies a finding's fix, and inspects a state (PLAN 2.3, [`editor`]). It says what
//!   stands where and where a node may go, makes each gesture's patch, opens a bundle from its
//!   files or a `.scaena` zip, and saves it as `scaena save` does (PLAN 2.4, `store`).
//! - With the `generate` feature, it makes the deck a narrative built a bundle, as `scaena
//!   generate` makes one ([`making`], PLAN G.5).
//!
//! The browser's module wraps it for JavaScript (`scaena-wasm`'s `Player`), and the Mac
//! client's C ABI wraps it for Swift (`scaena-ffi`, PLAN 3.1): each turns arguments and
//! results into JSON, and neither holds an editing rule of its own.

use scaena_core::Deck;
use scaena_core::displaylist::DisplayList;
use scaena_core::timeline::Timeline;
use scaena_core::version;
use scaena_engine::data::DataFiles;
use scaena_engine::fonts::BundleFonts;
use scaena_engine::images::BundleImages;
use scaena_engine::sample::Transition;
use scaena_engine::theme::Theme;
use scaena_engine::{Engine, EngineError, FrameRequest, project};
use scaena_paint::{Assets, PaintError};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[cfg(feature = "editor")]
pub mod assistant;
#[cfg(feature = "editor")]
mod data;
#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "editor")]
mod formats;
#[cfg(feature = "generate")]
pub mod making;
#[cfg(feature = "editor")]
pub mod movie;
#[cfg(feature = "editor")]
pub mod store;
#[cfg(feature = "editor")]
mod theme;
#[cfg(feature = "editor")]
pub mod versions;
#[cfg(feature = "editor")]
pub mod writing;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("deck.json: {0}")]
    Deck(String),
    #[error(transparent)]
    Engine(#[from] EngineError),
    #[error(transparent)]
    Paint(#[from] PaintError),
    #[error("the deck names {0}, which is not in the bundle: hand it over with addFile")]
    Missing(String),
    /// A file opened as a bundle that is none (PLAN 2.4): no zip, or one cut short, damaged, or
    /// with no deck in it.
    #[error("it isn't a Scaena file, or it is damaged")]
    NotABundle,
    #[error("compile a source before linting or fixing it")]
    NothingCompiled,
    /// A call about a frame held for its shaders that no frame is, or that is not in it.
    #[error("{0}")]
    Shading(String),
    #[error("{0}")]
    Ops(String),
    /// An operation the assistant called stopped (PLAN 2.6): why, as its MCP tool says it.
    #[cfg(feature = "editor")]
    #[error("{}", .0.message)]
    Tool(scaena_ops::OpsError),
}

/// One bundle's engine: the deck, its theme, every file of the bundle handed over, and the
/// layout engine built from the fonts and images the deck names.
pub struct Session {
    deck: Deck,
    theme: Theme,
    /// Every file of the bundle handed over, by its path inside it: the deck's as opened,
    /// the theme's, fonts, images, data, and any other (a font's license, the history).
    /// The engine and its data are drawn from it as the deck names them; validation finds
    /// the bundle's files in it, and a save writes the deck as edited into it (PLAN 2.4).
    /// Shared, so an operation reads the bundle without copying its fonts.
    files: Arc<BTreeMap<String, Vec<u8>>>,
    /// How many times the files have been changed since the session began: a client keeps a copy
    /// of them in step by it, to go on from after a panic (lift-up STAB-2), and it is part of each
    /// state's digest key, so a font or an image handed over again with other bytes draws anew
    /// (lift-up PERF-4).
    files_edition: u64,
    /// Each path written or taken out since the session began, by the edition it last changed
    /// at: a client's copy of the files copies again only those changed since its own edition
    /// (lift-up 20261031 PERF-3).
    changed: BTreeMap<String, u64>,
    /// The data files the deck names, as the engine reads them.
    data: DataFiles,
    /// The layout engine, built on the first frame from the fonts and images the deck
    /// names, and again on the first frame after it names others.
    engine: Option<Engine>,
    /// What the engine let go had worked out of the global timeline, for the one built again:
    /// none once a file it read is handed over again with other bytes.
    timed: scaena_engine::Timed,
    /// The deck's timeline, kept until what was laid out is let go, so a frame reads its
    /// state's slot from it rather than fingerprinting the deck again (PLAN 2.146).
    timeline: Option<Timeline>,
    /// The transition last sampled, so the frames of one transition lay out once.
    transition: Option<(String, Transition)>,
    /// The transition into the state a show goes on to, laid out while the one shown rests
    /// ([`Session::prepare`], lift-up PERF-1), which its first frame takes.
    prepared: Option<(String, Transition)>,
    /// The state last asked what stands where, laid out at rest, so a pointer's every move
    /// lays out nothing (ADR-0013).
    rest: Option<(String, scaena_engine::sample::Scene)>,
    /// Each state's drawing at rest, by a hash of all it is drawn from ([`Session::digest`],
    /// lift-up PERF-4): kept across edits, so an edit lays out again only the states it changed.
    digests: HashMap<u64, String>,
    /// What every state's key is hashed from, worked out once for what is laid out: what every
    /// state is drawn from, the deck as laid out in the format shown where that is not the
    /// deck itself, and each state resolved.
    drawn: Option<Drawn>,
    /// Where the node last asked about may go, by its state and its id: a drag asks again
    /// with every move, and lays nothing out (ADR-0013).
    targets: Vec<(String, String, scaena_engine::geometry::Targets)>,
    /// The node a drag moves, and how far, canvas units: frames at rest draw it there, from
    /// the state as laid out at rest, laying nothing out (ADR-0013).
    moving: Option<(Vec<String>, [f32; 2])>,
    /// The part of the canvas the editor's preview shows, `[x, y, w, h]` canvas units, when it
    /// is zoomed in (PLAN 2.46): its frames are painted through it, at the size shown.
    view: Option<[f32; 4]>,
    /// The deck a patch would make, shown before it is made: frames at rest draw it, laid out
    /// once a frame, as a resize does when it pauses (ADR-0013).
    #[cfg(feature = "editor")]
    previewing: Option<Deck>,
    /// The theme an edit of it would make, shown before it is made: frames at rest draw in it,
    /// laid out once a frame, as the Theme tab shows a color held in its picker
    /// (`Session::theme_previewing`, lift-up ATTR-5).
    #[cfg(feature = "editor")]
    previewing_theme: Option<Theme>,
    /// The format frames are laid out in (SPEC §3.4); `None` for the deck's own canvas.
    format: Option<String>,
    /// What each format painted beside the canvas laid out, by the format (PLAN 2.62).
    #[cfg(feature = "editor")]
    besides: BTreeMap<Option<String>, formats::Beside>,
    /// The fonts and images the engine was built from, as painters read them: shared with a
    /// frame held for its shaders, which is painted with the files it was drawn from.
    store: Arc<Assets>,
    /// The frame held while its shaders' rows are worked out (PLAN 2.28).
    #[cfg(feature = "cpu")]
    shading: Option<Shading>,
    /// The CPU painter, kept from frame to frame with its render context.
    #[cfg(feature = "cpu")]
    painter: scaena_paint::cpu::CpuPainter,
    /// The theme's JSON, as handed over: what lint and a save read (PLAN 2.3–2.4).
    #[cfg(feature = "editor")]
    theme_json: String,
    /// The source the editor compiled last (PLAN 2.3).
    #[cfg(feature = "editor")]
    edit: Option<editor::Edit>,
    /// What validation found in the deck shown, where a compile found it valid against the files
    /// as they are since: what a patch made on it and a lint of it take, rather than validate it
    /// again. Gone once the deck or a file changes.
    #[cfg(feature = "editor")]
    validated: Option<Vec<scaena_core::Finding>>,
    /// What the layout rules found in every state the last time they ran on all of them:
    /// kept for the states a lint of one state does not lay out.
    #[cfg(feature = "editor")]
    laid: editor::Laid,
    /// Fonts subset by the page's subsetter for a save, by path: the characters each keeps,
    /// and its bytes (PLAN 2.4).
    #[cfg(feature = "editor")]
    subsets: BTreeMap<String, (String, Vec<u8>)>,
    /// The layouts a state may take, being judged a step at a time (PLAN 2.92): let go with
    /// what was laid out.
    #[cfg(feature = "editor")]
    suggesting: Option<editor::Suggesting>,
    /// The pictures `layoutSuggestions` painted last, each until `layoutPixels` takes it
    /// (PLAN 2.92, 3.26).
    #[cfg(feature = "editor")]
    suggested: Vec<scaena_paint::Raster>,
    /// The pictures `startersPainted` painted last, each until `starterPixels` takes it (PLAN
    /// 3.30).
    #[cfg(feature = "editor")]
    started: Vec<scaena_paint::Raster>,
    /// What `backgroundsPainted` drew last (PLAN 2.148): each background's slide, as a display
    /// list, and the scale it is painted at, kept so each is painted again at another time.
    #[cfg(feature = "editor")]
    backdrops: Vec<(DisplayList, f32)>,
    /// What the next save records in the bundle's history, if it keeps one, besides the save:
    /// each edit an operation made since the bundle was opened or saved, after the deck
    /// before it (PLAN 2.9).
    #[cfg(feature = "editor")]
    recorded: Vec<scaena_store::crdt::Recorded>,
    /// The data files edits wrote, each as it was before and after (PLAN 2.55): the Data panel
    /// undoes the last, and redoes the last undone.
    #[cfg(feature = "editor")]
    done: Vec<data::Written>,
    #[cfg(feature = "editor")]
    undone: Vec<data::Written>,
    /// Each data file an edit wrote, as the bundle held it when it was opened or last saved:
    /// what the next save records as the bundle's own, before the edits (PLAN 2.55).
    #[cfg(feature = "editor")]
    held: BTreeMap<String, Vec<u8>>,
    /// The files taken out of the bundle since it was opened or last saved (PLAN 2.59): what the
    /// next save takes out where the bundle is kept.
    #[cfg(feature = "editor")]
    removed: std::collections::BTreeSet<String>,
    /// Whether the next save begins a history, where the bundle keeps none (PLAN 2.87): as
    /// `scaena save --history` begins one.
    #[cfg(feature = "editor")]
    begins: bool,
    /// The names of files that saves the session went on from gave up (PLAN 1.4), each with the
    /// name its file has now: a source from before a save names them, and when an undo makes it
    /// the deck again, it is compiled naming each file as it is now.
    #[cfg(feature = "editor")]
    renamed: BTreeMap<String, String>,
    /// A version from the bundle's history, shown read-only (PLAN 2.60): a session of its own.
    #[cfg(feature = "editor")]
    viewing: Option<Box<Session>>,
    /// The figures the last text typed on the canvas made words, each quoting its data no more
    /// (dogfood-5 item 13): what the editor says, with ⌘Z to bring the quote back.
    #[cfg(feature = "editor")]
    unquoted: Vec<Unquoted>,
}

/// A figure typed over that quotes its data no more ([`Session::unquoted`]): its text node, the
/// figure as it was, and the data source and column it quoted.
#[cfg(feature = "editor")]
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Unquoted {
    pub node: String,
    pub figure: String,
    /// The source, by the name the deck gives it (without `@`).
    pub data: String,
    pub column: String,
}

/// Each figure that quotes data in `nodes` of `deck`, in their own props, each state's delta,
/// and the deck's overrides: its node, its quote, and its text.
#[cfg(feature = "editor")]
fn quotes_in(deck: &Deck, nodes: &[&str]) -> Vec<(String, serde_json::Value, String)> {
    let mut doc = serde_json::json!({ "nodes": {}, "states": [], "overrides": {} });
    for &id in nodes {
        if let Some(node) = deck.nodes.get(id).and_then(|n| serde_json::to_value(n).ok()) {
            doc["nodes"][id] = node;
        }
        if let Some(over) = deck.overrides.get(id).and_then(|o| serde_json::to_value(o).ok()) {
            doc["overrides"][id] = over;
        }
    }
    let states: Vec<serde_json::Value> = (deck.states.iter())
        .map(|state| {
            let props =
                nodes.iter().filter_map(|&id| Some((id.to_string(), serde_json::to_value(state.props.get(id)?).ok()?)));
            serde_json::json!({ "props": serde_json::Map::from_iter(props) })
        })
        .collect();
    doc["states"] = serde_json::Value::Array(states);
    scaena_core::quotes::quoted(&doc)
        .into_iter()
        .map(|q| (q.node.to_string(), q.run["quote"].clone(), q.run["text"].as_str().unwrap_or_default().to_string()))
        .collect()
}

/// What every state's key is hashed from ([`Session::digest`]).
struct Drawn {
    /// What every state is drawn from, which no state's snapshot says ([`scaena_engine::render::drawn_from`]).
    key: u64,
    /// The deck as laid out in the format shown, where the format lays it out anew; else the
    /// session's deck is it.
    projected: Option<Deck>,
    /// Each state resolved.
    snapshots: Vec<scaena_core::Snapshot>,
}

/// The most states' drawings a session keeps ([`Session::digest`]): past it, it lets them all go.
const DIGESTS_KEPT: usize = 4096;

/// The deck's sizes as an editor offers them ([`Session::sizes`]): its own canvas named by its
/// shape (`16:9`), where a format is it, and the formats it lays out anew (`9:16`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "editor", derive(serde::Serialize))]
pub struct Sizes {
    pub own: Option<String>,
    pub anew: Vec<String>,
}

/// What grouping makes (PLAN 2.43): the new group's id, and the patch that makes it.
#[cfg(feature = "editor")]
#[derive(Debug, Clone, serde::Serialize)]
pub struct Grouping {
    pub id: String,
    pub patch: Vec<serde_json::Value>,
}

/// A frame held to be painted once its shaders' pixels are in (PLAN 2.28): its display
/// list, its scale, each shader it draws, and the fonts and images it was drawn with. A page's
/// worker answers what else it is asked while the rows are worked out, and an edit meanwhile
/// may build the engine again from other files: the frame is painted with its own.
#[cfg(feature = "cpu")]
struct Shading {
    dl: DisplayList,
    scale: f32,
    shaders: Vec<Shader>,
    assets: Arc<Assets>,
}

/// A shader a held frame draws: the spec its job is made from, the job, and its pixels,
/// filled in a band of rows at a time.
#[cfg(feature = "cpu")]
struct Shader {
    spec: scaena_core::shader::Spec,
    job: scaena_core::shader::Job,
    pixels: Vec<u8>,
}

/// The files a deck's engine is built from: its fonts and its images.
pub(crate) fn drawn_from(deck: &Deck) -> (Vec<&str>, Vec<String>) {
    (deck.fonts.iter().map(|f| f.file.as_str()).collect(), deck.image_files())
}

/// An engine for `deck` in `theme`, built from the fonts and images it names among `files`, and
/// the store painters read them from: each picture `kept` holds decoded already is taken from
/// it, so only those it does not hold are decoded.
pub(crate) fn engine_for(
    deck: &Deck,
    theme: &Theme,
    files: &BTreeMap<String, Vec<u8>>,
    kept: &Assets,
) -> Result<(Engine, Assets), Error> {
    let file = |path: &str| files.get(path).ok_or_else(|| Error::Missing(path.to_string()));
    let (mut fonts, mut images, mut store) = (BundleFonts::new(), BundleImages::new(), Assets::new());
    for font in &deck.fonts {
        let bytes = file(&font.file)?;
        fonts.register(&font.file, bytes.clone())?;
        store.insert_font(&font.file, bytes.clone());
    }
    for path in deck.image_files() {
        let bytes = file(&path)?;
        let info = images.register(&path, bytes)?;
        if !store.take_image(&info.id, kept) {
            store.insert_image(&info.id, bytes)?;
        }
    }
    fonts.check_theme(theme)?;
    Ok((Engine::new(fonts).with_images(images), store))
}

/// The files a deck reads its data from: its sources that name one.
pub(crate) fn read_from(deck: &Deck) -> Vec<&str> {
    deck.data.values().filter_map(|s| s.source.as_str()).collect()
}

/// `deck_json` as a deck: one saved in an older format this build reads, in the current one; one
/// in a format it does not read refused with why, before what parsing it would find (SPEC §3.1).
pub(crate) fn read_deck(deck_json: &str) -> Result<Deck, Error> {
    let deck = Deck::from_json(deck_json)
        .map_err(|e| Error::Deck(unread(deck_json, "scaena", version::DECK).unwrap_or_else(|| e.to_string())))?;
    match version::DECK.unread(&deck.scaena) {
        Some(why) => Err(Error::Deck(why)),
        None => Ok(deck),
    }
}

/// Why this build does not read `json`, where the format its `key` says is not one it reads.
fn unread(json: &str, key: &str, formats: version::Formats) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(json).ok()?;
    formats.unread(doc.get(key)?.as_str()?)
}

impl Session {
    /// The deck as the session holds it: as opened, or as compiled or patched last.
    pub fn deck(&self) -> &Deck {
        &self.deck
    }

    /// The theme frames are drawn in.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// A deck and its theme, opened. A deck or a theme saved in an older format this build reads
    /// opens as the current one; one in a format it does not read is refused with why, before
    /// what parsing it would find (SPEC §3.1).
    pub fn new(deck_json: &str, theme_json: &str) -> Result<Self, Error> {
        let deck = read_deck(deck_json)?;
        let named = match &deck.theme {
            Some(serde_json::Value::String(path)) => path.as_str(),
            _ => "the theme",
        };
        let theme =
            Theme::from_json(theme_json).map_err(|e| match unread(theme_json, "scaena-theme", version::THEME) {
                Some(why) => Error::Ops(format!("{named}: {why}")),
                None => e.into(),
            })?;
        if let Some(why) = version::THEME.unread(&theme.version) {
            return Err(Error::Ops(format!("{named}: {why}")));
        }
        let mut files = BTreeMap::from([("deck.json".to_string(), deck_json.as_bytes().to_vec())]);
        if let Some(path) = deck.theme.as_ref().and_then(|t| t.as_str()) {
            files.insert(path.to_string(), theme_json.as_bytes().to_vec());
        }
        Ok(Self {
            deck,
            theme,
            files: Arc::new(files),
            files_edition: 0,
            changed: BTreeMap::new(),
            data: DataFiles::new(),
            engine: None,
            timed: scaena_engine::Timed::default(),
            timeline: None,
            transition: None,
            prepared: None,
            rest: None,
            digests: HashMap::new(),
            drawn: None,
            targets: Vec::new(),
            moving: None,
            view: None,
            #[cfg(feature = "editor")]
            previewing: None,
            #[cfg(feature = "editor")]
            previewing_theme: None,
            format: None,
            #[cfg(feature = "editor")]
            besides: BTreeMap::new(),
            store: Arc::default(),
            #[cfg(feature = "cpu")]
            shading: None,
            #[cfg(feature = "cpu")]
            painter: scaena_paint::cpu::CpuPainter::default(),
            #[cfg(feature = "editor")]
            theme_json: theme_json.to_string(),
            #[cfg(feature = "editor")]
            edit: None,
            #[cfg(feature = "editor")]
            validated: None,
            #[cfg(feature = "editor")]
            laid: editor::Laid::default(),
            #[cfg(feature = "editor")]
            subsets: BTreeMap::new(),
            #[cfg(feature = "editor")]
            suggesting: None,
            #[cfg(feature = "editor")]
            suggested: Vec::new(),
            #[cfg(feature = "editor")]
            started: Vec::new(),
            #[cfg(feature = "editor")]
            backdrops: Vec::new(),
            #[cfg(feature = "editor")]
            recorded: Vec::new(),
            #[cfg(feature = "editor")]
            done: Vec::new(),
            #[cfg(feature = "editor")]
            undone: Vec::new(),
            #[cfg(feature = "editor")]
            held: BTreeMap::new(),
            #[cfg(feature = "editor")]
            removed: Default::default(),
            #[cfg(feature = "editor")]
            begins: false,
            #[cfg(feature = "editor")]
            renamed: BTreeMap::new(),
            #[cfg(feature = "editor")]
            viewing: None,
            #[cfg(feature = "editor")]
            unquoted: Vec::new(),
        })
    }

    /// Show `deck` from now on, with the files already handed over: an edit (PLAN 2.3). A
    /// format the deck no longer lists falls back to its own canvas. A deck that names other
    /// fonts or images builds the engine again on the next frame.
    pub fn set_deck(&mut self, deck: Deck) {
        #[cfg(feature = "editor")]
        {
            self.validated = None;
        }
        if self.format.as_ref().is_some_and(|f| !deck.formats.contains(f)) {
            self.format = None;
        }
        if drawn_from(&deck) != drawn_from(&self.deck) {
            self.let_engine_go();
        }
        if read_from(&deck) != read_from(&self.deck) {
            self.data = DataFiles::new();
            for path in read_from(&deck) {
                if let Some(bytes) = self.files.get(path) {
                    self.data.insert(path, bytes.clone());
                }
            }
        }
        if deck.theme != self.deck.theme {
            self.follow_theme(&deck);
        }
        self.deck = deck;
        self.forget();
    }

    /// Draw in the theme `deck` names (PLAN 2.39): a theme file the bundle holds, or one set
    /// inline, as a re-theme or an edit of the deck's source names it. One that does not read
    /// as a theme leaves the theme shown, as validation will have refused the deck.
    fn follow_theme(&mut self, deck: &Deck) {
        let text = match &deck.theme {
            Some(serde_json::Value::String(path)) => {
                self.files.get(path).and_then(|bytes| String::from_utf8(bytes.clone()).ok())
            }
            Some(inline @ serde_json::Value::Object(_)) => Some(inline.to_string()),
            _ => None,
        };
        let Some(theme) = text.as_deref().and_then(|text| Theme::from_json(text).ok()) else { return };
        self.theme = theme;
        // The engine checks the theme against the fonts it is built from.
        self.let_engine_go();
        #[cfg(feature = "editor")]
        if let Some(text) = text {
            self.theme_json = text;
        }
    }

    /// Hand over a file of the bundle by its path inside it (for a font, the deck's
    /// `fonts[].file`; for an image, its nodes' `src`; for data, its sources'): any file,
    /// at any time. One the deck draws with builds the engine again on the next frame;
    /// one it names nowhere waits until it does, and a save carries it.
    pub fn add_file(&mut self, path: &str, bytes: Vec<u8>) {
        let (fonts, images) = drawn_from(&self.deck);
        if fonts.contains(&path) || images.iter().any(|p| p == path) {
            self.engine = None;
        }
        // A file that reads otherwise than it did times nothing as it did.
        if self.files.get(path).is_some_and(|was| *was != bytes) {
            self.engine = None;
            self.timed = scaena_engine::Timed::default();
        }
        if read_from(&self.deck).contains(&path) {
            self.data.insert(path, bytes.clone());
            self.forget();
        }
        self.files_mut(path).insert(path.to_string(), bytes);
        // The theme the deck names, edited (ADR-0016): frames are drawn in it from now on.
        if self.deck.theme.as_ref().and_then(|t| t.as_str()) == Some(path) {
            self.follow_theme(&self.deck.clone());
            self.forget();
        }
    }

    /// A file dropped or pasted on the canvas, `name` handed over at `path` (PLAN 2.96), as
    /// [`Session::add_file`] hands one over; but a picture an image could not show stays out of
    /// the bundle, refused saying why, so nothing is left there that Insert offers and the deck
    /// refuses. One too large is the editor's to offer as a smaller copy before it is dropped
    /// ([`scaena_engine::images::Picture`]).
    pub fn dropping(&mut self, name: &str, path: &str, bytes: Vec<u8>) -> Result<(), Error> {
        let lower = path.to_ascii_lowercase();
        if [".png", ".jpg", ".jpeg"].iter().any(|e| lower.ends_with(e)) {
            match scaena_engine::images::Picture::read(&bytes) {
                Ok(p) if !p.fits() => {
                    return Err(Error::Ops(format!(
                        "{name} is {} × {} pixels: a picture on a slide is at most {} pixels on a side",
                        p.width, p.height, p.largest
                    )));
                }
                Ok(_) => {}
                Err(why) => return Err(Error::Ops(format!("{name} is not a picture a slide can show: {why}"))),
            }
        }
        self.add_file(path, bytes);
        Ok(())
    }

    /// Where a map goes in `state` (ADR-0030, PLAN O.1c), as an editor found the place itself: the
    /// image `node`, the empty place for a picture `slot`, or a box `rect` (canvas units); with the
    /// style the theme's surface asks and the deck's language, which the plan reads.
    #[cfg(feature = "editor")]
    pub fn map_target(
        &self,
        state: &str,
        node: Option<String>,
        slot: Option<String>,
        rect: [f32; 4],
    ) -> Result<scaena_ops::maps::Target, Error> {
        scaena_ops::maps::target_for(&self.deck, &self.theme, state, node, slot, rect)
            .map_err(|e| Error::Ops(e.message))
    }

    /// Where a map asked for by `aim` goes, as `map_fetch` asks (PLAN O.1c): the image named, else
    /// the state's first empty place for a picture, else the box asked.
    #[cfg(feature = "editor")]
    pub fn map_aiming(&self, aim: &scaena_ops::maps::Aim) -> Result<scaena_ops::maps::Target, Error> {
        scaena_ops::maps::aiming(&self.bundle(), aim).map_err(|e| Error::Ops(e.message))
    }

    /// What a map fetched takes to put where `target` says (PLAN O.1c): its picture joins the
    /// bundle, named by its content, and the ops that show it are an editor's to make its patch
    /// of, one step to undo. `fetched` is its record, `pin` where the place stands in it, and
    /// `label` the pin's label: the place's name where none is given, none where it is empty.
    #[cfg(feature = "editor")]
    pub fn mapping(
        &mut self,
        target: &scaena_ops::maps::Target,
        fetched: scaena_core::fetched::Fetched,
        pin: [f64; 2],
        label: Option<String>,
        png: Vec<u8>,
    ) -> Result<scaena_ops::maps::Mapped, Error> {
        let fetch = scaena_ops::maps::Fetch { png, fetched, pin, label };
        let mapped = scaena_ops::maps::mapped(&self.bundle(), target, &fetch).map_err(|e| Error::Ops(e.message))?;
        self.add_file(&mapped.src, fetch.png);
        Ok(mapped)
    }

    /// What fetching image `node`'s map again in `state` asks for (PLAN O.1c): its place and view,
    /// or `zoom` or `center` where given, for the box it has now.
    #[cfg(feature = "editor")]
    pub fn map_refreshing(
        &self,
        state: &str,
        node: &str,
        zoom: Option<f64>,
        center: Option<scaena_core::fetched::LatLon>,
    ) -> Result<scaena_ops::maps::Refresh, Error> {
        scaena_ops::maps::refreshing(&self.bundle(), Some(state), node, zoom, center).map_err(|e| Error::Ops(e.message))
    }

    /// The image files the deck names: each to hand over with [`Session::add_file`].
    pub fn image_files(&self) -> Vec<String> {
        self.deck.image_files()
    }

    /// Every file of the bundle the session holds, by its path inside it, sorted.
    pub fn files(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    /// The file at `path` in the bundle, as it was handed over.
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }

    /// How many times the bundle's files have been changed since the session began: one more
    /// each time any is written or taken out. A client that keeps a copy of them, to go on from
    /// after a panic, copies them again when it changes (lift-up STAB-2).
    pub fn files_edition(&self) -> u64 {
        self.files_edition
    }

    /// The paths written or taken out since the files were at `edition`, those taken out
    /// included: what a client's copy made then copies again (lift-up 20261031 PERF-3).
    pub fn files_changed_since(&self, edition: u64) -> Vec<String> {
        self.changed.iter().filter(|(_, at)| **at > edition).map(|(path, _)| path.clone()).collect()
    }

    /// Let go of what was laid out: the deck or its files changed. A drag, or a patch
    /// previewed, ends with it.
    fn forget(&mut self) {
        self.forget_shown();
        #[cfg(feature = "editor")]
        self.besides.clear();
    }

    /// Let go of what the canvas laid out: the format it shows changed, or the deck did. What
    /// each format beside it laid out stands (PLAN 2.62).
    fn forget_shown(&mut self) {
        self.timeline = None;
        self.transition = None;
        self.prepared = None;
        self.rest = None;
        self.drawn = None;
        self.targets.clear();
        self.moving = None;
        #[cfg(feature = "editor")]
        {
            self.previewing = None;
            self.previewing_theme = None;
            self.suggesting = None;
        }
    }

    /// Let the engine go, to be built again on the next frame from what the deck names now,
    /// keeping what it worked out of the global timeline: the files it read read as they did.
    fn let_engine_go(&mut self) {
        if let Some(engine) = self.engine.take() {
            self.timed = engine.timed();
        }
    }

    /// The bundle's files, to change the one at `path`: what validation found in the deck shown
    /// no longer holds.
    fn files_mut(&mut self, path: &str) -> &mut BTreeMap<String, Vec<u8>> {
        #[cfg(feature = "editor")]
        {
            self.validated = None;
        }
        self.files_edition += 1;
        self.changed.insert(path.to_string(), self.files_edition);
        Arc::make_mut(&mut self.files)
    }

    /// Build the engine from the fonts and images the deck names, if it is not built yet.
    fn build(&mut self) -> Result<&mut Engine, Error> {
        if self.engine.is_none() {
            let (engine, store) = engine_for(&self.deck, &self.theme, &self.files, &self.store)?;
            self.engine = Some(engine.with_timed(std::mem::take(&mut self.timed)));
            self.store = Arc::new(store);
            self.forget();
        }
        Ok(self.engine.as_mut().expect("built above"))
    }

    pub fn states(&self) -> Vec<String> {
        self.deck.states.iter().map(|s| s.id.clone()).collect()
    }

    /// The deck's title, as its `meta` gives it: what an export's file is named by, read without
    /// a whole `deck_read` (lift-up 10-25b ATTR-3).
    pub fn title(&self) -> Option<String> {
        self.deck.meta.as_ref().and_then(|m| m.title.clone())
    }

    /// The formats the deck is also laid out in, as it writes them (`9:16`).
    pub fn formats(&self) -> Vec<String> {
        self.deck.formats.clone()
    }

    /// The deck's sizes as an editor offers them: its own canvas named by the format of its
    /// shape, where one is (`16:9` on a 1920 × 1080 deck), and each format it lays out anew. A
    /// format it lists of its own canvas's shape is that canvas, laid out as it is (ADR-0020),
    /// so it is no size of its own.
    pub fn sizes(&self) -> Sizes {
        let own = [self.deck.canvas.width, self.deck.canvas.height];
        let shape =
            (scaena_core::model::Format::ALL.into_iter()).find(|f| f.canvas(own) == own).map(|f| f.name().to_string());
        Sizes { own: shape, anew: self.deck.anew().into_iter().map(String::from).collect() }
    }

    /// Lay frames out in `format`, one of the deck's `formats` (SPEC §3.4), or on the
    /// deck's own canvas (`None`). Timelines and frames from then on are in it.
    pub fn set_format(&mut self, format: Option<&str>) -> Result<(), Error> {
        project(&self.deck, &self.theme, format)?;
        if self.format.as_deref() != format {
            self.format = format.map(str::to_string);
            self.forget_shown();
        }
        Ok(())
    }

    /// The canvas frames are laid out on, `[width, height]` canvas units: the deck's, or
    /// its format's.
    pub fn canvas_size(&self) -> Result<[f64; 2], Error> {
        let (deck, _) = project(&self.deck, &self.theme, self.format.as_deref())?;
        Ok([deck.canvas.width, deck.canvas.height])
    }

    /// The deck's states end to end, ms (SPEC §2.4): each state's start, its span (its
    /// transition and motions), and its hold. Builds the engine, as a frame does.
    pub fn timeline(&mut self) -> Result<Timeline, Error> {
        Ok(self.kept_timeline()?.clone())
    }

    /// The timeline, worked out once for what is laid out: building the engine lets go of
    /// what was, so it is worked out again for the engine built.
    fn kept_timeline(&mut self) -> Result<&Timeline, Error> {
        self.build()?;
        if self.timeline.is_none() {
            let (deck, theme) = project(&self.deck, &self.theme, self.format.as_deref())?;
            let engine = self.engine.as_mut().expect("built above");
            self.timeline = Some(engine.timeline(deck.as_ref(), theme.as_ref(), &self.data)?);
        }
        Ok(self.timeline.as_ref().expect("worked out above"))
    }

    /// The deck's states end to end, as a client lists them: `[{ "state", "slide", "said",
    /// "headline", "start", "span", "hold" }]`, ms (SPEC §2.4), `slide` the slide each builds on,
    /// `said` the state as a person counts it, `Slide 3, step 2` (PLAN 2.99), and `headline` the
    /// words that head it, where a text does (`reading::headline`), which a slide list reads its
    /// rows by (lift-up 10-24b USE-4), and `headlineNode` the text that heads it, which an editor
    /// types in when a finding asks for its headline (editor dogfood 6), `foldsTo` where its words
    /// would go folded into the slide before it, `place` or `notes`, none on the first slide (editor
    /// dogfood 6), and `story` its place in the talk, where a beat names it
    /// ([`Session::story_place`]). What a player auto-advances by, and a video samples.
    pub fn slots(&mut self) -> Result<serde_json::Value, Error> {
        let timeline = self.timeline()?;
        let story = story_places(&self.deck, &timeline);
        let deck = &self.deck;
        let slide = |id: &str| deck.states.iter().find(|s| s.id == id).map_or(id, |s| deck.slide_of(s)).to_string();
        // Each as a person counts it (PLAN 2.99): `Slide 3, step 2`.
        let said = scaena_core::words::slides(deck);
        let said = |id: &str| deck.states.iter().position(|s| s.id == id).and_then(|i| said.get(i)).cloned();
        // A deck whose states do not resolve heads none of them: its slots are listed all the same.
        let snaps = scaena_core::tracking::resolve_states(deck).unwrap_or_default();
        let headline =
            |id: &str| (snaps.iter()).find(|s| s.state_id == id).and_then(|s| scaena_core::reading::headline(deck, s));
        // The text that heads it, which an editor types in when a finding asks for its headline.
        let headline_node = |id: &str| {
            (snaps.iter()).find(|s| s.state_id == id).and_then(|s| scaena_core::reading::headline_node(deck, s))
        };
        // Where each slide's words would go, folded into the slide before it (editor dogfood 6): an
        // editor's alone, whose module carries the operations.
        #[cfg(feature = "editor")]
        let folds: HashMap<String, serde_json::Value> = (scaena_ops::states::folds_to(deck, &snaps).into_iter())
            .map(|(state, to)| (state, serde_json::json!(to)))
            .collect();
        #[cfg(not(feature = "editor"))]
        let folds: HashMap<String, serde_json::Value> = HashMap::new();
        let slots: Vec<serde_json::Value> = (timeline.slots.iter())
            .map(|s| {
                let slide = slide(&s.state);
                let said = said(&s.state);
                let headline = headline(&s.state);
                let mut slot = serde_json::json!({ "state": s.state, "slide": slide, "said": said, "headline": headline, "start": s.start, "span": s.span, "hold": s.hold });
                if let Some(node) = headline_node(&s.state) {
                    slot["headlineNode"] = serde_json::Value::String(node);
                }
                if let Some(place) = story.get(&s.state) {
                    slot["story"] = place.json();
                }
                if let Some(to) = folds.get(&s.state) {
                    slot["foldsTo"] = to.clone();
                }
                slot
            })
            .collect();
        Ok(serde_json::Value::Array(slots))
    }

    /// Where `state` stands in the talk (lift-up FUNC-2): its section's title, its beat's claim, the
    /// seconds the beat is planned to take, and the seconds planned before the state comes up, as
    /// the spine paces the deck by its beats ([`scaena_core::spine::paced`]); none where no beat
    /// names it. What a presenter's view reads to say "ahead" or "behind".
    pub fn story_place(&mut self, state: &str) -> Result<Option<StoryPlace>, Error> {
        let timeline = self.timeline()?;
        Ok(story_places(&self.deck, &timeline).remove(state))
    }

    /// The span of `state`, ms: its transition and every motion of its cue. Past it, the
    /// state is at rest.
    pub fn duration(&mut self, state: &str) -> Result<f64, Error> {
        Ok(self.kept_timeline()?.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?.span)
    }

    /// The display list for `state`, `t_ms` into its cue (`f64::INFINITY`: at rest). At
    /// rest, the state laid out alone, once, and kept until the deck, its files, or the format
    /// change: what stands where is read from the same layout. Inside its cue, a sample of
    /// it, laid out on the first such frame and kept: the frames of one cue lay out once
    /// (SPEC §5).
    pub fn frame(&mut self, state: &str, t_ms: f64) -> Result<DisplayList, Error> {
        let slot = self.kept_timeline()?.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        let (start, span) = (slot.start, slot.span);
        if t_ms.is_nan() || t_ms >= span {
            #[cfg(feature = "editor")]
            if self.previewing.is_some() || self.previewing_theme.is_some() {
                let deck = self.previewing.as_ref().unwrap_or(&self.deck);
                let theme = self.previewing_theme.as_ref().unwrap_or(&self.theme);
                // The engine is built by now: the timeline took it.
                let engine = self.engine.as_mut().expect("built for the timeline");
                let format = self.format.as_deref();
                let req = FrameRequest { deck, theme, data: &self.data, state, t_ms, format };
                return Ok(engine.frame(&req)?.display_list);
            }
            // Its shaders at the time it comes to rest, or `t_ms` into its hold.
            let time = (start + if t_ms.is_finite() { t_ms } else { span }) / 1000.0;
            let moving = self.moving.clone();
            let scene = self.at_rest(state)?;
            return Ok(match moving {
                Some((nodes, by)) => scene.moved(time, &nodes.iter().map(String::as_str).collect::<Vec<_>>(), by),
                None => scene.draw_at(time),
            });
        }
        let cached = self.transition.as_ref().is_some_and(|(s, _)| s == state);
        if !cached {
            let transition = match self.prepared.take() {
                Some((s, transition)) if s == state => transition,
                _ => self.laid_into(state)?,
            };
            self.transition = Some((state.to_string(), transition));
        }
        Ok(self.transition.as_ref().expect("set above").1.frame(t_ms))
    }

    /// Lay out the cue into `state` ahead, in the format shown, while another rests: the state a
    /// show goes on to, whose first frame then lays out nothing (lift-up PERF-1). A state with no
    /// cue, or the one whose cue is kept already, needs nothing; an edit lets it go.
    pub fn prepare(&mut self, state: &str) -> Result<(), Error> {
        let slot = self.kept_timeline()?.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        let kept = |kept: &Option<(String, Transition)>| kept.as_ref().is_some_and(|(s, _)| s == state);
        if slot.span <= 0.0 || kept(&self.transition) || kept(&self.prepared) {
            return Ok(());
        }
        let transition = self.laid_into(state)?;
        self.prepared = Some((state.to_string(), transition));
        Ok(())
    }

    /// The cue into `state`, its two snapshots laid out, in the format shown. The engine is
    /// built by now: the timeline took it.
    fn laid_into(&mut self, state: &str) -> Result<Transition, Error> {
        let engine = self.engine.as_mut().expect("built for the timeline");
        let (deck, theme) = project(&self.deck, &self.theme, self.format.as_deref())?;
        Ok(engine.transition(&deck, &theme, &self.data, state)?)
    }

    /// `state` at rest in the format shown, laid out once and kept until the deck, its
    /// files, or the format change.
    fn at_rest(&mut self, state: &str) -> Result<&scaena_engine::sample::Scene, Error> {
        if self.rest.as_ref().is_none_or(|(s, _)| s != state) {
            // The engine is built by now: the span took it.
            self.duration(state)?;
            let engine = self.engine.as_mut().expect("built for the span");
            let format = self.format.as_deref();
            let req = FrameRequest {
                deck: &self.deck,
                theme: &self.theme,
                data: &self.data,
                state,
                t_ms: f64::INFINITY,
                format,
            };
            self.rest = Some((state.to_string(), engine.at_rest(&req)?));
        }
        Ok(&self.rest.as_ref().expect("laid out above").1)
    }

    /// What identifies `state`'s drawing at rest, in the format shown: its display list's digest
    /// (FNV-1a over its postcard bytes, as the goldens keep it), the one [`Session::frame`] at
    /// rest gives: a drag, or a patch previewed, draws in it as in a frame. One digest,
    /// one drawing, so a thumbnail painted from it stands until it changes (PLAN 2.35). What the
    /// canvas laid out stands: the state is laid out apart from it, unless it is that state, and
    /// its digest kept by a hash of all it is drawn from, across edits, so an edit lays out again
    /// only the states it changed (lift-up PERF-4).
    pub fn digest(&mut self, state: &str) -> Result<String, Error> {
        let slot = self.kept_timeline()?.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        // Its shaders at the time it comes to rest, as a frame at rest draws them.
        let time = (slot.start + slot.span) / 1000.0;
        // A drag, or a patch previewed, draws the state otherwise than it is at rest and moves
        // with the pointer (ADR-0013): a frame of it, as before, with nothing kept.
        #[cfg(feature = "editor")]
        let previewing = self.previewing.is_some() || self.previewing_theme.is_some();
        #[cfg(not(feature = "editor"))]
        let previewing = false;
        if self.moving.is_some() || previewing {
            return self.frame(state, f64::INFINITY)?.digest().map_err(|e| Error::Ops(e.to_string()));
        }
        let key = self.rest_key(state, time)?;
        if let Some(digest) = self.digests.get(&key) {
            return Ok(digest.clone());
        }
        let dl = match &self.rest {
            Some((shown, scene)) if shown == state => scene.draw_at(time),
            _ => {
                // The engine is built by now: the timeline took it.
                let engine = self.engine.as_mut().expect("built for the timeline");
                let format = self.format.as_deref();
                let req = FrameRequest {
                    deck: &self.deck,
                    theme: &self.theme,
                    data: &self.data,
                    state,
                    t_ms: f64::INFINITY,
                    format,
                };
                engine.at_rest(&req)?.draw_at(time)
            }
        };
        let digest = dl.digest().map_err(|e| Error::Ops(e.to_string()))?;
        if self.digests.len() >= DIGESTS_KEPT {
            self.digests.clear();
        }
        self.digests.insert(key, digest.clone());
        Ok(digest)
    }

    /// What `state` at rest is drawn from, in the format shown, as a key: the one [`Session::digest`]
    /// keeps its digest by, worked out with nothing laid out at rest or drawn. Two states that key
    /// alike draw alike, so a client keeps a drawing of a state by it and draws one again only
    /// where it changed, the drawing made away from the session (#1262's follow-up): a digest of a
    /// state edited lays it out where it is asked, on the Mac the window's thread.
    pub fn rest(&mut self, state: &str) -> Result<String, Error> {
        let slot = self.kept_timeline()?.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        // Its shaders' clock as it comes to rest, as `digest` draws it.
        let time = (slot.start + slot.span) / 1000.0;
        Ok(format!("{:016x}", self.rest_key(state, time)?))
    }

    /// A hash of everything `state` at rest is drawn from, at `time` seconds on the global
    /// timeline ([`scaena_engine::render::rest_key`]): the format shown, how often the bundle's
    /// files have changed, and what every state is drawn from and each state resolved, worked
    /// out once for what is laid out.
    fn rest_key(&mut self, state: &str, time: f64) -> Result<u64, Error> {
        if self.drawn.is_none() {
            let (deck, theme) = project(&self.deck, &self.theme, self.format.as_deref())?;
            let key = scaena_engine::render::drawn_from(&deck, &theme, &self.data);
            let snapshots = scaena_core::resolve_states(&deck).map_err(EngineError::from)?;
            let projected = match deck {
                std::borrow::Cow::Owned(deck) => Some(deck),
                std::borrow::Cow::Borrowed(_) => None,
            };
            self.drawn = Some(Drawn { key, projected, snapshots });
        }
        let drawn = self.drawn.as_ref().expect("worked out above");
        let deck = drawn.projected.as_ref().unwrap_or(&self.deck);
        let i = (drawn.snapshots.iter().position(|s| s.state_id == state))
            .ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        let mut h = std::hash::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        self.format.hash(&mut h);
        self.files_edition.hash(&mut h);
        scaena_engine::render::rest_key(drawn.key, deck, &drawn.snapshots, i, time).hash(&mut h);
        Ok(h.finish())
    }

    /// Each visible node's box in `state` at rest, in the format shown (ADR-0013): those that
    /// draw, in paint order, then the containers and groups that only hold others.
    pub fn boxes(&mut self, state: &str) -> Result<Vec<scaena_engine::geometry::NodeBox>, Error> {
        Ok(self.at_rest(state)?.boxes())
    }

    /// The nodes that draw at `point` (canvas units) in `state` at rest, in the format shown,
    /// topmost first, each with the containers it sits in (ADR-0013).
    pub fn hit(&mut self, state: &str, point: [f32; 2]) -> Result<Vec<scaena_engine::geometry::Hit>, Error> {
        Ok(self.at_rest(state)?.hit(point))
    }

    /// Each kind of code token as the theme the deck names draws it (PLAN 2.144, ADR-0029), in
    /// `code::Class::KINDS`' order: what the Theme tab's Code shows. Code is drawn on the theme's
    /// surface until it has a card of its own (PLAN 2.136), in the theme's code role.
    #[cfg(feature = "editor")]
    pub fn code_colors(&self) -> Result<Vec<CodeColor>, Error> {
        use scaena_core::code::Class;
        let theme = &self.theme;
        let role = theme.text_role(theme.code_role().unwrap_or("body")).map_err(|e| Error::Ops(e.to_string()))?;
        let [r, g, b, _] = theme.color("surface").map_err(|e| Error::Ops(e.to_string()))?.0;
        let looks = theme.code_looks([r, g, b], &role).map_err(|e| Error::Ops(e.to_string()))?;
        let syntax = theme.code.as_ref().and_then(|c| c.syntax.as_ref());
        let hex = |[r, g, b, _]: [u8; 4]| format!("#{r:02x}{g:02x}{b:02x}");
        Ok((Class::KINDS.iter().zip(scaena_core::words::SYNTAX))
            .map(|(&class, (kind, said))| {
                let named = syntax.and_then(|s| s.of(class)).and_then(|l| l.color.clone());
                let drawn = hex(looks[class as usize].color);
                // A color the theme names that does not read on its ground is drawn a step from it.
                let moved = named.as_deref().and_then(|n| theme.color(n).ok()).is_some_and(|c| hex(c.0) != drawn);
                CodeColor { kind: kind.to_string(), said: said.to_string(), drawn, named, moved }
            })
            .collect())
    }

    /// [`Session::boxes`] as a client lists them (ADR-0013): `[{ "node", "rect": [x, y, w, h],
    /// "parent"?, "draws", "transform"?, "locked"?, "takesWords"?, "words"?, "joins"?, "route"?
    /// }]`, canvas units. `transform` is where its own and its containers' draw it from `rect`
    /// (SPEC §3.3), `[a, b, c, d, e, f]`, where something moves it; `locked`, where the node is
    /// locked (PLAN 2.95), the node whose lock holds it: itself, or what holds it; `takesWords`, a
    /// shape that takes words, and `words`, the text that holds a shape's (PLAN 2.108); `joins`,
    /// the two nodes a connector joins, from and to, and `route`, its line's points, which a
    /// pointer picks it by (PLAN 2.109); `code`, a code text's language as the deck names it and as
    /// a person calls it, `{ "language", "said" }`, which its chip shows (PLAN 2.133).
    pub fn boxes_json(&mut self, state: &str) -> Result<Vec<serde_json::Value>, Error> {
        let boxes = self.boxes(state)?;
        // Each connector's line (PLAN 2.109).
        let routes: Vec<Option<Vec<[f32; 2]>>> = {
            let scene = self.at_rest(state)?;
            boxes.iter().map(|b| scene.route(&b.node)).collect()
        };
        // Locked, or held by what is, however deep (PLAN 2.95).
        let parents: std::collections::HashMap<&str, &str> =
            boxes.iter().filter_map(|b| Some((b.node.as_str(), b.parent.as_deref()?))).collect();
        let held = |node: &str| {
            let mut at = Some(node);
            let mut seen = 0;
            while let Some(n) = at.filter(|_| seen <= parents.len()) {
                if self.locked(n) {
                    return Some(n.to_string());
                }
                (at, seen) = (parents.get(n).copied(), seen + 1);
            }
            None
        };
        let locked: Vec<Option<String>> = boxes.iter().map(|b| held(&b.node)).collect();
        // Each code text's language, as the state shows it (PLAN 2.133).
        let codes: Vec<Option<serde_json::Value>> = {
            let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
            let snap = snapshots.into_iter().find(|s| s.state_id == state);
            (boxes.iter())
                .map(|b| {
                    let over = self.deck.overrides.get(&b.node).and_then(|o| o.get("code"));
                    let code = over.or_else(|| snap.as_ref()?.nodes.get(&b.node)?.get("code"))?;
                    let name = code.get("language").and_then(serde_json::Value::as_str).unwrap_or("plain");
                    let said = scaena_core::code::language(name).map_or(name, |l| l.said);
                    Some(serde_json::json!({ "language": name, "said": said }))
                })
                .collect()
        };
        // Each shape's words (PLAN 2.108): the text it holds, where the state shows it.
        let words: std::collections::HashMap<&str, &str> = (self.deck.nodes.iter())
            .filter(|(id, _)| boxes.iter().any(|b| b.node == **id))
            .filter_map(|(id, n)| Some((scaena_core::tracking::words_of(&self.deck, n)?, id.as_str())))
            .collect();
        let shapes: Vec<Option<(bool, Option<String>)>> = (boxes.iter())
            .map(|b| {
                let node =
                    (self.deck.nodes.get(&b.node)).filter(|n| n.node_type == scaena_core::document::NodeType::Shape)?;
                let kind = node.props.get("kind").and_then(serde_json::Value::as_str);
                Some((!matches!(kind, Some("line" | "arrow")), words.get(b.node.as_str()).map(|w| w.to_string())))
            })
            .collect();
        Ok((boxes.into_iter().zip(locked).zip(shapes).zip(routes).zip(codes))
            .map(|((((b, locked), shape), route), code)| {
                let mut out =
                    serde_json::json!({ "node": b.node, "rect": b.rect, "parent": b.parent, "draws": b.draws });
                if let Some(map) = b.transform {
                    out["transform"] = serde_json::json!(map);
                }
                // A shape that takes words, and the text that holds them, if any (PLAN 2.108).
                if let Some((takes, held)) = shape {
                    if takes {
                        out["takesWords"] = serde_json::json!(true);
                    }
                    if let Some(words) = held {
                        out["words"] = serde_json::json!(words);
                    }
                }
                // A connector, and what it joins (PLAN 2.109), which place it: the canvas moves
                // and resizes none.
                if let Some((from, to)) = self.deck.nodes.get(&b.node).and_then(scaena_core::tracking::connects_of) {
                    out["joins"] = serde_json::json!([from, to]);
                }
                if let Some(route) = route {
                    out["route"] = serde_json::json!(route);
                }
                if let Some(by) = locked {
                    out["locked"] = serde_json::json!(by);
                }
                if let Some(code) = code {
                    out["code"] = code;
                }
                out
            })
            .collect())
    }

    /// `text` tidied as a paste of code in `language` is (PLAN 2.133, `code::tidy`), its tabs to the
    /// stops the theme sets for code: what a paste into a code text being typed in puts there.
    pub fn tidied(&self, text: &str, language: &str) -> String {
        let tab = self.theme.code.as_ref().and_then(|c| c.tab).map_or(4, usize::from);
        scaena_core::code::tidy(text, scaena_core::code::lang(language), tab).text
    }

    /// The words of code text `node` as `state` shows them, the deck's `overrides` over it: what
    /// Copy Code puts on the clipboard as text (PLAN 2.133). An error where it is no code there.
    pub fn code_words(&self, state: &str, node: &str) -> Result<String, Error> {
        let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let mut shown = (snapshots.into_iter().find(|s| s.state_id == state))
            .and_then(|mut s| s.nodes.shift_remove(node))
            .ok_or_else(|| Error::Ops(format!("`{node}` is not on screen in `{state}`")))?;
        if let Some(over) = self.deck.overrides.get(node) {
            scaena_core::tracking::merge_props(&mut shown, over);
        }
        match (shown.get("code").is_some_and(serde_json::Value::is_object), shown.get("text")) {
            (true, Some(serde_json::Value::String(text))) => Ok(text.clone()),
            _ => Err(Error::Ops(format!("`{node}` is no code in `{state}`"))),
        }
    }

    /// The patch Make Code makes of `node` (PLAN 2.139, `scaena_ops::coding`): `code` in
    /// `language`, else in the language its words read as, else plain text, and the theme's code
    /// role; its runs folded into its `text`, and what a code text does not take (E106) taken away
    /// wherever the node's are written. One patch, one step to undo.
    #[cfg(feature = "editor")]
    pub fn coding(&self, node: &str, language: Option<&str>) -> Result<Vec<serde_json::Value>, Error> {
        scaena_ops::coding::coding(&self.deck, &self.theme, node, language).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch Not Code makes of `node` (PLAN 2.139): `code` taken away from it, from every delta,
    /// and from the overrides, and the text set in `body` where it was set in the code role.
    #[cfg(feature = "editor")]
    pub fn uncoding(&self, node: &str) -> Result<Vec<serde_json::Value>, Error> {
        scaena_ops::coding::uncoding(&self.deck, &self.theme, node).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that sets code text `node`'s lines in focus in `state` to those `said` names in its
    /// gutter's numbers, "2–4, 7" (PLAN 2.140, `scaena_core::code::focus::read`): Focus on These
    /// Lines, the inspector's Lines in Focus, and, with nothing said, Clear Focus. Written into
    /// `state`'s own props, the states after it as they were (`scaena_ops::coding::focusing`). An
    /// error says, in a sentence, a line the code does not have.
    #[cfg(feature = "editor")]
    pub fn focusing(&self, state: &str, node: &str, said: &str) -> Result<Vec<serde_json::Value>, Error> {
        let ops = |e: scaena_ops::OpsError| Error::Ops(e.to_string());
        let (start, lines) = scaena_ops::coding::numbered(&self.deck, state, node).map_err(ops)?;
        let focus = scaena_core::code::focus::read(said, start, lines).map_err(Error::Ops)?;
        scaena_ops::coding::focusing(&self.deck, state, node, &focus).map_err(ops)
    }

    /// The patch Walk Through Lines… makes of code text `node` from `state` (PLAN 2.140): `state`
    /// shows the lines the first of `steps` names, and a step after it each of the rest's, each in
    /// its gutter's numbers as [`Session::focusing`] reads them, nothing or every line the whole
    /// block; the states after them as they were (`scaena_ops::coding::walking`). An error names
    /// the step, by its number, whose lines the code does not have.
    #[cfg(feature = "editor")]
    pub fn walking(&self, state: &str, node: &str, steps: &[String]) -> Result<Vec<serde_json::Value>, Error> {
        let ops = |e: scaena_ops::OpsError| Error::Ops(e.to_string());
        let (start, lines) = scaena_ops::coding::numbered(&self.deck, state, node).map_err(ops)?;
        let read = (steps.iter().enumerate())
            .map(|(k, said)| {
                scaena_core::code::focus::read(said, start, lines)
                    .map_err(|e| Error::Ops(format!("Step {}: {e}", k + 1)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        scaena_ops::coding::walking(&self.deck, state, node, &read).map_err(ops)
    }

    /// The patch Tidy Code makes of `node` as `state` shows it (PLAN 2.139): a `replace_text` for
    /// each run of lines tidying changes, written where the text lives. Empty where it is tidy.
    #[cfg(feature = "editor")]
    pub fn tidying(&self, state: &str, node: &str) -> Result<Vec<serde_json::Value>, Error> {
        scaena_ops::coding::tidying(&self.deck, &self.theme, state, node).map_err(|e| Error::Ops(e.to_string()))
    }

    /// `text` with `from` to `to` selected after `key` in a code text, as a code editor answers it
    /// (PLAN 2.139, `scaena_core::code::keyed`): `{ "text", "from", "to" }`, which an editor makes a
    /// `replace_text` of as of what is typed. `key` is `Tab`, `Shift+Tab`, or `Return`; `tab` the
    /// columns between the text's tab stops, its carets' `code.tab`; and the offsets UTF-16 code
    /// units, as a page and Swift count a string; `language` the text's `code.language`, so a
    /// Makefile's stop is a tab. None for a key code does not answer, or a selection off the
    /// text's characters.
    pub fn keyed(
        text: &str,
        from: usize,
        to: usize,
        key: &str,
        tab: usize,
        language: Option<&str>,
    ) -> Option<serde_json::Value> {
        let key = scaena_core::code::Key::named(key)?;
        let byte = |units: usize| {
            let mut counted = 0;
            for (b, c) in text.char_indices() {
                if counted >= units {
                    return (counted == units).then_some(b);
                }
                counted += c.len_utf16();
            }
            (counted == units).then_some(text.len())
        };
        let keyed = scaena_core::code::keyed(text, byte(from)?, byte(to)?, key, tab, language)?;
        let units = utf16(&keyed.text);
        Some(serde_json::json!({ "text": keyed.text, "from": units(keyed.from), "to": units(keyed.to) }))
    }

    /// [`Session::hit`] as a client lists them (ADR-0013): `[{ "node", "rect", "containers",
    /// "transform"?, "locked"? }]`, each node's containers innermost first, read through its
    /// transform as a box's is; `locked` where the node is locked (PLAN 2.95), which a pointer
    /// passes over: the node whose lock holds it, itself or the innermost container locked.
    pub fn hits_json(&mut self, state: &str, point: [f32; 2]) -> Result<Vec<serde_json::Value>, Error> {
        Ok((self.hit(state, point)?.into_iter())
            .map(|h| {
                let locked = std::iter::once(&h.node).chain(&h.containers).find(|n| self.locked(n)).cloned();
                let mut out = serde_json::json!({ "node": h.node, "rect": h.rect, "containers": h.containers });
                if let Some(map) = h.transform {
                    out["transform"] = serde_json::json!(map);
                }
                if let Some(by) = locked {
                    out["locked"] = serde_json::json!(by);
                }
                out
            })
            .collect())
    }

    /// Whether `node` is locked (PLAN 2.95): its own `locked`, which holds in every state. What a
    /// locked container or group holds is locked with it, as the canvas reads it.
    pub fn locked(&self, node: &str) -> bool {
        self.deck.nodes.get(node).and_then(|n| n.props.get("locked")).and_then(serde_json::Value::as_bool) == Some(true)
    }

    /// What locks `node` laid out as `boxes` (PLAN 2.95): the node itself, or the innermost
    /// container or group it sits in that is locked, however deep.
    #[cfg(feature = "editor")]
    fn lock_on(&self, boxes: &[scaena_engine::geometry::NodeBox], node: &str) -> Option<String> {
        let mut at = Some(node);
        for _ in 0..=boxes.len() {
            let n = at?;
            if self.locked(n) {
                return Some(n.to_string());
            }
            at = boxes.iter().find(|b| b.node == n).and_then(|b| b.parent.as_deref());
        }
        None
    }

    /// The chart mark or table row drawn at `point` (canvas units) in `state` at rest, in the
    /// format shown, with the rows of its source it was made from (PLAN 2.64). `None` where the
    /// topmost node there is no chart or table, or the point falls between its marks.
    pub fn mark_at(&mut self, state: &str, point: [f32; 2]) -> Result<Option<scaena_engine::marks::DataMark>, Error> {
        Ok(self.at_rest(state)?.mark_at(point))
    }

    /// What `rows` of data source `source` draw in `state` at rest, in the format shown: each
    /// chart mark and table row made from any of them, in paint order (PLAN 2.64).
    pub fn marks_of(
        &mut self,
        state: &str,
        source: &str,
        rows: &[usize],
    ) -> Result<Vec<scaena_engine::marks::DataMark>, Error> {
        Ok(self.at_rest(state)?.marks_of(source, rows))
    }

    /// The chart annotation drawn at `point` (canvas units) in `state` at rest, in the format
    /// shown (PLAN 2.67): its chart and its place among the chart's `annotations`. `None`
    /// where the topmost node there is no chart, or the point is on none of its annotations.
    pub fn note_at(&mut self, state: &str, point: [f32; 2]) -> Result<Option<scaena_engine::marks::NoteMark>, Error> {
        Ok(self.at_rest(state)?.note_at(point))
    }

    /// Chart `node`'s marks and annotations in `state` at rest, in the format shown (PLAN 2.75):
    /// what the keys step through. `None` for a node the state does not draw, or one that is no
    /// chart.
    #[allow(clippy::type_complexity)]
    pub fn marks_in(
        &mut self,
        state: &str,
        node: &str,
    ) -> Result<Option<(Vec<scaena_engine::marks::DataMark>, Vec<scaena_engine::marks::NoteMark>)>, Error> {
        Ok(self.at_rest(state)?.marks_in(node))
    }

    /// Where a callout of chart `node` dropped at `point` (canvas units) in `state` at rest
    /// would stand, in the format shown (PLAN 2.67): on the mark there, or at the category or
    /// the x nearest across and the value there. `None` for a node that is no chart, or a
    /// donut.
    pub fn callout_at(
        &mut self,
        state: &str,
        node: &str,
        point: [f32; 2],
    ) -> Result<Option<scaena_core::model::values::AnnotationAt>, Error> {
        Ok(self.at_rest(state)?.callout_at(node, point))
    }

    /// The layout `state` uses and its slots in the format shown (PLAN 2.71): what the canvas
    /// draws to edit it. None for a state that names no layout.
    pub fn layout(&mut self, state: &str) -> Result<Option<(String, Vec<scaena_engine::guides::SlotBox>)>, Error> {
        Ok(scaena_engine::guides::layout(&self.deck, &self.theme, state, self.format.as_deref())?)
    }

    /// Shape `node`'s outline in `state` at rest, in the format shown (PLAN 2.68): its points,
    /// a rect's corner radius, and the theme's radius steps. `None` for a node the state does
    /// not draw, or one that is no shape.
    pub fn outline(&mut self, state: &str, node: &str) -> Result<Option<scaena_engine::geometry::Outline>, Error> {
        // A connector's points are its route's (PLAN 2.109): there is nothing of it to reshape.
        if self.deck.nodes.get(node).and_then(scaena_core::tracking::connects_of).is_some() {
            return Ok(None);
        }
        self.at_rest(state)?;
        let scene = &self.rest.as_ref().expect("laid out above").1;
        Ok(scene.outline(node, &self.theme))
    }

    /// Image `node`'s framing in `state` at rest, in the format shown (PLAN 2.74): where its whole
    /// is drawn, the part that shows, its crop, and its focal point. `None` for a node the state
    /// does not draw, or one that is no image.
    pub fn framing(&mut self, state: &str, node: &str) -> Result<Option<scaena_engine::geometry::Framing>, Error> {
        Ok(self.at_rest(state)?.framing(node))
    }

    /// The point of image `node` drawn under `point` in `state` at rest, in fractions of the
    /// part its crop keeps: what a focal point picked there is (PLAN 2.45). `None` off the image,
    /// or for a node that is no image.
    pub fn focal_at(&mut self, state: &str, node: &str, point: [f32; 2]) -> Result<Option<[f32; 2]>, Error> {
        Ok(self.at_rest(state)?.image_point(node, point))
    }

    /// Where `node` may go in `state` at rest, in the format shown (ADR-0013): what holds
    /// it, its cell, and the tracks, slots, or order a drag snaps it to.
    pub fn targets(&mut self, state: &str, node: &str) -> Result<&scaena_engine::geometry::Targets, Error> {
        // Kept for the nodes a gesture moves, until the deck, its files, or the format change.
        let kept = self.targets.iter().position(|(s, n, _)| s == state && n == node);
        if kept.is_none() {
            self.duration(state)?;
            let engine = self.engine.as_mut().expect("built for the span");
            let format = self.format.as_deref();
            let req = FrameRequest {
                deck: &self.deck,
                theme: &self.theme,
                data: &self.data,
                state,
                t_ms: f64::INFINITY,
                format,
            };
            let found = engine.targets(&req, node)?;
            if self.targets.len() >= 64 {
                self.targets.remove(0);
            }
            self.targets.push((state.to_string(), node.to_string(), found));
        }
        let at = kept.unwrap_or(self.targets.len() - 1);
        Ok(&self.targets[at].2)
    }

    /// Where the box `to` (`node`'s cell as a drag left it) lands in `state` when it snaps
    /// `how`, with the patch that puts the node there, or, to `fork` it, keeps it to `state`;
    /// `None` where nothing places the node that way.
    #[cfg(feature = "editor")]
    pub fn snap(
        &mut self,
        state: &str,
        node: &str,
        how: scaena_ops::inspect::SnapMode,
        to: [f32; 4],
        fork: bool,
    ) -> Result<Option<scaena_ops::inspect::Snapped>, Error> {
        let found = self.targets(state, node)?.clone();
        scaena_ops::inspect::snap(&found, how, to, state, fork).map_err(|e| Error::Deck(e.to_string()))
    }

    /// The theme's grid in the format shown, as the editor's guides draw it (PLAN 2.57).
    #[cfg(feature = "editor")]
    pub fn grid(&self) -> Result<scaena_engine::guides::Guides, Error> {
        Ok(scaena_engine::guides::grid(&self.deck, &self.theme, self.format.as_deref())?)
    }

    /// What a box `moving` move in `state` at rest, in the format shown, may meet (PLAN 2.57):
    /// what else draws, and the canvas, as [`scaena_engine::guides::around`] says. Nothing where
    /// one of them is drawn elsewhere than its placement puts it, by its transform or what holds
    /// it: a drag of it shows no guides.
    #[cfg(feature = "editor")]
    fn around(&mut self, state: &str, moving: &[&str]) -> Result<Vec<[f32; 4]>, Error> {
        let scene = self.at_rest(state)?;
        let boxes = scene.boxes();
        let plain = moving.iter().all(|n| boxes.iter().any(|b| b.node == *n && b.transform.is_none()));
        Ok(match plain {
            true => scaena_engine::guides::around(&boxes, scene.canvas, moving),
            false => Vec::new(),
        })
    }

    /// Where the box `to` lands, as [`Session::snap`] says, and the guides it meets there (PLAN
    /// 2.57): a line wherever one of its edges, or its middle, meets another box's or the
    /// canvas's. Off the grid (`free`), it goes first the least way that brings one onto another
    /// within `reach` canvas units. Into a slot or among a stack's children, it meets none.
    #[cfg(feature = "editor")]
    #[allow(clippy::type_complexity)]
    pub fn guided(
        &mut self,
        state: &str,
        node: &str,
        how: scaena_ops::inspect::SnapMode,
        to: [f32; 4],
        fork: bool,
        reach: f32,
    ) -> Result<Option<(scaena_ops::inspect::Snapped, Vec<[f32; 4]>)>, Error> {
        use scaena_engine::guides;
        use scaena_ops::inspect::SnapMode;
        let cell = self.targets(state, node)?.cell;
        let around = self.around(state, &[node])?;
        let to = match how {
            SnapMode::Free => guides::align(to, cell, &around, reach),
            _ => to,
        };
        let Some(snapped) = self.snap(state, node, how, to, fork)? else { return Ok(None) };
        let lines = match how {
            SnapMode::Move | SnapMode::Resize | SnapMode::Free => guides::meets(snapped.cell, &around),
            SnapMode::Slot | SnapMode::Order => Vec::new(),
        };
        Ok(Some((snapped, lines)))
    }

    /// Where the box `to` lands as a presentation app's drag puts it (PLAN 3.19, ADR-0024): where
    /// it was let go, after it goes the least way, within `reach` canvas units, that brings an edge
    /// of it, or its middle, onto another box's, the canvas's, or a track of the theme's grid; on
    /// the grid's tracks all round, by those cells, as a drag on the grid places it, else by a
    /// `rect`. With the guides it meets there, the grid's tracks among them. None where nothing
    /// places the node so: a stack's child, or a grid container's.
    #[cfg(feature = "editor")]
    #[allow(clippy::type_complexity)]
    pub fn guided_freely(
        &mut self,
        state: &str,
        node: &str,
        to: [f32; 4],
        fork: bool,
        reach: f32,
    ) -> Result<Option<(scaena_ops::inspect::Snapped, Vec<[f32; 4]>)>, Error> {
        use scaena_engine::guides;
        use scaena_ops::inspect::SnapMode;
        let found = self.targets(state, node)?.clone();
        let mut magnets = self.around(state, &[node])?;
        // The theme's grid draws it in too, each column down the canvas and each row across it;
        // nothing does where it is drawn turned, as `around` says.
        if !magnets.is_empty() {
            let canvas = self.at_rest(state)?.canvas;
            magnets.extend(found.columns.iter().map(|c| [c[0], 0.0, c[1] - c[0], canvas[1]]));
            magnets.extend(found.rows.iter().map(|r| [0.0, r[0], canvas[0], r[1] - r[0]]));
        }
        let to = guides::align(to, found.cell, &magnets, reach);
        let on = |tracks: &[[f32; 2]], start: f32, end: f32| {
            tracks.iter().any(|t| (t[0] - start).abs() <= 0.5) && tracks.iter().any(|t| (t[1] - end).abs() <= 0.5)
        };
        let cells = on(&found.columns, to[0], to[0] + to[2]) && on(&found.rows, to[1], to[1] + to[3]);
        let how = if cells { SnapMode::Resize } else { SnapMode::Free };
        let Some(snapped) = self.snap(state, node, how, to, fork)? else { return Ok(None) };
        let lines = guides::meets(snapped.cell, &magnets);
        Ok(Some((snapped, lines)))
    }

    /// `nodes`, children of one container, moved together `by` (PLAN 2.42) as
    /// [`Session::arranging`] moves them, and the guides the box around them meets where they
    /// land (PLAN 2.57). Off the grid (`free`), that box goes first the least way that brings an
    /// edge, or its middle, onto another's within `reach` canvas units.
    #[cfg(feature = "editor")]
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    pub fn together(
        &mut self,
        state: &str,
        nodes: &[String],
        by: [f32; 2],
        free: bool,
        fork: bool,
        reach: f32,
    ) -> Result<Option<(scaena_ops::arrange::Arranged, Vec<[f32; 4]>)>, Error> {
        use scaena_engine::guides;
        let cells = nodes.iter().map(|n| self.targets(state, n).map(|t| t.cell)).collect::<Result<Vec<_>, _>>()?;
        let moving: Vec<&str> = nodes.iter().map(String::as_str).collect();
        let around = self.around(state, &moving)?;
        let by = match (free, guides::union(&cells)) {
            (true, Some(from)) => {
                let to = guides::align([from[0] + by[0], from[1] + by[1], from[2], from[3]], from, &around, reach);
                [to[0] - from[0], to[1] - from[1]]
            }
            _ => by,
        };
        let how = scaena_ops::arrange::How::Together { by, free };
        let Some(arranged) = self.arranging(state, nodes, how, fork)? else { return Ok(None) };
        let landed: Vec<[f32; 4]> = arranged.landed.iter().map(|l| l.cell).collect();
        let lines = guides::union(&landed).map_or_else(Vec::new, |cell| guides::meets(cell, &around));
        Ok(Some((arranged, lines)))
    }

    /// Draw nodes, and what they hold, `by` canvas units from where they stand in the frames at
    /// rest that follow, from the state as laid out at rest: what a drag shows as it moves,
    /// laying nothing out (ADR-0013). `None` puts them back.
    pub fn set_moving(&mut self, moving: Option<(Vec<String>, [f32; 2])>) {
        self.moving = moving;
    }

    /// Paint the preview's frames through `view`, `[x, y, w, h]` canvas units: the part of
    /// the canvas a zoomed editor shows, painted at the size shown (PLAN 2.46). `None` shows
    /// the whole canvas. A view that is not a part of some size is refused.
    pub fn set_view(&mut self, view: Option<[f32; 4]>) -> Result<(), Error> {
        if let Some([x, y, w, h]) = view
            && !([x, y, w, h].iter().all(|v| v.is_finite()) && w > 0.0 && h > 0.0)
        {
            return Err(Error::Deck(format!("a view is a part of the canvas with a size: [{x}, {y}, {w}, {h}]")));
        }
        self.view = view;
        Ok(())
    }

    /// `state` at `t_ms`, as the preview shows it: through the view, if it is zoomed in.
    pub fn viewed(&mut self, state: &str, t_ms: f64) -> Result<DisplayList, Error> {
        let dl = self.frame(state, t_ms)?;
        Ok(match self.view {
            Some(view) => dl.viewed(view),
            None => dl,
        })
    }

    /// `nodes`, children of one container, arranged `how` in `state` at rest, in the format
    /// shown (PLAN 2.42): where each lands and the patch that puts them there, made in `state`
    /// or, to `fork` it, kept there; `None` where nothing moves them that way.
    #[cfg(feature = "editor")]
    pub fn arranging(
        &mut self,
        state: &str,
        nodes: &[String],
        how: scaena_ops::arrange::How,
        fork: bool,
    ) -> Result<Option<scaena_ops::arrange::Arranged>, Error> {
        // A connector goes where what it joins goes (PLAN 2.109): only its order is its own.
        let placed: Vec<String>;
        let nodes = match how {
            scaena_ops::arrange::How::Order(_) => nodes,
            _ => {
                let connector =
                    |n: &String| self.deck.nodes.get(n).and_then(scaena_core::tracking::connects_of).is_some();
                placed = nodes.iter().filter(|n| !connector(n)).cloned().collect();
                if placed.is_empty() {
                    return Err(Error::Ops("a connector goes where what it joins goes: arrange what it joins".into()));
                }
                &placed[..]
            }
        };
        let found = nodes.iter().map(|n| self.targets(state, n).cloned()).collect::<Result<Vec<_>, _>>()?;
        let boxes = self.boxes(state)?;
        let (deck, _) = project(&self.deck, &self.theme, self.format.as_deref())?;
        let deck = deck.into_owned();
        let snaps = scaena_core::resolve_states(&deck).map_err(|e| Error::Deck(e.to_string()))?;
        let snap =
            snaps.iter().find(|s| s.state_id == state).ok_or_else(|| Error::Ops(format!("no state `{state}`")))?;
        let shown = scaena_engine::cascade::with_overrides(&deck, snap);
        // Where a node moved in may go in another container, asked of the engine only then.
        let mut into = |node: &str, holder: Option<&str>| {
            self.targets_into(state, node, holder).map_err(|e| scaena_ops::OpsError::new(e.to_string()))
        };
        scaena_ops::arrange::arrange(&deck, &shown, &boxes, nodes, found, how, fork, &mut into)
            .map_err(|e| Error::Ops(e.message))
    }

    /// Where `node` may go in `state` at rest, in the format shown, `into` another container,
    /// or onto the canvas for `None` (PLAN 2.50).
    #[cfg(feature = "editor")]
    pub fn targets_into(
        &mut self,
        state: &str,
        node: &str,
        into: Option<&str>,
    ) -> Result<scaena_engine::geometry::Targets, Error> {
        self.duration(state)?;
        let engine = self.engine.as_mut().expect("built for the span");
        let format = self.format.as_deref();
        let req =
            FrameRequest { deck: &self.deck, theme: &self.theme, data: &self.data, state, t_ms: f64::INFINITY, format };
        Ok(engine.targets_into(&req, node, into)?)
    }

    /// Each text of the deck that `query` matches, once for each place it is written, with
    /// the states that show it from there (PLAN 2.47), and each cell of its data files.
    #[cfg(feature = "editor")]
    pub fn find(&self, query: &scaena_core::patch::Query) -> Result<Vec<scaena_core::patch::Found>, Error> {
        scaena_ops::find::find(&self.bundle(), query).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that replaces what `query` matches with `with` (PLAN 2.47): every match, a
    /// `replace_text` where each text lives, or, with `one`, `[text, match]` into what
    /// [`Session::find`] gives, that match alone.
    #[cfg(feature = "editor")]
    pub fn replacing(
        &self,
        query: &scaena_core::patch::Query,
        with: &str,
        one: Option<[usize; 2]>,
    ) -> Result<Vec<serde_json::Value>, Error> {
        let found = self.find(query)?;
        let found = match one {
            None => found,
            Some([i, k]) => {
                let mut text = found.get(i).filter(|f| k < f.matches.len()).cloned().ok_or_else(|| {
                    Error::Ops(format!(
                        "there is no match {k} of text {i}: `{}` is in {} texts",
                        query.find,
                        found.len()
                    ))
                })?;
                text.matches = vec![text.matches[k]];
                vec![text]
            }
        };
        Ok(scaena_core::patch::replacing(&found, with))
    }

    /// Show `ops` (a patch) as if it were made, without making it: frames at rest draw the
    /// deck it would make, laid out once a frame, until it is let go (`None`) or the deck
    /// changes. A resize shows its text reflowed this way when it pauses (ADR-0013).
    #[cfg(feature = "editor")]
    pub fn preview(&mut self, ops: Option<&[serde_json::Value]>) -> Result<(), Error> {
        self.previewing = match ops {
            None => None,
            Some(ops) => {
                let doc = self.deck.to_value().map_err(|e| Error::Deck(e.to_string()))?;
                let compiled = scaena_core::patch::compile(&doc, ops, &editor::Handed(&self.files))
                    .map_err(|e| Error::Ops(e.to_string()))?;
                Some(Deck::from_value(&compiled.doc).map_err(Error::Deck)?)
            }
        };
        Ok(())
    }

    /// The states `ops` (a patch) would change what shows in, by id, with nothing made,
    /// validated, or linted: what the editor says of a drag before it is dropped ("in 3
    /// states", ADR-0013).
    #[cfg(feature = "editor")]
    pub fn reach(&self, ops: &[serde_json::Value]) -> Result<Vec<String>, Error> {
        let places = self.theme.furniture.as_ref();
        scaena_ops::patch::reach(&self.deck, &editor::Handed(&self.files), places, ops)
            .map_err(|e| Error::Ops(e.to_string()))
    }

    /// Where a caret stands in `node`'s text in `state` at rest, in the format shown
    /// (ADR-0013, PLAN 2.32): each character as written, on its line, from the layout the
    /// frames at rest draw. `None` for a node that is no text there.
    pub fn carets(&mut self, state: &str, node: &str) -> Result<Option<scaena_engine::carets::Carets>, Error> {
        Ok(self.at_rest(state)?.carets(node))
    }

    /// [`Session::carets`] as a page and the Mac take it (PLAN 2.32, 3.6): `{ "text", "lines":
    /// [{ "top", "bottom", "x", "start", "end", "broken", "chars": [[offset, lead, trail]] }],
    /// "items": [{ "kind", "level", "marker" } | null], "links": [[from, to, { "href" } | {
    /// "state" }]], "code": { "tab", "from" } | null }`, canvas units, its offsets in UTF-16 code
    /// units, as JavaScript and Swift count a string; `items` each paragraph as a list's item
    /// (ADR-0018), `links` each stretch of it a link goes from (PLAN 2.70), which ⌘K shows, and
    /// `code`, where it is code, its tab stops and its first line's number, which its keys read
    /// (PLAN 2.139). Null for a node that is no text there.
    pub fn carets_json(&mut self, state: &str, node: &str) -> Result<serde_json::Value, Error> {
        let Some(c) = self.carets(state, node)? else { return Ok(serde_json::Value::Null) };
        let units = utf16(&c.text);
        let lines: Vec<serde_json::Value> = (c.lines.iter())
            .map(|l| {
                let chars: Vec<_> =
                    l.chars.iter().map(|ch| serde_json::json!([units(ch.offset), ch.lead, ch.trail])).collect();
                serde_json::json!({
                    "top": l.top, "bottom": l.bottom, "x": l.x, "start": units(l.start), "end": units(l.end),
                    "broken": l.broken, "chars": chars,
                })
            })
            .collect();
        let mut start = 0;
        let mut links = Vec::new();
        for look in &c.looks {
            if let Some(link) = &look.link {
                links.push(serde_json::json!([units(start), units(look.end), link]));
            }
            start = look.end;
        }
        Ok(serde_json::json!({ "text": c.text, "lines": lines, "items": c.items, "links": links, "code": c.code }))
    }

    /// What an inspector offers for `node` as `state` shows it (ADR-0013, PLAN 2.33): each
    /// property it edits, with the theme's names for it or what the schema allows, the value
    /// shown, and where that value lives, which is where a `choose` patch writes. A chart's or a
    /// table's fields are the columns of the data handed over (PLAN 2.41). Each is worded as an
    /// editor shows it (PLAN 2.99): the node named by what it shows, each field labeled, and each
    /// value said.
    pub fn choices(&self, state: &str, node: &str) -> Result<scaena_core::choices::Choices, Error> {
        let mut c =
            scaena_core::choices::choices(&self.deck, &self.theme, state, node, &*self.files).map_err(Error::Ops)?;
        scaena_core::words::choices(&mut c, &self.deck, &self.theme);
        Ok(c)
    }

    /// `node`'s look as `state` shows it (PLAN 2.58): each property of its type's look and the
    /// value shown, which ⌥⌘C picks up.
    pub fn look(&self, state: &str, node: &str) -> Result<scaena_core::looks::Look, Error> {
        scaena_core::looks::look(&self.deck, &self.theme, state, node, &*self.files).map_err(Error::Ops)
    }

    /// `look` put on `nodes` in `state` (PLAN 2.58): the patch of `choose`s that ⌥⌘V makes, each
    /// written where that node's own value lives, and the nodes that look so already or take
    /// none of it, with why.
    pub fn putting(
        &self,
        state: &str,
        look: &scaena_core::looks::Look,
        nodes: &[String],
    ) -> Result<scaena_core::looks::Put, Error> {
        scaena_core::looks::putting(&self.deck, &self.theme, state, look, nodes, &*self.files).map_err(Error::Ops)
    }

    /// What an inspector offers for the characters `from` to `to` (Unicode scalar values) of
    /// `node`'s text as `state` shows it (PLAN 2.38): each look a run of its own takes, with
    /// the first character's, which a `style_text` patch sets.
    pub fn character_choices(
        &self,
        state: &str,
        node: &str,
        from: usize,
        to: usize,
    ) -> Result<scaena_core::choices::Choices, Error> {
        let mut c =
            scaena_core::choices::characters(&self.deck, &self.theme, state, node, (from, to)).map_err(Error::Ops)?;
        scaena_core::words::choices(&mut c, &self.deck, &self.theme);
        Ok(c)
    }

    /// The deck in another theme (PLAN 2.39), as `theme --apply` re-themes a bundle: the theme
    /// file at `path` in the bundle, or `text` written there first, a theme that ships, which
    /// the page carries with its fonts (`fonts`, by the paths its families give them). A path
    /// the bundle holds with other bytes takes the next name free. A theme that would leave
    /// the deck invalid is refused, and the deck keeps its own; else the deck names it, by
    /// `user` at `at` (seconds since the epoch), and frames are drawn in it from now on.
    #[cfg(feature = "editor")]
    pub fn retheme(
        &mut self,
        path: &str,
        text: Option<&str>,
        fonts: BTreeMap<String, Vec<u8>>,
        at: Option<i64>,
    ) -> Result<scaena_ops::theme::Themed, Error> {
        let (rel, text) = match text {
            Some(text) => (self.free_path(path, text.as_bytes()), text.to_string()),
            None => {
                let bytes = self.files.get(path).ok_or_else(|| Error::Ops(format!("the bundle holds no `{path}`")))?;
                let text = String::from_utf8(bytes.clone()).map_err(|_| Error::Ops(format!("`{path}` is not text")))?;
                (path.to_string(), text)
            }
        };
        if self.deck.theme.as_ref().and_then(|t| t.as_str()) == Some(&rel) {
            return Err(Error::Ops(format!("the deck is in `{rel}` already")));
        }
        let copy = self.files.get(&rel).is_none_or(|bytes| bytes != text.as_bytes());
        let (themed, write) = scaena_ops::theme::theming(&self.bundle(), &rel, &text, &fonts, copy, false, true)?;
        if !themed.refused {
            self.write(Some(write), assistant::Caller { author: "user", at })?;
        }
        Ok(themed)
    }

    /// `path`, or where the bundle holds other bytes there, the first of `name-2.theme.json`,
    /// `name-3.theme.json`, … it holds nothing at, or these bytes.
    #[cfg(feature = "editor")]
    fn free_path(&self, path: &str, bytes: &[u8]) -> String {
        let fits = |p: &str| self.files.get(p).is_none_or(|held| held == bytes);
        if fits(path) {
            return path.to_string();
        }
        let (stem, ext) = path.strip_suffix(".theme.json").map_or((path, ""), |stem| (stem, ".theme.json"));
        (2..).map(|n| format!("{stem}-{n}{ext}")).find(|p| fits(p)).expect("a name is free")
    }

    /// The theme the deck names, a path in the bundle (`(inline)` for one set in the deck),
    /// and the theme files the bundle holds (PLAN 2.39): what the editor offers beside the
    /// themes that ship.
    pub fn themes(&self) -> (Option<String>, Vec<String>) {
        let current = match &self.deck.theme {
            Some(serde_json::Value::String(path)) => Some(path.clone()),
            Some(_) => Some("(inline)".to_string()),
            None => None,
        };
        let files = (self.files.keys())
            .filter(|p| p.ends_with(".theme.json") || current.as_deref() == Some(p.as_str()))
            .cloned()
            .collect();
        (current, files)
    }

    /// The theme frames are drawn in, as `{ theme, text }` (PLAN 2.61): the theme file the deck
    /// names, by its path, or `(inline)` for one written in the deck, and its JSON as text; none
    /// where the deck names no theme.
    #[cfg(feature = "editor")]
    pub fn theme_text(&self) -> Option<serde_json::Value> {
        let (current, _) = self.themes();
        Some(serde_json::json!({ "theme": current?, "text": self.theme_json }))
    }

    /// What ⌘B gives the characters `from` to `to` (Unicode scalar values) of `node`'s text
    /// in `state` at rest, in the format shown (PLAN 2.38): `style_text`'s `look`, from the
    /// weight the engine sets each of them in.
    pub fn bolding(&mut self, state: &str, node: &str, from: usize, to: usize) -> Result<serde_json::Value, Error> {
        let carets =
            self.carets(state, node)?.ok_or_else(|| Error::Ops(format!("`{node}` is no text in `{state}`")))?;
        let byte = |chars: usize| carets.text.char_indices().nth(chars).map_or(carets.text.len(), |(i, _)| i);
        Ok(carets.bolding(byte(from), byte(to)))
    }

    /// What ⌘I gives the characters `from` to `to` (Unicode scalar values) of `node`'s text
    /// in `state` at rest, in the format shown (PLAN 2.40): `style_text`'s `look`, from
    /// whether each of them asks for italic.
    pub fn italicizing(&mut self, state: &str, node: &str, from: usize, to: usize) -> Result<serde_json::Value, Error> {
        let carets =
            self.carets(state, node)?.ok_or_else(|| Error::Ops(format!("`{node}` is no text in `{state}`")))?;
        let byte = |chars: usize| carets.text.char_indices().nth(chars).map_or(carets.text.len(), |(i, _)| i);
        Ok(carets.italicizing(byte(from), byte(to)))
    }

    /// The words an editor shows for `state` (PLAN 2.99): each object it shows named by what it
    /// shows and by its kind, each of the theme's names said, and how a motion and a shape are
    /// said.
    pub fn words(&self, state: &str) -> Result<scaena_core::words::Lexicon, Error> {
        scaena_core::words::lexicon(&self.deck, &self.theme, state).map_err(Error::Ops)
    }

    /// What an inspector offers for `state` itself (PLAN 2.36): its layout, each key of its
    /// transition, its hold, and its notes, each with its value and where it lives, which is
    /// where a `set_state` patch writes; worded as an editor shows them (PLAN 2.99), the state by
    /// its slide's number.
    pub fn state_choices(&self, state: &str) -> Result<scaena_core::choices::StateChoices, Error> {
        let mut c = scaena_core::choices::state_choices(&self.deck, &self.theme, state).map_err(Error::Ops)?;
        scaena_core::words::state_choices(&mut c, &self.deck, &self.theme);
        Ok(c)
    }

    /// `state`'s layers (PLAN 2.50): its nodes nested as their containers and groups hold them,
    /// topmost first, with those that leave in it and those another state of its slide shows,
    /// hidden, as `scaena inspect --layers` says them.
    pub fn layers(&self, state: &str) -> Result<Vec<scaena_core::layers::Layer>, Error> {
        let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let at = (snapshots.iter().position(|s| s.state_id == state))
            .ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        Ok(scaena_core::layers::layers(&self.deck, &snapshots, at))
    }

    /// What may be inserted in the deck (PLAN 2.34): a text in each of the theme's roles, each
    /// kind of shape, each image in the bundle, a chart and a table of each data source (PLAN
    /// 2.41), and each shader preset, each as `add_node` adds it, with the box it takes at first.
    /// Each box is a share of the canvas of the format shown, which [`Session::inserting`] places
    /// it on.
    pub fn inserts(&self) -> Vec<scaena_core::inserts::Insert> {
        let paths: Vec<String> = self.files.keys().cloned().collect();
        scaena_core::inserts::inserts_on(&self.deck, self.shown_canvas(), &self.theme, &paths, &*self.files)
    }

    /// The canvas of the format shown, `[width, height]` canvas units, as [`Session::canvas_size`]
    /// gives it, without the deck projected.
    fn shown_canvas(&self) -> [f64; 2] {
        let own = [self.deck.canvas.width, self.deck.canvas.height];
        self.format.as_deref().and_then(scaena_core::model::Format::parse).map_or(own, |f| f.canvas(own))
    }

    /// The patch that inserts what [`Session::inserts`] offers `n`th in `state`, the box it
    /// starts as about `at` (canvas units, in the format shown), snapped to the theme's grid
    /// as a drop snaps; or into the slot it fills (PLAN 2.34). Content that would overlap what
    /// draws there goes to the room on the grid nearest `at` (PLAN 2.79). Its id is new to the
    /// deck, made from `named`, a dropped file's name, where there is one: `Trailhead.jpg` is
    /// `trailhead`.
    #[cfg(feature = "editor")]
    pub fn inserting(
        &mut self,
        state: &str,
        n: usize,
        at: [f32; 2],
        named: Option<&str>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        self.inserting_with(state, n, at, named, None)
    }

    /// [`Session::inserting`], with `with`, properties of the node's own, set on what is
    /// offered: a pasted sheet's table its columns, each printed as it was copied (PLAN 2.96).
    #[cfg(feature = "editor")]
    pub fn inserting_with(
        &mut self,
        state: &str,
        n: usize,
        at: [f32; 2],
        named: Option<&str>,
        with: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let mut insert = self.offered(n)?;
        if let (Some(with), Some(node)) = (with, insert.node.as_object_mut()) {
            node.extend(with.clone());
        }
        self.inserting_offer(state, insert, at, named)
    }

    /// [`Session::inserting_with`], `at` where the pointer last pressed; with none pressed, aimed
    /// at the slide's words ([`Session::aim`]), else the canvas's middle (editor dogfood 5).
    #[cfg(feature = "editor")]
    pub fn inserting_aimed(
        &mut self,
        state: &str,
        n: usize,
        at: Option<[f32; 2]>,
        named: Option<&str>,
        with: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let at = match at {
            Some(at) => at,
            None => {
                let insert = self.offered(n)?;
                match self.aim(state, &insert, named)? {
                    Some(at) => at,
                    None => self.canvas_size()?.map(|v| v as f32 / 2.0),
                }
            }
        };
        self.inserting_with(state, n, at, named, with)
    }

    /// Where an insert goes on `state` with no pointer pressed (editor dogfood 5): its start box
    /// in the column the slide's words stand in, its edge on theirs, a row under the lowest of
    /// them, kept on the canvas; the point at its middle, which [`Session::inserting`] takes. The
    /// slide's words are the texts at the root it draws at rest in the theme's headline, title,
    /// lede, and body roles, so a kicker, a caption, a source, or code sets no edge. `None` on a
    /// slide with none.
    #[cfg(feature = "editor")]
    fn aim(
        &mut self,
        state: &str,
        insert: &scaena_core::inserts::Insert,
        named: Option<&str>,
    ) -> Result<Option<[f32; 2]>, Error> {
        const WORDS: [&str; 4] = ["headline", "title", "lede", "body"];
        let snaps = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let Some(snap) = snaps.iter().find(|s| s.state_id == state) else { return Ok(None) };
        let shown = self.boxes(state)?;
        let words = |id: &str| {
            let text = self.deck.nodes.get(id).is_some_and(|n| n.node_type == scaena_core::document::NodeType::Text);
            let props = snap.nodes.get(id);
            let role = props.and_then(|p| p.get("role")).and_then(serde_json::Value::as_str).unwrap_or("body");
            text && props.is_some_and(|p| p.get("code").is_none_or(serde_json::Value::is_null)) && WORDS.contains(&role)
        };
        let boxes: Vec<[f32; 4]> =
            (shown.into_iter()).filter(|b| b.parent.is_none() && words(&b.node)).map(|b| b.rect).collect();
        if boxes.is_empty() {
            return Ok(None);
        }
        let room = self.room_for(state, insert, named, None)?;
        let [_, _, w, h] = room.cell;
        let [cw, ch] = self.canvas_size()?.map(|v| v as f32);
        let gutter = room.rows.windows(2).next().map_or(0.0, |r| (r[1][0] - r[0][1]).max(0.0));
        let x = if scaena_core::direction::mirrored(&self.deck) {
            boxes.iter().map(|[x, _, w, _]| x + w).fold(f32::MIN, f32::max) - w
        } else {
            boxes.iter().map(|[x, ..]| *x).fold(f32::MAX, f32::min)
        };
        let y = boxes.iter().map(|[_, y, _, h]| y + h).fold(f32::MIN, f32::max) + gutter;
        // On the canvas, where what is under the words leaves no room: the nearest clear place
        // is found from there, as about any point.
        let (x, y) = (x.clamp(0.0, (cw - w).max(0.0)), y.clamp(0.0, (ch - h).max(0.0)));
        Ok(Some([x + w / 2.0, y + h / 2.0]))
    }

    /// The patch that inserts `icon` in `state` as [`Session::inserting`] inserts what is
    /// offered (PLAN 2.104): a path shape on the icon's view, in the theme's accent, as decoration
    /// named by the icon ([`scaena_core::inserts::icon`]), about `at`, its id made from its name.
    #[cfg(feature = "editor")]
    pub fn inserting_icon(
        &mut self,
        state: &str,
        icon: &scaena_core::inserts::Icon,
        at: [f32; 2],
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let insert = scaena_core::inserts::icon(self.shown_canvas(), &self.theme, icon);
        self.inserting_offer(state, insert, at, None)
    }

    /// [`Session::inserting`] of `insert`, whatever offered it. In each other format the deck lays
    /// out anew (ADR-0020) where it would land on what draws there (lint E101) or not fit its
    /// cells (E100), it takes a place of its own there, found as it is in the format shown, so
    /// the insert leaves no format in error. On a step a build by bullet made, it enters on the
    /// slide's first state ([`scaena_core::builds::entering`]), so it stands on every step.
    #[cfg(feature = "editor")]
    fn inserting_offer(
        &mut self,
        state: &str,
        insert: scaena_core::inserts::Insert,
        at: [f32; 2],
        named: Option<&str>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        // On a step a build by bullet made, it enters on the slide's first (lift-up 20261110).
        let entering = scaena_core::builds::entering(&self.deck, state).to_string();
        let state = entering.as_str();
        let mut added = self.inserting_here(state, &insert, at, named)?;
        let shown = self.format.clone();
        let colliding = self.colliding(&added.patch, state, &added.id)?;
        let elsewhere: Vec<String> = (self.deck.anew().into_iter())
            .filter(|f| Some(*f) != shown.as_deref() && colliding.iter().any(|c| c == f))
            .map(String::from)
            .collect();
        let mut there = |s: &mut Session| -> Result<(), Error> {
            for format in &elsewhere {
                s.set_format(Some(format))?;
                // About the same point of the canvas, as a share of it.
                let [w, h] = s.canvas_size()?.map(|v| v as f32);
                let [ow, oh] = {
                    let (deck, _) = project(&s.deck, &s.theme, shown.as_deref())?;
                    [deck.canvas.width as f32, deck.canvas.height as f32]
                };
                let point = [at[0] / ow * w, at[1] / oh * h];
                // As large there, in canvas units, as here, so a picture keeps its proportions:
                // shares of that canvas, as much smaller as it takes to fit.
                let mut insert = insert.clone();
                if let scaena_core::inserts::Start::Box { w: bw, h: bh } = &mut insert.start {
                    let [sw, sh] = [*bw * ow / w, *bh * oh / h];
                    let fit = 1f32.min(1.0 / sw).min(1.0 / sh);
                    (*bw, *bh) = (sw * fit, sh * fit);
                }
                let placed = s.inserting_here(state, &insert, point, named)?.patch.into_iter();
                // A place there that is the one it has here, a slot that goes where the formats
                // put it, is none of its own.
                let here = |op: &serde_json::Value| {
                    added.patch.iter().any(|o| o["op"] == "place" && o["node"] == op["node"] && o["at"] == op["at"])
                };
                let mut places: Vec<serde_json::Value> =
                    placed.filter(|op| op["op"] == "place" && op["node"] == added.id.as_str() && !here(op)).collect();
                for op in &mut places {
                    op["format"] = serde_json::json!(format);
                    op["anew"] = serde_json::json!(true);
                }
                let after = added.patch.iter().rposition(|op| op["op"] == "place").map_or(added.patch.len(), |i| i + 1);
                added.patch.splice(after..after, places);
            }
            Ok(())
        };
        let done = there(self);
        self.set_format(shown.as_deref())?;
        done.map(|()| added)
    }

    /// [`Session::inserting_offer`] in the format shown alone.
    #[cfg(feature = "editor")]
    fn inserting_here(
        &mut self,
        state: &str,
        insert: &scaena_core::inserts::Insert,
        at: [f32; 2],
        named: Option<&str>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let room = self.room_for(state, insert, named, None)?;
        // What lint E101 would judge it against in each step of the slide it stays on: a
        // decoration lies anywhere. Of that, what is placed in `state` other than in a slot of
        // the layout, and what sets words.
        let snaps = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let mut crowd = scaena_ops::inspect::Crowd::default();
        for step in scaena_ops::inspect::staying(&self.deck, state) {
            let shown = snaps.iter().find(|s| s.state_id == step).into_iter().flat_map(|s| &s.nodes);
            let (mut decorations, mut slotted, mut texts) = (Vec::new(), Vec::new(), Vec::new());
            for (id, props) in shown {
                if props.get("semantic").and_then(serde_json::Value::as_str) == Some("decoration") {
                    decorations.push(id.clone());
                }
                let at = props.get("at").filter(|a| a.get("parent").is_none());
                if at.and_then(|a| a.get("in")).is_some() {
                    slotted.push(id.clone());
                }
                let text = self.deck.nodes.get(id).map(|n| n.node_type);
                if text == Some(scaena_core::document::NodeType::Text) {
                    texts.push(id.clone());
                }
            }
            let scene = self.at_rest(&step)?;
            crowd.all.extend(scene.crowded(|id| decorations.iter().any(|d| d == id)));
            let unworded = |id: &str| !texts.iter().any(|t| t == id) || decorations.iter().any(|d| d == id);
            crowd.words.extend(scene.crowded(unworded));
            if step == state {
                crowd.loose = scene.crowded(|id| decorations.iter().chain(&slotted).any(|d| d == id));
            }
        }
        let added = scaena_ops::inspect::inserting(&self.deck, &self.theme, &room, insert, state, at, &crowd)
            .map_err(|e| Error::Deck(e.to_string()))?;
        // A table is as wide as its columns: where the cell offered is too narrow for them in a
        // format the deck lists, it takes the grid's width (PLAN 2.96).
        if insert.node["type"] != "table" || self.lays_out_with(&added.patch, state)? {
            return Ok(added);
        }
        let room = self.room_for(state, insert, named, Some(1.0))?;
        scaena_ops::inspect::inserting(&self.deck, &self.theme, &room, insert, state, at, &crowd)
            .map_err(|e| Error::Deck(e.to_string()))
    }

    /// The patch that draws what [`Session::inserts`] offers `n`th in `state`, in the box a drag
    /// from one point to another covers (canvas units, in the format shown): each edge snapped
    /// to the theme's grid as a resize snaps, or, `free`, where it was drawn (PLAN 2.48). A line
    /// or an arrow runs the way the drag went. Its id is new to the deck.
    #[cfg(feature = "editor")]
    pub fn drawing(
        &mut self,
        state: &str,
        n: usize,
        drag: [[f32; 2]; 2],
        free: bool,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let (insert, room) = self.room(state, n, None)?;
        scaena_ops::inspect::drawing(&self.deck, &self.theme, &room, &insert, state, drag, free)
            .map_err(|e| Error::Deck(e.to_string()))
    }

    /// What is offered `n`th, and where it may go in `state` under an id new to the deck, the
    /// box it starts as its cell: the id made from `named`, a file's name less its extension,
    /// where there is one, else the one offered.
    #[cfg(feature = "editor")]
    fn room(
        &mut self,
        state: &str,
        n: usize,
        named: Option<&str>,
    ) -> Result<(scaena_core::inserts::Insert, scaena_engine::geometry::Targets), Error> {
        self.room_at(state, n, named, None)
    }

    /// [`Session::room`], its cell `wide`, a share of the canvas's width, where given.
    #[cfg(feature = "editor")]
    fn room_at(
        &mut self,
        state: &str,
        n: usize,
        named: Option<&str>,
        wide: Option<f32>,
    ) -> Result<(scaena_core::inserts::Insert, scaena_engine::geometry::Targets), Error> {
        let insert = self.offered(n)?;
        let room = self.room_for(state, &insert, named, wide)?;
        Ok((insert, room))
    }

    /// What [`Session::inserts`] offers `n`th.
    #[cfg(feature = "editor")]
    fn offered(&self, n: usize) -> Result<scaena_core::inserts::Insert, Error> {
        self.inserts().into_iter().nth(n).ok_or_else(|| Error::Ops(format!("nothing is offered at {n}")))
    }

    /// Where `insert` may go in `state` under an id new to the deck, as [`Session::room_at`] says.
    #[cfg(feature = "editor")]
    fn room_for(
        &mut self,
        state: &str,
        insert: &scaena_core::inserts::Insert,
        named: Option<&str>,
        wide: Option<f32>,
    ) -> Result<scaena_engine::geometry::Targets, Error> {
        use scaena_core::inserts::{Start, fresh, slug};
        let kind = insert.node["type"].as_str().unwrap_or("node");
        let stem = named.map(|name| std::path::Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name));
        let id = fresh(&self.deck, &stem.map_or_else(|| insert.id.clone(), |stem| slug(stem, kind)));
        let share = match insert.start {
            Start::Box { w, h } => [wide.unwrap_or(w), h],
            Start::Slot(_) => [1.0, 1.0],
        };
        self.duration(state)?;
        let engine = self.engine.as_mut().expect("built for the span");
        let format = self.format.as_deref();
        let req =
            FrameRequest { deck: &self.deck, theme: &self.theme, data: &self.data, state, t_ms: f64::INFINITY, format };
        Ok(engine.room(&req, &id, share)?)
    }

    /// The patch that copies `node`, as `state` shows it, with what it holds there, beside it
    /// under an id new to the deck, clear of the rest where there is room (PLAN 2.34): in the
    /// format shown, and in each other the node lays out in, its own canvas and each format
    /// where it has a layout of its own (ADR-0020), so the copy stands on it in none. A shape's
    /// words are copied with their shape, which holds one text (PLAN 2.108).
    #[cfg(feature = "editor")]
    pub fn duplicating(&mut self, state: &str, node: &str) -> Result<scaena_ops::inspect::Added, Error> {
        let deck = &self.deck;
        let shape = deck.nodes.get(node).and_then(|n| scaena_core::tracking::words_of(deck, n));
        let node = shape.unwrap_or(node).to_string();
        let node = node.as_str();
        let mut added = self.duplicating_here(state, node)?;
        let shown = self.format.clone();
        let anew: Vec<Option<String>> = (self.deck.nodes.get(node))
            .and_then(|n| n.props.get("formats"))
            .and_then(serde_json::Value::as_object)
            .into_iter()
            .flat_map(|f| f.keys())
            .filter(|f| self.deck.anew().contains(&f.as_str()) && Some(*f) != shown.as_ref())
            .map(|f| Some(f.clone()))
            .collect();
        let elsewhere = shown.is_some().then_some(None).into_iter().chain(anew);
        let there = || -> Result<(), Error> {
            for format in elsewhere {
                self.set_format(format.as_deref())?;
                let placed = self.duplicating_here(state, node)?.patch.into_iter();
                added.patch.extend(placed.filter(|op| op["op"] == "place" && op["node"] == added.id.as_str()));
            }
            Ok(())
        };
        let done = there();
        self.set_format(shown.as_deref())?;
        done.map(|()| added)
    }

    /// The patch that copies each of `nodes`, as `state` shows them, beside it, as
    /// [`Session::duplicating`] copies one (PLAN 2.42): one patch, the copies' ids those of the
    /// nodes copied, in order, then those of the connectors among them that join two of them,
    /// copied to join their copies (PLAN 2.109). A connector without both its ends goes where they
    /// go, and is not copied; one alone is refused.
    #[cfg(feature = "editor")]
    pub fn duplicating_all(&mut self, state: &str, nodes: &[&str]) -> Result<scaena_ops::inspect::Duplicated, Error> {
        let joins = |n: &str| self.deck.nodes.get(n).and_then(scaena_core::tracking::connects_of).is_some();
        let placed: Vec<String> = nodes.iter().filter(|n| !joins(n)).map(|n| n.to_string()).collect();
        if placed.is_empty() {
            return Err(Error::Ops(
                "a connector follows what it joins, and a copy would lie on it: duplicate what it joins".into(),
            ));
        }
        let (mut ids, mut patch, mut copies) = (Vec::new(), Vec::new(), indexmap::IndexMap::new());
        for node in &placed {
            let added = self.duplicating(state, node)?;
            copies.extend(added.copies);
            ids.push(added.id);
            patch.extend(added.patch);
        }
        let taken: Vec<String> = copies.values().cloned().collect();
        if (1..taken.len()).any(|i| taken[..i].contains(&taken[i])) {
            return Err(Error::Ops("two of the copies would have one name".into()));
        }
        let joined = scaena_ops::inspect::rejoining(&self.deck, state, nodes, &copies, &taken)
            .map_err(|e| Error::Ops(e.to_string()))?;
        for (id, add) in joined {
            ids.push(id);
            patch.push(add);
        }
        Ok(scaena_ops::inspect::Duplicated { ids, patch })
    }

    /// The words of `shape` to type in in `state` (PLAN 2.108): the text it holds, or the patch
    /// that gives it one, empty, which goes where the shape goes, or that brings back its words
    /// where the state does not show them.
    #[cfg(feature = "editor")]
    pub fn wording(&self, state: &str, shape: &str) -> Result<scaena_ops::inspect::Worded, Error> {
        scaena_ops::inspect::wording(&self.deck, &self.theme, shape, state).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that joins `from` to `to` in `state` with a line, or an arrow that points at `to`
    /// (PLAN 2.109): a connector that runs between them as each state lays them out and goes where
    /// they go, kept to the state's slide.
    #[cfg(feature = "editor")]
    pub fn connecting(
        &self,
        state: &str,
        from: &str,
        to: &str,
        arrow: bool,
    ) -> Result<scaena_ops::inspect::Connected, Error> {
        scaena_ops::inspect::connecting(&self.deck, state, from, to, arrow).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that draws text `node`'s lines in `state` as a diagram of `kind` in the text's
    /// place (PLAN 2.110): a container of boxes, each with its words, joined by connectors, kept
    /// to the state's slide, and the text deleted from the state on. The state is laid out on the
    /// deck's own canvas and in each format it lays out anew, so the diagram runs as its place
    /// does in each (ADR-0020). On the deck's own canvas, a place too short for its boxes' words
    /// takes more of the theme grid's rows. Refused for a text locked, or held by what is (PLAN 2.95).
    #[cfg(feature = "editor")]
    pub fn diagramming(
        &mut self,
        state: &str,
        node: &str,
        kind: scaena_ops::diagrams::Diagram,
    ) -> Result<scaena_ops::diagrams::Diagrammed, Error> {
        let shown = self.format.clone();
        // The rows its place may grow on: the theme grid's, on the deck's own canvas, where the
        // text is placed by them, while the deck's own canvas is shown.
        let rows = match shown {
            None => self.targets(state, node)?.rows.clone(),
            Some(_) => Vec::new(),
        };
        let formats: Vec<Option<String>> =
            std::iter::once(None).chain(self.deck.anew().into_iter().map(|f| Some(f.to_string()))).collect();
        let mut laid = Vec::with_capacity(formats.len());
        let mut each = || -> Result<(), Error> {
            for format in &formats {
                self.set_format(format.as_deref())?;
                laid.push((format.clone(), self.boxes(state)?));
            }
            Ok(())
        };
        let done = each();
        self.set_format(shown.as_deref())?;
        done?;
        let laid: Vec<scaena_ops::diagrams::Laid> = (laid.iter())
            .map(|(format, boxes)| scaena_ops::diagrams::Laid { format: format.as_deref(), boxes })
            .collect();
        let files = editor::Handed(&self.files);
        scaena_ops::diagrams::diagramming(&self.deck, &self.theme, &files, state, node, kind, &laid, &rows)
            .map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that draws a stroke of the pen in `state` (PLAN 2.114), `points` in canvas units
    /// as the pointer gave them: one more stroke of the drawing `onto` where it is one this state
    /// shows ([`Session::drawing_of`]), else a new drawing where the stroke was drawn, kept to the
    /// state's slide. In a format the deck lays out anew (ADR-0020), a new drawing is placed anew
    /// there, and on the deck's own canvas at the same share of it; and a stroke that grows a
    /// drawing's view grows its box in each other way the deck lays it out alike, so what it drew
    /// stays where it was in every format.
    #[cfg(feature = "editor")]
    pub fn inking(
        &mut self,
        state: &str,
        points: &[[f32; 2]],
        onto: Option<&str>,
    ) -> Result<scaena_ops::inspect::Added, Error> {
        let joined = match onto {
            Some(id) => self.drawing_of(state, id)?,
            None => None,
        };
        let room = match &joined {
            Some(drawing) => self.targets(state, &drawing.id)?.clone(),
            None => self.room_for(state, &scaena_ops::ink::insert(&self.theme), None, None)?,
        };
        let mut added = scaena_ops::ink::inking(&self.deck, &self.theme, &room, state, points, joined.as_ref())
            .map_err(|e| Error::Ops(e.to_string()))?;
        let shown = self.format.clone().filter(|f| self.deck.anew().contains(&f.as_str()));
        let own = |op: &serde_json::Value, id: &str| op["op"] == "place" && op["node"] == id;
        match &joined {
            None => {
                let Some(format) = shown else { return Ok(added) };
                // Its box on the deck's own canvas: the same share of it as of the format's.
                let [w, h] = self.canvas_size()?.map(|v| v as f32);
                let [cw, ch] = [self.deck.canvas.width as f32, self.deck.canvas.height as f32];
                let mut patch = Vec::with_capacity(added.patch.len() + 1);
                for mut op in std::mem::take(&mut added.patch) {
                    let rect = serde_json::from_value::<[f32; 4]>(op["at"]["rect"].clone()).ok();
                    if let (true, Some([x, y, rw, rh])) = (own(&op, &added.id), rect) {
                        let mut there = op.clone();
                        there["format"] = serde_json::json!(format);
                        there["anew"] = serde_json::json!(true);
                        let mapped =
                            [x * cw / w, y * ch / h, rw * cw / w, rh * ch / h].map(|v| (v * 100.0).round() / 100.0);
                        op["at"]["rect"] = serde_json::json!(mapped);
                        patch.push(op);
                        patch.push(there);
                    } else {
                        patch.push(op);
                    }
                }
                added.patch = patch;
            }
            Some(drawing) => {
                // Where the stroke's `place` wrote: the drawing's own layout in the format shown,
                // or its own placement. Each other it has, it grows alike.
                let laid = |f: &str| self.deck.nodes[&drawing.id].props.get("formats").and_then(|l| l.get(f)).is_some();
                let written = shown.filter(|f| laid(f));
                let to = (added.patch.iter())
                    .find(|op| op["op"] == "replace" && op["path"].as_str().is_some_and(|p| p.ends_with("/view")))
                    .and_then(|op| serde_json::from_value::<[f32; 4]>(op["value"].clone()).ok());
                let others: Vec<Option<String>> = std::iter::once(None)
                    .chain(self.deck.anew().into_iter().filter(|f| laid(f)).map(|f| Some(f.to_string())))
                    .filter(|f| *f != written)
                    .collect();
                let (Some(to), false) = (to, others.is_empty()) else { return Ok(added) };
                let before = self.format.clone();
                let mut grown = Vec::new();
                let mut each = || -> Result<(), Error> {
                    for format in &others {
                        self.set_format(format.as_deref())?;
                        let boxes = self.boxes(state)?;
                        let Some(rect) = boxes.iter().find(|b| b.node == drawing.id).map(|b| b.rect) else { continue };
                        let rect = scaena_ops::ink::regrown(drawing.view, rect, to);
                        grown.push(serde_json::json!({ "op": "place", "node": drawing.id, "at": { "rect": rect },
                            "state": state, "format": format }));
                    }
                    Ok(())
                };
                let done = each();
                self.set_format(before.as_deref())?;
                done?;
                added.patch.extend(grown.into_iter().map(|mut op| {
                    if op["format"].is_null() {
                        op.as_object_mut().map(|o| o.remove("format"));
                    }
                    op
                }));
            }
        }
        Ok(added)
    }

    /// `id` as a drawing a stroke of the pen joins in `state` (PLAN 2.114): a path shape on a view
    /// of its own, whose `path` and `view` no state changes, which `state` shows unturned and
    /// placed where it draws, by a `rect`. `None` for anything else: a stroke starts a drawing of
    /// its own instead.
    #[cfg(feature = "editor")]
    fn drawing_of(&mut self, state: &str, id: &str) -> Result<Option<scaena_ops::ink::Drawing>, Error> {
        use serde_json::Value;
        let Some(node) = self.deck.nodes.get(id) else { return Ok(None) };
        if node.node_type != scaena_core::document::NodeType::Shape || node.props.contains_key("connect") {
            return Ok(None);
        }
        let view = node.props.get("view").and_then(|v| serde_json::from_value::<[f32; 4]>(v.clone()).ok());
        let sized = |v: &[f32; 4]| v.iter().all(|n| n.is_finite()) && v[2] > 0.0 && v[3] > 0.0;
        let (Some(path), Some(view)) = (node.props.get("path").and_then(Value::as_str), view.filter(sized)) else {
            return Ok(None);
        };
        let path = path.to_string();
        let snaps = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let Some(shown) = snaps.iter().find(|s| s.state_id == state).and_then(|s| s.nodes.get(id)) else {
            return Ok(None);
        };
        let own = ["path", "view"].iter().all(|key| shown.get(*key) == self.deck.nodes[id].props.get(*key));
        let width = scaena_ops::ink::width_of(&self.theme, shown.get("stroke"));
        if !own {
            return Ok(None);
        }
        let boxes = self.boxes(state)?;
        // A locked drawing, or one held by what is, takes no stroke: the canvas changes nothing of
        // it (PLAN 2.95).
        if self.lock_on(&boxes, id).is_some() {
            return Ok(None);
        }
        let Some(rect) = boxes.iter().find(|b| b.node == id && b.transform.is_none()).map(|b| b.rect) else {
            return Ok(None);
        };
        let free = self.targets(state, id)?.snap(scaena_engine::geometry::Snap::Free, rect).is_some();
        Ok(free.then(|| scaena_ops::ink::Drawing { id: id.to_string(), path, view, rect, width }))
    }

    /// [`Session::duplicating`] in the format shown alone.
    #[cfg(feature = "editor")]
    fn duplicating_here(&mut self, state: &str, node: &str) -> Result<scaena_ops::inspect::Added, Error> {
        let mut found = self.targets(state, node)?.clone();
        found.node = scaena_core::inserts::fresh(&self.deck, node);
        let boxes = self.boxes(state)?;
        scaena_ops::inspect::duplicating(&self.deck, &found, node, state, &boxes)
            .map_err(|e| Error::Deck(e.to_string()))
    }

    /// The patch that puts `nodes`, children of one container as `state` shows them, in a new
    /// group where they stand (PLAN 2.43): a `group` op, the group under the first id free from
    /// `group`. The patch says why where the deck refuses it.
    #[cfg(feature = "editor")]
    pub fn grouping(&self, state: &str, nodes: &[String]) -> Grouping {
        let id = scaena_core::inserts::fresh(&self.deck, "group");
        let patch = vec![serde_json::json!({ "op": "group", "id": id, "nodes": nodes, "state": state })];
        Grouping { id, patch }
    }

    /// The patch that deletes `nodes` from `state`, with what they hold there (PLAN 2.34, 2.42):
    /// each leaves there and in the states after it, and one no state shows then goes from the
    /// deck; or, `everywhere`, each goes from the deck. One patch for all of them, a connector
    /// going with an end that goes (PLAN 2.109).
    #[cfg(feature = "editor")]
    pub fn deleting(&self, state: &str, nodes: &[&str], everywhere: bool) -> Result<Vec<serde_json::Value>, Error> {
        scaena_ops::inspect::deleting(&self.deck, &editor::Handed(&self.files), nodes, state, everywhere)
            .map_err(|e| Error::Ops(e.to_string()))
    }

    /// What a copy of `nodes`, as `state` shows them, holds (PLAN 2.37, 2.42): each and what
    /// it holds there, their overrides, the data sources they read, and the files those and
    /// their images read, with each one's box as a share of the canvas in the format shown.
    #[cfg(feature = "editor")]
    pub fn copying(&mut self, state: &str, nodes: &[&str]) -> Result<scaena_ops::clipboard::Clip, Error> {
        let boxes = self.boxes(state)?;
        let rect = |node: &str| boxes.iter().find(|b| b.node == node).map(|b| b.rect);
        let copied = nodes
            .iter()
            .map(|&node| {
                Ok((node, rect(node).ok_or_else(|| Error::Ops(format!("`{node}` stands nowhere in `{state}`")))?))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        // Each connector's line, as fractions of its box (PLAN 2.109).
        let scene = self.at_rest(state)?;
        let lines: std::collections::HashMap<&str, Vec<[f32; 2]>> = (boxes.iter())
            .filter_map(|b| {
                let [x, y, w, h] = b.rect;
                let line = scene.route(&b.node)?.into_iter().map(|p| [(p[0] - x) / w, (p[1] - y) / h]).collect();
                Some((b.node.as_str(), line))
            })
            .collect();
        let line = |node: &str| lines.get(node).cloned();
        let [w, h] = self.canvas_size()?;
        let files = Arc::clone(&self.files);
        let read = |p: &str| files.get(p).cloned();
        scaena_ops::clipboard::copying(&self.deck, &self.theme, state, &copied, [w as f32, h as f32], &read, &line)
            .map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that pastes `clip` in `state` (PLAN 2.37): each node it holds under an id
    /// new to the deck, the copy of the node copied placed about `at` (canvas units, in the
    /// format shown) as Insert places a node, its box the clip's share of the canvas. The
    /// files it carries that the bundle lacks are handed over here; what the theme lacks is
    /// taken out of the copies and said in its findings.
    #[cfg(feature = "editor")]
    pub fn pasting(
        &mut self,
        clip: &scaena_ops::clipboard::Clip,
        state: &str,
        at: [f32; 2],
    ) -> Result<scaena_ops::clipboard::Pasted, Error> {
        // As Insert's, on a build's step it enters on the slide's first (lift-up 20261110).
        let entering = scaena_core::builds::entering(&self.deck, state).to_string();
        let state = entering.as_str();
        let id = scaena_core::inserts::fresh(&self.deck, &clip.node);
        self.duration(state)?;
        let engine = self.engine.as_mut().expect("built for the span");
        let format = self.format.as_deref();
        let req =
            FrameRequest { deck: &self.deck, theme: &self.theme, data: &self.data, state, t_ms: f64::INFINITY, format };
        let room = engine.room(&req, &id, [clip.share[2], clip.share[3]])?;
        let files = Arc::clone(&self.files);
        let read = |p: &str| files.get(p).cloned();
        let pasted = scaena_ops::clipboard::pasting(
            &self.deck,
            &self.theme,
            &editor::Handed(&files),
            &read,
            &room,
            clip,
            state,
            at,
        )
        .map_err(|e| Error::Ops(e.to_string()))?;
        for (path, bytes) in pasted.files.iter().zip(&pasted.bytes) {
            self.add_file(path, bytes.clone());
        }
        Ok(pasted)
    }

    /// The patch that adds a state after `state`, the state shown (PLAN 2.35): a step of its
    /// slide, tracking from it, or a slide of its own, empty, after the slide's last step.
    #[cfg(feature = "editor")]
    pub fn adding_state(
        &self,
        state: &str,
        what: scaena_ops::states::Adding,
    ) -> Result<scaena_ops::states::AddedState, Error> {
        scaena_ops::states::adding(&self.deck, state, what).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that folds `state`'s slide into the slide before it (editor dogfood 6), as the
    /// Story's rows and the slides' menus offer it: its words joined to that slide's place for
    /// words, its notes after that slide's, its beat's claim in the previous beat's notes, and its
    /// states taken out, one step to undo, its words in that slide's notes where, laid out, they would
    /// run past their place; or why it cannot be, in a person's words (`scaena_ops::states::folding`).
    #[cfg(feature = "editor")]
    /// With `into`, a state of an earlier slide, it folds into that slide in place of the one
    /// before it, as a Story row offers where a slide says again what an earlier one said.
    pub fn folding(&self, state: &str, into: Option<&str>) -> Result<scaena_ops::states::Folded, Error> {
        scaena_ops::states::folding(&self.bundle(), state, into).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The slots of `state`'s layout, in the format shown, that wait for what their prompts say
    /// goes there, nothing placed in them (PLAN 3.30): what an editor outlines with its words.
    /// One with something drawn over its middle, where its words go, in front of the background
    /// and no decoration, waits unseen under it, so that its words are not drawn over it.
    #[cfg(feature = "editor")]
    pub fn waiting(&mut self, state: &str) -> Result<Vec<scaena_ops::states::Waiting>, Error> {
        let waits = scaena_ops::states::waiting(&self.deck, &self.theme, state, self.format.as_deref())
            .map_err(|e| Error::Ops(e.to_string()))?;
        if waits.is_empty() {
            return Ok(waits);
        }
        let snaps = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let shown = snaps.into_iter().find(|s| s.state_id == state).map(|s| s.nodes).unwrap_or_default();
        let stands = |id: &str| {
            shown.get(id).is_some_and(|props| {
                props.get("z").and_then(serde_json::Value::as_f64).unwrap_or(0.0) >= 0.0
                    && props.get("semantic").and_then(serde_json::Value::as_str) != Some("decoration")
            })
        };
        let scene = self.at_rest(state)?;
        let covered =
            |[x, y, w, h]: [f32; 4]| scene.hit([x + w / 2.0, y + h / 2.0]).iter().any(|hit| stands(&hit.node));
        Ok(waits.into_iter().filter(|w| !covered(w.rect)).collect())
    }

    /// The patch that starts a slide in `layout`, one of the theme's, after the slide of `state`,
    /// the state shown, or a blank one with none (PLAN 3.30): a text in each slot that says what
    /// goes in it, in the slot's role, its words to type over.
    #[cfg(feature = "editor")]
    pub fn starting(&self, state: &str, layout: Option<&str>) -> Result<scaena_ops::states::AddedState, Error> {
        scaena_ops::states::starting(&self.deck, &self.theme, state, layout).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that makes a new deck's title slide after the slide of `state` (PLAN 3.30), its
    /// places for a picture given the theme's example, as the New dialog draws the theme.
    #[cfg(feature = "editor")]
    pub fn titling(&self, state: &str) -> Result<scaena_ops::states::AddedState, Error> {
        scaena_ops::states::titled(&self.deck, &self.theme, state).map_err(|e| Error::Ops(e.to_string()))
    }

    /// Whether `node`, as `state` shows it, still reads as its slot's prompt (PLAN 3.30): what an
    /// editor selects whole as typing begins in it, so typing replaces it.
    #[cfg(feature = "editor")]
    pub fn prompted(&self, state: &str, node: &str) -> Result<bool, Error> {
        scaena_ops::states::prompted(&self.deck, &self.theme, state, node).map_err(|e| Error::Ops(e.to_string()))
    }

    /// The patch that fills `slot` of `state`'s layout, a slot that waits for words, as a new
    /// slide in the layout fills it (PLAN 3.30): what a press on an empty slot's words puts there.
    #[cfg(feature = "editor")]
    pub fn filling(&self, state: &str, slot: &str) -> Result<scaena_ops::states::Filled, Error> {
        scaena_ops::states::filling(&self.deck, &self.theme, state, slot).map_err(|e| Error::Ops(e.to_string()))
    }

    /// Text typed on the canvas (ADR-0013, PLAN 2.32): `ops` (a `replace_text`, or the
    /// `style_text` that gives characters selected there a look, PLAN 2.38) made by `user`
    /// at `at` (seconds since the epoch), validated and refused as a patch is but not
    /// linted: the page lints the state it shows after, as it does after a keystroke in the
    /// source. A bundle's history records a run of typing as one change, `type`, and a look
    /// given as a change of its own. Whether it changed the deck.
    #[cfg(feature = "editor")]
    pub fn typed(&mut self, ops: &serde_json::Value, at: Option<i64>) -> Result<bool, Error> {
        let typing = ops.as_array().is_some_and(|ops| ops.iter().all(|op| op["op"] == "replace_text"));
        // A text typed past the foot of its cells grows to hold its lines, in the same change.
        let grown = if typing { self.growing(ops)? } else { None };
        let ops = grown.as_ref().unwrap_or(ops);
        // Code pasted over the whole of a Plain Text code text takes the language it reads as, in
        // the same run of typing (PLAN 2.133): `typing` is decided before the `choose` goes on.
        let named = if typing { self.naming(ops)? } else { None };
        let ops = named.as_ref().unwrap_or(ops);
        let what = typing.then_some(store::TYPED);
        let (patched, write) = scaena_ops::patch::typing(&self.bundle(), ops, what, self.validated.clone())?;
        if patched.refused {
            let why = patched.added.iter().find(|f| f.severity == scaena_core::lint::Severity::Error);
            return Err(Error::Ops(format!("the deck refuses it: {}", why.map_or("", |f| f.message.as_str()))));
        }
        // The figures typed over that quote their data no more, in the nodes typed in.
        let nodes: Vec<&str> = (ops.as_array().into_iter().flatten()).filter_map(|op| op["node"].as_str()).collect();
        let before = if typing { quotes_in(&self.deck, &nodes) } else { Vec::new() };
        let after = match (&write, before.is_empty()) {
            (Some(w), false) => quotes_in(&w.deck, &nodes),
            _ => Vec::new(),
        };
        let mut kept = after;
        self.unquoted = before
            .into_iter()
            .filter(|(node, quote, _)| match kept.iter().position(|(n, q, _)| n == node && q == quote) {
                Some(k) => {
                    kept.remove(k);
                    false
                }
                None => true,
            })
            .map(|(node, quote, figure)| Unquoted {
                node,
                figure,
                data: quote["data"].as_str().unwrap_or_default().trim_start_matches('@').to_string(),
                column: quote["column"].as_str().unwrap_or_default().to_string(),
            })
            .collect();
        self.write(write, assistant::Caller { author: "user", at })
    }

    /// The figures the last text typed on the canvas made words, each quoting its data no more
    /// (dogfood-5 item 13): words typed over a figure that no longer say it. A figure the words
    /// still say keeps its quote, and is not among them.
    #[cfg(feature = "editor")]
    pub fn unquoted(&self) -> &[Unquoted] {
        &self.unquoted
    }

    /// `ops`, a run of typing, with the `choose` of `code/language` that gives each code text in
    /// `plain` its words were all replaced in the language they read as (`code::detect`, PLAN
    /// 2.133): a paste over a Plain Text block. `None` where none takes one.
    #[cfg(feature = "editor")]
    fn naming(&self, ops: &serde_json::Value) -> Result<Option<serde_json::Value>, Error> {
        use scaena_core::code::{Detected, detect};
        let Some(list) = ops.as_array() else { return Ok(None) };
        let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let mut named = list.clone();
        for op in list {
            let (Some(node), Some(state)) = (op["node"].as_str(), op["state"].as_str()) else { continue };
            let Some(mut shown) =
                snapshots.iter().find(|s| s.state_id == state).and_then(|s| s.nodes.get(node).cloned())
            else {
                continue;
            };
            if let Some(over) = self.deck.overrides.get(node) {
                scaena_core::tracking::merge_props(&mut shown, over);
            }
            let plain = shown.get("code").and_then(|c| c.get("language")).and_then(serde_json::Value::as_str);
            let Some(text) = shown.get("text").and_then(serde_json::Value::as_str).filter(|_| plain == Some("plain"))
            else {
                continue;
            };
            let whole = op["from"].as_u64() == Some(0) && op["to"].as_u64() == Some(text.chars().count() as u64);
            let Some(pasted) = op["text"].as_str().filter(|_| whole) else { continue };
            if let Detected::Named(language) | Detected::Likely(language) = detect(pasted, &Default::default())
                && language.name != "plain"
            {
                let value = language.name;
                named.push(serde_json::json!({ "op": "choose", "node": node, "state": state, "prop": "code/language", "value": value }));
            }
        }
        Ok((named.len() > list.len()).then_some(serde_json::Value::Array(named)))
    }

    /// `ops`, a run of typing, with the `place` that grows each text it types past the foot of
    /// its cells on the theme's grid, in the state it is typed in and the format shown: its rows
    /// down to the first that holds its lines, as a presentation app's text box grows (PLAN
    /// 2.32, `Engine::grown`), and code's `rect` down too, before it shrinks (PLAN 2.131). `None`
    /// where none grows, or the run does not make a deck.
    #[cfg(feature = "editor")]
    fn growing(&mut self, ops: &serde_json::Value) -> Result<Option<serde_json::Value>, Error> {
        let Some(list) = ops.as_array() else { return Ok(None) };
        let mut typed: Vec<(&str, &str)> = Vec::new();
        for (node, state) in list.iter().filter_map(|op| Some((op["node"].as_str()?, op["state"].as_str()?))) {
            if !typed.contains(&(node, state)) {
                typed.push((node, state));
            }
        }
        if typed.is_empty() {
            return Ok(None);
        }
        let doc = self.deck.to_value().map_err(|e| Error::Deck(e.to_string()))?;
        let made = scaena_core::patch::compile(&doc, list, &editor::Handed(&self.files))
            .ok()
            .and_then(|compiled| Deck::from_value(&compiled.doc).ok());
        let Some(made) = made else { return Ok(None) };
        self.build()?;
        let Session { theme, data, engine, format, .. } = self;
        let engine = engine.as_mut().expect("built above");
        let mut grown = list.clone();
        for (node, state) in typed {
            let req = FrameRequest { deck: &made, theme, data, state, t_ms: f64::INFINITY, format: format.as_deref() };
            let Ok(Some(target)) = engine.grown(&req, node) else { continue };
            for op in target.ops(Some(state), false) {
                grown.push(serde_json::to_value(op).map_err(|e| Error::Ops(e.to_string()))?);
            }
        }
        Ok((grown.len() > list.len()).then_some(serde_json::Value::Array(grown)))
    }

    /// The link drawn at `point` (canvas units) in `state` at rest, in the format shown (PLAN
    /// 2.70): where a click there goes. None off every link.
    pub fn link_at(
        &mut self,
        state: &str,
        point: [f32; 2],
    ) -> Result<Option<scaena_core::displaylist::LinkTarget>, Error> {
        Ok(self.frame(state, f64::INFINITY)?.link_at(point))
    }

    /// How `state` reads at rest, in the format shown, as HTML (SPEC §3.12): what the page
    /// shows a screen reader, unseen, in a live region (PLAN 2.8), and what a single-file
    /// export carries for each state it plays (PLAN 2.5).
    pub fn reading(&mut self, state: &str) -> Result<String, Error> {
        let list = self.frame(state, f64::INFINITY)?;
        let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let snap = (snapshots.iter().find(|s| s.state_id == state))
            .ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        Ok(scaena_core::reading::html(&self.deck, &*self.files, snap, &list))
    }

    /// The notes a presenter reads for `state` (SPEC §2.6): its own, else those of the nearest
    /// earlier step of its slide that has some, else those of the first beat that names it, else
    /// empty; as written, and as the blocks they read as, lines, a
    /// list, or a table (`scaena_core::notes`). What the browser's presenter view, the Mac's and
    /// the iPad's, the remote, and a rehearsal show.
    pub fn notes(&self, state: &str) -> Result<scaena_core::notes::Notes, Error> {
        scaena_core::notes::of(&self.deck, state).ok_or_else(|| EngineError::UnknownState(state.to_string()).into())
    }

    /// How `state` reads at rest, in the format shown, a part for each node read, in turn (SPEC
    /// §3.12): what a screen reader speaks for each node on the Mac's canvas (PLAN 3.17).
    pub fn reads(&mut self, state: &str) -> Result<Vec<scaena_core::reading::Part>, Error> {
        let list = self.frame(state, f64::INFINITY)?;
        let snapshots = scaena_core::resolve_states(&self.deck).map_err(|e| Error::Deck(e.to_string()))?;
        let snap = (snapshots.iter().find(|s| s.state_id == state))
            .ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        Ok(scaena_core::reading::parts(&self.deck, &*self.files, snap, &list))
    }

    /// The fonts and images the engine was built from, as painters read them.
    pub fn assets(&self) -> &Assets {
        &self.store
    }

    /// `state` at `t_ms`, painted by the CPU painter `width` pixels wide; the height keeps
    /// the canvas's aspect.
    #[cfg(feature = "cpu")]
    pub fn pixels(&mut self, state: &str, t_ms: f64, width: u32) -> Result<scaena_paint::Raster, Error> {
        use scaena_paint::Painter;
        let dl = self.frame(state, t_ms)?;
        let scale = width as f32 / dl.viewport[0];
        Ok(self.painter.paint(&dl, &self.store, scale)?)
    }

    /// `state` at rest in the format shown, as a PNG `width` pixels wide, painted by the CPU
    /// painter, the height keeping the canvas's aspect (PLAN 2.54): what
    /// `scaena export --format png --size` writes for it on the deck's canvas. Neither a drag
    /// nor a preview shown draws in it.
    #[cfg(feature = "editor")]
    pub fn png(&mut self, state: &str, width: u32) -> Result<Vec<u8>, Error> {
        use scaena_paint::Painter;
        let timeline = self.timeline()?;
        let slot = timeline.slot(state).ok_or_else(|| EngineError::UnknownState(state.to_string()))?;
        // Its shaders at the time it comes to rest, as `frame` draws them there.
        let time = (slot.start + slot.span) / 1000.0;
        let dl = self.at_rest(state)?.draw_at(time);
        let scale = width as f32 / dl.viewport[0];
        Ok(self.painter.paint(&dl, &self.store, scale)?.to_png()?)
    }

    /// Hold [`Session::pixels`]' frame until its shaders' pixels are in, and say how many
    /// shaders it draws: each one's rows are worked out in bands, here ([`Session::shade`])
    /// or on another worker from its spec ([`Session::shader_spec`], [`shader_rows`]), then
    /// [`Session::shaded`] paints the frame (PLAN 2.28). A frame held before is let go.
    #[cfg(feature = "cpu")]
    pub fn shading(&mut self, state: &str, t_ms: f64, width: u32) -> Result<usize, Error> {
        self.shading = None;
        let dl = self.viewed(state, t_ms)?;
        let scale = width as f32 / dl.viewport[0];
        let (w, h) = ((dl.viewport[0] * scale).round(), (dl.viewport[1] * scale).round());
        if !(scale.is_finite()
            && scale > 0.0
            && (1.0..=f32::from(u16::MAX)).contains(&w)
            && (1.0..=f32::from(u16::MAX)).contains(&h)
            && u64::from(w as u16) * u64::from(h as u16) <= scaena_paint::MAX_PIXELS)
        {
            return Err(PaintError::Size(w, h).into());
        }
        let mut shaders = Vec::new();
        for spec in scaena_paint::shader_specs(&dl, scale)? {
            if let Some(job) = spec.job().map_err(PaintError::from)? {
                let [_, _, bw, bh] = job.bbox();
                let pixels = u64::from(bw) * u64::from(bh);
                if pixels > scaena_paint::MAX_PIXELS {
                    return Err(PaintError::Size(bw as f32, bh as f32).into());
                }
                let bytes = usize::try_from(pixels * 4).map_err(|_| PaintError::Size(bw as f32, bh as f32))?;
                shaders.push(Shader { spec, job, pixels: vec![0; bytes] });
            }
        }
        let count = shaders.len();
        self.shading = Some(Shading { dl, scale, shaders, assets: self.store.clone() });
        Ok(count)
    }

    /// How many bytes a row of the held frame's shader `i` takes: its width, four bytes each.
    #[cfg(feature = "cpu")]
    pub fn shader_row(&mut self, i: usize) -> Result<usize, Error> {
        Ok((self.shader(i)?.job.bbox()[2] as usize * 4).max(1))
    }

    /// The held frame's shader `i`.
    #[cfg(feature = "cpu")]
    fn shader(&mut self, i: usize) -> Result<&mut Shader, Error> {
        let shading = self.shading.as_mut().ok_or_else(|| Error::Shading("no frame is held for its shaders".into()))?;
        let count = shading.shaders.len();
        let none = || Error::Shading(format!("the frame held draws {count} shaders; there is no shader {i}"));
        shading.shaders.get_mut(i).ok_or_else(none)
    }

    /// The spec shader `i` of the held frame is made from: what [`shader_rows`] takes.
    #[cfg(feature = "cpu")]
    pub fn shader_spec(&mut self, i: usize) -> Result<Vec<u8>, Error> {
        Ok(self.shader(i)?.spec.to_bytes().map_err(PaintError::from)?)
    }

    /// How shader `i`'s rows split among `workers`: each band's first row and its rows, as
    /// `Job::render_on` splits them among threads (`scaena_core::shader::bands`).
    #[cfg(feature = "cpu")]
    pub fn shader_bands(&mut self, i: usize, workers: usize) -> Result<Vec<[u32; 2]>, Error> {
        let [_, _, _, h] = self.shader(i)?.job.bbox();
        Ok(scaena_core::shader::bands(h, workers))
    }

    /// The bytes of shader `i`'s rows `first..first + rows` in the held frame, to fill.
    #[cfg(feature = "cpu")]
    pub fn shader_band(&mut self, i: usize, first: u32, rows: u32) -> Result<&mut [u8], Error> {
        let Shader { job, pixels, .. } = self.shader(i)?;
        let [_, _, w, h] = job.bbox();
        let row = w as usize * 4;
        match first.checked_add(rows).is_some_and(|end| end <= h) {
            true => Ok(&mut pixels[first as usize * row..(first + rows) as usize * row]),
            false => Err(Error::Shading(format!("shader {i} has {h} rows; {rows} from row {first} are not all in it"))),
        }
    }

    /// Work out shader `i`'s rows `first..first + rows` here, into the held frame.
    #[cfg(feature = "cpu")]
    pub fn shade(&mut self, i: usize, first: u32, rows: u32) -> Result<(), Error> {
        let job = self.shader(i)?.job.clone();
        job.render_rows(first, self.shader_band(i, first, rows)?);
        Ok(())
    }

    /// The held frame painted with its shaders' pixels, as [`Session::pixels`] paints it;
    /// the frame is let go.
    #[cfg(feature = "cpu")]
    pub fn shaded(&mut self) -> Result<scaena_paint::Raster, Error> {
        let Shading { dl, scale, shaders, assets } =
            self.shading.take().ok_or_else(|| Error::Shading("no frame is held for its shaders".into()))?;
        let pixels = shaders.into_iter().map(|shader| shader.pixels).collect();
        Ok(self.painter.paint_shaded(&dl, &assets, scale, pixels)?)
    }
}

/// Rows `first..first + rows` of the shader whose spec is `spec` ([`Session::shader_spec`]):
/// what a worker that holds no deck works out for one that does (PLAN 2.28). The same job,
/// made again from the spec's bytes, gives the same bytes.
#[cfg(feature = "cpu")]
pub fn shader_rows(spec: &[u8], first: u32, rows: u32) -> Result<Vec<u8>, Error> {
    let spec = scaena_core::shader::Spec::from_bytes(spec).map_err(PaintError::from)?;
    let job =
        spec.job().map_err(PaintError::from)?.ok_or_else(|| Error::Shading("the shader covers no pixel".into()))?;
    let [_, _, w, h] = job.bbox();
    if u64::from(w) * u64::from(h) > scaena_paint::MAX_PIXELS {
        return Err(PaintError::Size(w as f32, h as f32).into());
    }
    if first.checked_add(rows).is_none_or(|end| end > h) {
        return Err(Error::Shading(format!("the shader has {h} rows; {rows} from row {first} are not all in it")));
    }
    let bytes =
        usize::try_from(u64::from(rows) * u64::from(w) * 4).map_err(|_| PaintError::Size(w as f32, rows as f32))?;
    let mut out = vec![0; bytes];
    job.render_rows(first, &mut out);
    Ok(out)
}

/// `out` with `guides` as its `guides`, where there are any (PLAN 2.57).
#[cfg(feature = "editor")]
pub fn with_guides(mut out: serde_json::Value, guides: &[[f32; 4]]) -> serde_json::Value {
    if !guides.is_empty() {
        out["guides"] = serde_json::json!(guides);
    }
    out
}

/// A chart mark or table row as `Player.markAt` gives it (PLAN 2.64), with a chart mark's
/// annotations (PLAN 2.67).
#[cfg(feature = "editor")]
pub fn mark_json(m: scaena_engine::marks::DataMark) -> serde_json::Value {
    let mut out = serde_json::json!({
        "node": m.node, "source": m.source, "key": m.key, "rows": m.rows, "outline": m.outline, "rect": m.rect,
    });
    if let Some(map) = m.transform {
        out["transform"] = serde_json::json!(map);
    }
    if let Some(n) = m.notes {
        out["notes"] = serde_json::json!({
            "x": n.x, "value": n.value, "series": n.series, "axes": n.axes, "callout": n.callout,
            "highlight": n.highlight, "highlighted": n.highlighted,
        });
    }
    out
}

/// A chart annotation as `Player.noteAt` gives it (PLAN 2.67).
#[cfg(feature = "editor")]
pub fn note_json(n: scaena_engine::marks::NoteMark) -> serde_json::Value {
    let mut out = serde_json::json!({
        "node": n.node, "index": n.index, "kind": n.kind, "text": n.text, "outline": n.outline, "rect": n.rect,
    });
    if let Some(map) = n.transform {
        out["transform"] = serde_json::json!(map);
    }
    out
}
/// Each byte offset into `text` as UTF-16 code units, as JavaScript and Swift count a string.
fn utf16(text: &str) -> impl Fn(usize) -> usize + '_ {
    let mut at: Vec<(usize, usize)> = Vec::with_capacity(text.len() + 1);
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        at.push((byte, units));
        units += c.len_utf16();
    }
    at.push((text.len(), units));
    move |byte| at[at.partition_point(|&(b, _)| b < byte).min(at.len() - 1)].1
}

/// One kind of code token as the theme draws it (PLAN 2.144): what the Theme tab's Code shows.
#[cfg(feature = "editor")]
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CodeColor {
    /// The kind, as the theme keys its look: `keyword`.
    pub kind: String,
    /// The kind as a person calls it: Keywords.
    pub said: String,
    /// The color its tokens are drawn in, on the ground they are drawn on: `#rrggbb`.
    pub drawn: String,
    /// The color the theme names for it, a name or a literal; none where it is derived from the
    /// accent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    /// The color named is drawn a step lighter or darker, held to read on its ground.
    pub moved: bool,
}

/// A state's place in the talk ([`Session::story_place`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StoryPlace {
    /// The title of the section its beat is in, where it has one.
    pub section: Option<String>,
    /// Its beat's claim.
    pub claim: String,
    /// The seconds its beat is planned to take, where the beat says.
    pub planned: Option<f64>,
    /// The seconds planned before the state comes up, the deck paced by its beats.
    pub before: f64,
    /// The slot the deck's brief asks, where it asks minutes, as the rehearsal and the presenter's
    /// pace say it beside the beats' plan: `for a 12-minute slot` (W1's dogfood 17). The beats'
    /// plan and the brief's minutes can differ, and the talk is given the brief's.
    pub slot: Option<String>,
    /// Where every beat's time is Narrato's estimate and the brief asks minutes, the brief's
    /// minutes and the estimates' total, seconds (editor dogfood 7): `planned` and `before` are
    /// then the slot's, each beat its estimate's share of it, and the rehearsal says the estimates
    /// beside the slot. None where a person set a beat's time, or the brief asks no minutes.
    pub estimated: Option<Estimated>,
}

/// The brief's slot a deck timed by Narrato's estimates alone is paced over ([`StoryPlace`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimated {
    /// The minutes the brief asks.
    pub minutes: f64,
    /// The beats' estimates together, seconds.
    pub total: f64,
}

impl StoryPlace {
    /// As a client reads it: `{ "section"?, "claim", "planned"?, "before" }`.
    pub fn json(&self) -> serde_json::Value {
        let mut out = serde_json::json!({ "claim": self.claim, "before": self.before });
        if let Some(section) = &self.section {
            out["section"] = serde_json::json!(section);
        }
        if let Some(planned) = self.planned {
            out["planned"] = serde_json::json!(planned);
        }
        if let Some(slot) = &self.slot {
            out["slot"] = serde_json::json!(slot);
        }
        if let Some(e) = self.estimated {
            out["estimated"] = serde_json::json!({ "minutes": e.minutes, "total": e.total });
        }
        out
    }
}

/// The slot `deck`'s brief asks, where it asks minutes, as health reads them, whole
/// (`meta.narrative.brief.minutes`): `for a 12-minute slot`.
fn asked_slot(deck: &Deck) -> Option<String> {
    let minutes = deck.meta.as_ref()?.extra.get("narrative")?.pointer("/brief/minutes")?.as_f64()?;
    (minutes.is_finite() && minutes >= 1.0).then(|| format!("for a {}-minute slot", minutes.round() as u64))
}

/// The brief's minutes and the beats' estimates together, where the brief asks minutes and every
/// beat timed is timed by Narrato's estimate alone (`media.narrato.estimated`, editor dogfood 7):
/// a plan no person set, which the presenter's pace and the rehearsal measure by the slot instead.
fn estimated(deck: &Deck) -> Option<Estimated> {
    let minutes = deck.meta.as_ref()?.extra.get("narrative")?.pointer("/brief/minutes")?.as_f64()?;
    if !minutes.is_finite() || minutes < 1.0 {
        return None;
    }
    let mut total = 0.0;
    for beat in deck.spine.iter().flat_map(|s| &s.sections).flat_map(|s| &s.beats) {
        let Some(d) = beat.duration.filter(|d| *d > 0.0) else { continue };
        let guessed = beat.media.as_ref().and_then(|m| m.pointer("/narrato/estimated")).is_some();
        if !guessed {
            return None;
        }
        total += d;
    }
    (total > 0.0).then_some(Estimated { minutes: minutes.round(), total })
}

/// Each state's place in the talk, by its id: the first beat, in spine order, that names it, as a
/// chapter takes a state two beats name ([`scaena_core::spine::paced`]).
fn story_places(deck: &Deck, timeline: &Timeline) -> HashMap<String, StoryPlace> {
    let paced = scaena_core::spine::paced(deck, timeline, scaena_core::spine::Pace::Beats);
    let asked = asked_slot(deck);
    let estimated = estimated(deck);
    // Paced over the brief's slot where every beat's time is an estimate: each its share of it.
    let scale = estimated.map_or(1.0, |e| e.minutes * 60.0 / e.total);
    let mut out = HashMap::new();
    for section in deck.spine.iter().flat_map(|s| &s.sections) {
        for beat in &section.beats {
            for state in &beat.states {
                let Some(slot) = paced.slot(state) else { continue };
                out.entry(state.clone()).or_insert_with(|| StoryPlace {
                    section: section.title.clone().filter(|t| !t.trim().is_empty()),
                    claim: beat.claim.clone(),
                    planned: beat.duration.filter(|d| *d > 0.0).map(|d| d * scale),
                    before: slot.start / 1000.0 * scale,
                    slot: asked.clone(),
                    estimated,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// A state's rest key is worked out with nothing laid out at rest or drawn (#1262's follow-up),
    /// is the key its digest is kept by, and changes with the format shown.
    #[test]
    fn a_states_rest_key_lays_nothing_out_and_keys_its_digest() {
        let mut s = revenue();
        let states = s.states();
        let keys: Vec<String> = states.iter().map(|state| s.rest(state).unwrap()).collect();
        assert!(s.rest.is_none() && s.digests.is_empty(), "nothing laid out at rest, nor drawn");
        for (state, key) in states.iter().zip(&keys) {
            assert_eq!(&s.rest(state).unwrap(), key, "{state} keys alike asked again");
        }
        s.digest(&states[0]).unwrap();
        let key = u64::from_str_radix(&keys[0], 16).unwrap();
        assert!(s.digests.contains_key(&key), "its digest is kept by its rest key");
        assert_eq!(s.rest(&states[0]).unwrap(), keys[0], "drawn, it keys as before");
        if let Some(format) = s.deck.formats.first().cloned() {
            s.set_format(Some(&format)).unwrap();
            assert_ne!(s.rest(&states[0]).unwrap(), keys[0], "another format draws it otherwise");
        }
    }

    /// The files' edition counts each write and each file taken out, and nothing else (lift-up
    /// STAB-2): what a worker keeps its copy of the files in step by.
    #[test]
    fn the_files_edition_counts_writes_alone() {
        let mut s = revenue();
        let was = s.files_edition();
        assert!(s.file("deck.json").is_some());
        assert_eq!(s.files_edition(), was, "a read changes nothing");
        s.add_file("data/extra.csv", b"a,b\n1,2\n".to_vec());
        assert_eq!(s.files_edition(), was + 1, "a file handed over");
        s.add_file("data/extra.csv", b"a,b\n3,4\n".to_vec());
        assert_eq!(s.files_edition(), was + 2, "written again");
        s.remove_file("data/extra.csv").unwrap();
        assert_eq!(s.files_edition(), was + 3, "taken out");
    }

    /// The paths changed since an edition are those written or taken out after it, and no
    /// other (lift-up 20261031 PERF-3): what a worker's copy of the files copies again.
    #[test]
    fn the_files_changed_since_an_edition_are_those_written_or_taken_out_after_it() {
        let mut s = revenue();
        let was = s.files_edition();
        assert!(s.files_changed_since(was).is_empty(), "nothing changed yet");
        s.add_file("data/a.csv", b"a,b\n1,2\n".to_vec());
        let then = s.files_edition();
        s.add_file("data/b.csv", b"a,b\n3,4\n".to_vec());
        assert_eq!(s.files_changed_since(was), ["data/a.csv", "data/b.csv"]);
        assert_eq!(s.files_changed_since(then), ["data/b.csv"], "only what changed after it");
        s.remove_file("data/a.csv").unwrap();
        assert_eq!(s.files_changed_since(then), ["data/a.csv", "data/b.csv"], "a file taken out is changed");
        assert!(s.files_changed_since(s.files_edition()).is_empty(), "nothing after the last");
    }

    /// The deck's title, read without a whole `deck_read`: what an export is named by (lift-up
    /// 10-25b ATTR-3).
    #[test]
    fn the_title_is_the_decks_meta_title() {
        let revenue = revenue();
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string("../../docs/examples/revenue.deck.json").unwrap()).unwrap();
        assert_eq!(revenue.title().as_deref(), meta["meta"]["title"].as_str());
        assert!(revenue.title().is_some());
    }

    /// Each state's place in the talk (lift-up FUNC-2): its section, its beat's claim and planned
    /// seconds, and the seconds planned before it, the deck paced by its beats; what the slots say.
    #[test]
    fn a_state_says_its_place_in_the_talk() {
        let mut s = revenue();
        let timeline = s.timeline().unwrap();
        let intro = s.story_place("intro").unwrap().expect("a beat names it");
        assert_eq!((intro.section.as_deref(), intro.planned, intro.before), (Some("Open"), Some(15.0), 0.0));
        let mix = s.story_place("mix").unwrap().expect("a beat names it");
        assert_eq!((mix.section.as_deref(), mix.planned), (Some("Growth"), Some(60.0)));
        assert!(mix.claim.starts_with("Revenue doubled"), "{}", mix.claim);
        // Each state here holds as the deck says, which a beat's share never overrides.
        assert_eq!(mix.before, timeline.slot("mix").unwrap().start / 1000.0);
        assert!(mix.before > 0.0);
        assert_eq!(s.story_place("nowhere").unwrap(), None);
        let slots = s.slots().unwrap();
        let said = slots.as_array().unwrap().iter().find(|slot| slot["state"] == "mix").unwrap();
        assert_eq!(said["story"]["section"], "Growth");
        assert_eq!(said["story"]["planned"], 60.0);
        assert_eq!(said["story"].get("slot"), None, "a brief that asks no minutes gives no slot");

        // A brief that asks minutes gives each state the slot beside the beats' plan (W1's
        // dogfood 17), as health reads them: whole.
        let meta = s.deck.meta.get_or_insert_with(Default::default);
        meta.extra.insert("narrative".into(), serde_json::json!({ "brief": { "minutes": 11.6 } }));
        assert_eq!(s.story_place("mix").unwrap().unwrap().slot.as_deref(), Some("for a 12-minute slot"));
        let slots = s.slots().unwrap();
        let said = slots.as_array().unwrap().iter().find(|slot| slot["state"] == "intro").unwrap();
        assert_eq!(said["story"]["slot"], "for a 12-minute slot");
    }

    /// A plan of Narrato's estimates alone is paced over the brief's slot (editor dogfood 7): where
    /// the brief asks minutes and every beat timed is estimated, each state's planned seconds and
    /// the seconds before it are the slot's, each beat its estimate's share, and the slots say the
    /// minutes and the estimates' total; one beat a person timed keeps the beats' plan as it is.
    #[test]
    fn a_plan_of_estimates_alone_is_paced_over_the_briefs_slot() {
        let mut s = revenue();
        let meta = s.deck.meta.get_or_insert_with(Default::default);
        meta.extra.insert("narrative".into(), serde_json::json!({ "brief": { "minutes": 10 } }));
        let (intro, mix) = (s.story_place("intro").unwrap().unwrap(), s.story_place("mix").unwrap().unwrap());
        assert_eq!(intro.estimated, None, "a plan a person set is kept");
        // Every beat timed made Narrato's estimate.
        let mut total = 0.0;
        for beat in s.deck.spine.iter_mut().flat_map(|sp| sp.sections.iter_mut()).flat_map(|sec| sec.beats.iter_mut()) {
            let Some(d) = beat.duration.filter(|d| *d > 0.0) else { continue };
            total += d;
            beat.media = Some(serde_json::json!({ "narrato": { "estimated": d } }));
        }
        let scale = 600.0 / total;
        let (i2, m2) = (s.story_place("intro").unwrap().unwrap(), s.story_place("mix").unwrap().unwrap());
        assert_eq!(i2.estimated, Some(Estimated { minutes: 10.0, total }));
        assert!((i2.planned.unwrap() - intro.planned.unwrap() * scale).abs() < 1e-9, "{i2:?}");
        assert!((m2.before - mix.before * scale).abs() < 1e-9, "{m2:?} against {mix:?}");
        let slots = s.slots().unwrap();
        let said = slots.as_array().unwrap().iter().find(|slot| slot["state"] == "mix").unwrap();
        assert_eq!(said["story"]["estimated"], serde_json::json!({ "minutes": 10.0, "total": total }));
        // One beat a person timed: the beats' plan as it was.
        let first = s.deck.spine.as_mut().unwrap().sections[0].beats.iter_mut().find(|b| b.duration.is_some()).unwrap();
        first.media = None;
        let i3 = s.story_place("intro").unwrap().unwrap();
        assert_eq!((i3.estimated, i3.planned, i3.before), (None, intro.planned, intro.before));
    }

    /// The deck as a movie (lift-up 20261031 FUNC-2): the CLI's reel, its frames as long as the
    /// paced timeline, a frame drawn as the one before it not painted again, and a frame past the
    /// last refused.
    #[cfg(feature = "editor")]
    #[test]
    fn the_deck_plays_as_a_movie_painting_each_frame_once() {
        let mut s = revenue();
        let plan = s.movie(10).unwrap();
        let timeline = s.timeline().unwrap();
        let paced = scaena_core::spine::paced(&s.deck, &timeline, scaena_core::spine::Pace::Beats);
        let length: f64 = paced.slots.iter().map(|slot| slot.span + slot.hold).sum();
        assert_eq!(plan["frames"], (length * 10.0 / 1000.0).ceil() as u64, "{plan}");
        assert_eq!(plan["fps"], 10);
        let first = s.movie_frame(10, 0, 160, None).unwrap();
        let raster = first.raster.expect("the first frame is painted");
        assert_eq!(raster.width, 160);
        assert_eq!(raster.rgba.len(), (raster.width * raster.height * 4) as usize);
        let again = s.movie_frame(10, 0, 160, Some(&first.digest)).unwrap();
        assert!(again.raster.is_none(), "drawn as the frame before it: not painted again");
        assert_eq!(again.digest, first.digest);
        // Somewhere along it the deck moves on: a frame drawn otherwise is painted.
        let frames = plan["frames"].as_u64().unwrap();
        let moved = (1..frames)
            .map(|k| s.movie_frame(10, k, 160, Some(&first.digest)).unwrap())
            .find(|f| f.digest != first.digest);
        assert!(moved.is_some_and(|f| f.raster.is_some()), "a frame drawn otherwise is painted");
        let past = s.movie_frame(10, frames, 160, None).err().expect("no frame past the last");
        assert!(past.to_string().contains("frames"), "{past}");
        assert!(s.movie(0).is_err(), "no movie of 0 frames a second");
    }

    use super::*;

    const BUNDLE: &str = "../../tests/fixtures/torture.scaena";

    fn torture() -> Session {
        let read = |p: &str| std::fs::read_to_string(format!("{BUNDLE}/{p}")).unwrap();
        let mut s = Session::new(&read("deck.json"), &read("theme.json")).unwrap();
        for f in [
            "RobotoSerif-VF.ttf",
            "EBGaramond-VF.ttf",
            "NotoSansHebrew-VF.ttf",
            "NotoSansArabic-VF.ttf",
            "NotoColorEmoji-COLRv1.ttf",
            "JetBrainsMono-VF.ttf",
            "NotoSansJP-VF.ttf",
            "NotoSansSC-VF.ttf",
            "NotoSansKR-VF.ttf",
        ] {
            let id = format!("fonts/{f}");
            s.add_file(&id, std::fs::read(format!("{BUNDLE}/{id}")).unwrap());
        }
        for path in ["data/bars.csv", "data/bars-next.csv"] {
            s.add_file(path, std::fs::read(format!("{BUNDLE}/{path}")).unwrap());
        }
        for path in s.image_files() {
            s.add_file(&path, std::fs::read(format!("{BUNDLE}/{path}")).unwrap());
        }
        s
    }

    /// A snapshot opens in the format its session showed (one of the deck's `formats`), so what the
    /// Mac and the iPad export away from the window is what the window shows, "in 9:16", as the
    /// browser's Export… makes it: a PNG of a state there, and of every slide.
    #[cfg(feature = "editor")]
    #[test]
    fn a_snapshot_opens_in_the_format_its_session_showed() {
        let mut s = torture();
        let own = s.png("images", 320).unwrap();
        s.set_format(Some("9:16")).unwrap();
        let tall = s.png("images", 320).unwrap();
        assert_ne!(own, tall, "9:16 lays the state out otherwise");
        let mut opened = s.snapshot().session().unwrap();
        assert_eq!(opened.png("images", 320).unwrap(), tall, "the snapshot exports in 9:16");
        // A movie, with sound or without, draws its frames on the session it is made on: in 9:16.
        let frame = |s: &mut Session| s.movie_frame(10, 0, 160, None).unwrap().digest;
        let tall_frame = frame(&mut s);
        assert_eq!(frame(&mut opened), tall_frame, "the snapshot's movie is in 9:16 too");
        s.set_format(None).unwrap();
        assert_ne!(frame(&mut s), tall_frame, "and its frames are 9:16's own");
        let mut opened = s.snapshot().session().unwrap();
        assert_eq!(opened.png("images", 320).unwrap(), own, "and on the deck's own canvas where it shows that");
    }

    /// The cue a show goes on to, laid out while the state shown rests, is the one its frames
    /// sample: its first frame lays nothing out, and draws as it would have. An edit lets it go
    /// (lift-up PERF-1).
    #[test]
    fn the_cue_laid_out_ahead_is_the_one_its_frames_sample() {
        let mut s = torture();
        let slots = s.slots().unwrap();
        let cued: Vec<String> = (slots.as_array().unwrap().iter())
            .filter(|slot| slot["span"].as_f64().unwrap() > 0.0)
            .map(|slot| slot["state"].as_str().unwrap().to_string())
            .collect();
        let (next, later) = (&cued[1], &cued[2]);
        let half = |s: &mut Session, state: &str| {
            let span = s.kept_timeline().unwrap().slot(state).unwrap().span;
            s.frame(state, span / 2.0).unwrap()
        };
        let drawn = half(&mut torture(), next);
        s.frame(&cued[0], f64::INFINITY).unwrap();
        s.prepare(next).unwrap();
        assert!(s.prepared.as_ref().is_some_and(|(state, _)| state == next), "laid out ahead");
        assert_eq!(half(&mut s, next), drawn);
        assert!(s.prepared.is_none() && s.transition.as_ref().is_some_and(|(state, _)| state == next), "taken");
        // The cue shown is kept, and one with none needs nothing laid out.
        s.prepare(next).unwrap();
        assert!(s.prepared.is_none());
        let still = (slots.as_array().unwrap().iter())
            .find(|slot| slot["span"].as_f64().unwrap() == 0.0)
            .map(|slot| slot["state"].as_str().unwrap().to_string());
        if let Some(still) = still {
            s.prepare(&still).unwrap();
            assert!(s.prepared.is_none(), "{still} has no cue");
        }
        // An edit lets go of what was laid out ahead.
        s.prepare(later).unwrap();
        assert!(s.prepared.is_some());
        let deck = s.deck.clone();
        s.set_deck(deck);
        assert!(s.prepared.is_none() && s.transition.is_none());
        assert!(s.prepare("nowhere").is_err(), "a state the deck has not");
    }

    /// A PNG header for a picture of `w` × `h`: all an image reads of one before it is drawn.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    /// A picture dropped joins the bundle; one an image could not show, too large or not a
    /// picture at all, is refused saying why and stays out of it, so Insert never offers what the
    /// deck would refuse.
    #[test]
    fn a_picture_too_large_stays_out_of_the_bundle() {
        let mut s = torture();
        let files = s.files().len();
        let why = s.dropping("Ridge.png", "assets/large.png", png(11656, 8742)).unwrap_err().to_string();
        assert_eq!(why, "Ridge.png is 11656 × 8742 pixels: a picture on a slide is at most 8192 pixels on a side");
        assert!(s.file("assets/large.png").is_none() && s.files().len() == files, "nothing left behind");
        let gif = s.dropping("Ridge.png", "assets/ridge.png", b"GIF89a".to_vec()).unwrap_err().to_string();
        assert!(gif.starts_with("Ridge.png is not a picture a slide can show: neither a PNG nor a JPEG"), "{gif}");
        // The copy made smaller joins it, and so does a file that is no picture.
        let fits = png(8192, 6144);
        s.dropping("Ridge.png", "assets/smaller.png", fits.clone()).unwrap();
        assert_eq!(s.file("assets/smaller.png"), Some(&fits[..]));
        s.dropping("notes.txt", "assets/notes.txt", b"words".to_vec()).unwrap();
        assert_eq!(s.files().len(), files + 2);
    }

    /// A format the deck lists of its own canvas's shape is that canvas, no size of its own:
    /// revenue's `16:9` is its 1920 × 1080 canvas, which an editor names by it.
    #[test]
    fn a_format_of_the_canvas_own_shape_is_the_canvas() {
        let read = |p: &str| std::fs::read_to_string(format!("../../docs/examples/{p}")).unwrap();
        let s = Session::new(&read("revenue.deck.json"), &read("themes/dusk.theme.json")).unwrap();
        assert_eq!(s.formats(), ["16:9", "9:16"]);
        assert_eq!(s.sizes(), Sizes { own: Some("16:9".into()), anew: vec!["9:16".into()] });
        // The torture deck lists only another shape, which it lays out anew.
        assert_eq!(torture().sizes(), Sizes { own: Some("16:9".into()), anew: vec!["9:16".into()] });
    }

    /// A frame reads its state's slot from the timeline the session keeps (PLAN 2.146), and an
    /// edit, another format, or a font handed over with other bytes lets it go: the timeline
    /// after each is the one a session opened on it works out.
    #[test]
    fn the_timeline_kept_follows_the_deck() {
        let mut s = torture();
        let before = s.timeline().unwrap();
        let last = before.slots.last().unwrap().state.clone();
        let mut deck = s.deck.clone();
        deck.states[0].hold = Some(deck.states[0].hold.unwrap_or(0.0) + 1234.0);
        s.set_deck(deck.clone());
        let after = s.timeline().unwrap();
        assert_eq!(after.slot(&last).unwrap().start, before.slot(&last).unwrap().start + 1234.0);
        // A frame at rest in the first state's longer hold is its at rest, not the next state's cue.
        let first = &after.slots[0];
        let held = s.frame(&first.state.clone(), first.span + first.hold - 1.0).unwrap();
        assert_eq!(held.digest().unwrap(), s.frame(&first.state.clone(), f64::INFINITY).unwrap().digest().unwrap());
        s.set_format(Some("9:16")).unwrap();
        let mut fresh = torture();
        fresh.set_deck(deck);
        fresh.set_format(Some("9:16")).unwrap();
        assert_eq!(s.timeline().unwrap(), fresh.timeline().unwrap());
        let font = "fonts/JetBrainsMono-VF.ttf";
        let bytes = std::fs::read(format!("{BUNDLE}/{font}")).unwrap();
        s.add_file(font, bytes[..bytes.len() / 2].to_vec());
        s.add_file(font, bytes);
        assert_eq!(s.timeline().unwrap(), fresh.timeline().unwrap());
    }

    /// A thumbnail's digest (lift-up PERF-4) is the frame's at rest, what the canvas laid out
    /// stands while every state's is asked, and after an edit to one slide each state's is a
    /// fresh session's, only the states the edit changed laid out again.
    #[test]
    fn digests_leave_the_shown_layout_standing_and_follow_an_edit() {
        let mut s = torture();
        let states = s.states();
        let shown = states[3].clone();
        s.boxes(&shown).unwrap();
        let digests: Vec<String> = states.iter().map(|st| s.digest(st).unwrap()).collect();
        assert_eq!(s.rest.as_ref().map(|(st, _)| st.as_str()), Some(shown.as_str()), "the shown layout stands");
        assert_eq!(s.digests.len(), states.len());
        for (st, digest) in states.iter().zip(&digests) {
            assert_eq!(*digest, s.frame(st, f64::INFINITY).unwrap().digest().unwrap(), "{st}");
        }
        // Asked again, nothing is laid out: the memo answers.
        let again: Vec<String> = states.iter().map(|st| s.digest(st).unwrap()).collect();
        assert_eq!(again, digests);
        assert_eq!(s.digests.len(), states.len());
        // A drag draws its node moved, in a digest as in a frame, and keeps nothing of it.
        s.set_moving(Some((vec!["case".to_string()], [40.0, 30.0])));
        let moved = s.digest(&shown).unwrap();
        assert_ne!(moved, digests[3]);
        assert_eq!(moved, s.frame(&shown, f64::INFINITY).unwrap().digest().unwrap());
        assert_eq!(s.digest(&states[4]).unwrap(), s.frame(&states[4], f64::INFINITY).unwrap().digest().unwrap());
        s.set_moving(None);
        assert_eq!(s.digest(&shown).unwrap(), digests[3]);
        assert_eq!(s.digests.len(), states.len());
        // One state's text edited: its digest changes, the rest stand, and each is what a session
        // opened on the edited deck draws; only the states that changed were laid out again.
        let mut deck = s.deck.clone();
        let edited = states[10].clone();
        deck.states[10].props.get_mut("case").unwrap().insert("text".into(), serde_json::json!("10 · Edited"));
        s.set_deck(deck.clone());
        let after: Vec<String> = states.iter().map(|st| s.digest(st).unwrap()).collect();
        let mut fresh = torture();
        fresh.set_deck(deck);
        for (st, digest) in states.iter().zip(&after) {
            assert_eq!(*digest, fresh.digest(st).unwrap(), "{st}");
        }
        let changed: Vec<&str> = states
            .iter()
            .zip(&digests)
            .zip(&after)
            .filter(|((_, a), b)| a != b)
            .map(|((st, _), _)| st.as_str())
            .collect();
        assert_eq!(changed, [edited.as_str()]);
        assert_eq!(s.digests.len(), states.len() + 1, "only the state edited was laid out again");
        // A slide's number moves: the states after one taken out draw their numbers anew, and
        // their digests follow (ADR-0028), as do a format's and a font's.
        let mut deck = s.deck.clone();
        deck.states.remove(0);
        s.set_deck(deck.clone());
        fresh.set_deck(deck);
        for st in &states[1..] {
            assert_eq!(s.digest(st).unwrap(), fresh.digest(st).unwrap(), "{st}");
        }
        s.set_format(Some("9:16")).unwrap();
        fresh.set_format(Some("9:16")).unwrap();
        for st in &states[1..4] {
            assert_eq!(s.digest(st).unwrap(), fresh.digest(st).unwrap(), "{st} in 9:16");
            assert_eq!(s.digest(st).unwrap(), s.frame(st, f64::INFINITY).unwrap().digest().unwrap(), "{st} in 9:16");
        }
        let font = "fonts/JetBrainsMono-VF.ttf";
        let bytes = std::fs::read(format!("{BUNDLE}/{font}")).unwrap();
        let (before, kept) = (s.digest(&states[1]).unwrap(), s.digests.len());
        s.add_file(font, bytes[..bytes.len() / 2].to_vec());
        let cut = s.digest(&states[1]).unwrap();
        assert_eq!(cut, s.frame(&states[1], f64::INFINITY).unwrap().digest().unwrap());
        assert_eq!(s.digests.len(), kept + 1, "a font handed over again lays the state out anew");
        s.add_file(font, bytes);
        assert_eq!(s.digest(&states[1]).unwrap(), before);
    }

    /// B1, opened as the editor opens it.
    #[cfg(feature = "editor")]
    fn b1() -> Session {
        let dir = "../../tests/bench/b1.scaena";
        let read = |p: &str| std::fs::read(format!("{dir}/{p}")).unwrap();
        let mut s = Session::new(
            &String::from_utf8(read("deck.json")).unwrap(),
            &String::from_utf8(read("theme.json")).unwrap(),
        )
        .unwrap();
        for font in std::fs::read_dir(format!("{dir}/fonts")).unwrap() {
            let name = font.unwrap().file_name().into_string().unwrap();
            s.add_file(&format!("fonts/{name}"), read(&format!("fonts/{name}")));
        }
        s
    }

    /// Insert on a step a build by bullet made enters on the slide's first, so it stands on every
    /// step of the slide whichever is shown; on a step a person made, it enters there, as before
    /// (lift-up 20261110, editor dogfood 6). A paste goes as Insert goes.
    #[cfg(feature = "editor")]
    #[test]
    fn what_is_inserted_on_a_builds_step_stands_on_its_slide() {
        let mut s = b1();
        let by = || assistant::Caller { author: "user", at: None };
        // `refuse-2`, a step a build made: it says only which of the list's paragraphs it draws.
        let k = s.deck.state_index("refuse-2").unwrap();
        let path = format!("/states/{k}/props/items");
        let built = serde_json::json!([{ "op": "replace", "path": path, "value": { "paragraphs": [1, 1] } }]);
        s.tool("deck_patch", serde_json::json!({ "ops": built }), by()).unwrap();
        let n = s.inserts().iter().position(|i| i.label == "Text · body").unwrap();
        let entered = |added: &scaena_ops::inspect::Added| {
            let add = added.patch.iter().find(|op| op["op"] == "add_node").unwrap();
            add["state"].as_str().unwrap().to_string()
        };
        let added = s.inserting("refuse-2", n, [960.0, 900.0], None).unwrap();
        assert_eq!(entered(&added), "refuse", "on a build's step, from the slide's first");
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by()).unwrap();
        for state in ["refuse", "refuse-2", "refuse-3"] {
            assert!(s.boxes(state).unwrap().iter().any(|b| b.node == added.id), "{state} shows it");
        }
        let first = added.id;
        // `goal-why`, a step a person made, its body's words written there: what enters there stays there.
        let added = s.inserting("goal-why", n, [960.0, 900.0], None).unwrap();
        assert_eq!(entered(&added), "goal-why", "on a person's step, from that step");
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by()).unwrap();
        assert!(!s.boxes("goal").unwrap().iter().any(|b| b.node == added.id));
        // A paste, as Insert.
        let clip = s.copying("refuse", &[first.as_str()]).unwrap();
        let pasted = s.pasting(&clip, "refuse-2", [960.0, 300.0]).unwrap();
        let add = pasted.patch.iter().find(|op| op["op"] == "add_node").unwrap();
        assert_eq!(add["state"], "refuse");
    }

    /// Insert with no pointer pressed (editor dogfood 5): under the slide's words, its edge on
    /// theirs, the kicker over them setting none; on a slide whose words reach the foot, in the
    /// nearest clear place on the canvas; and with a point, about it, as before.
    #[cfg(feature = "editor")]
    #[test]
    fn an_insert_with_no_pointer_pressed_stands_under_the_slides_words() {
        let mut s = b1();
        let by = assistant::Caller { author: "user", at: None };
        let body = s.inserts().iter().position(|i| i.label == "Text · body").unwrap();
        let stands = |s: &mut Session, node: &str, state: &str| {
            s.boxes(state).unwrap().into_iter().find(|b| b.node == node).unwrap().rect
        };
        // Slide 4: its kicker and its headline at the left margin.
        let headline = stands(&mut s, "headline", "belief-2");
        let kicker = stands(&mut s, "kicker", "belief-2");
        let added = s.inserting_aimed("belief-2", body, None, None, None).unwrap();
        let [x, y, _, _] = added.cell;
        assert!((x - headline[0]).abs() < 1.0, "its edge on the headline's: {:?} by {headline:?}", added.cell);
        assert!(y >= headline[1] + headline[3], "under it: {:?} by {headline:?}", added.cell);
        assert!(kicker[1] < headline[1], "the kicker stands over the words, and sets no edge: {kicker:?}");
        // A point given is where it goes about, as before.
        let pointed = s.inserting_aimed("belief-2", body, Some([1400.0, 800.0]), None, None).unwrap();
        assert_ne!(pointed.cell, added.cell);
        assert!(pointed.cell[0] > headline[0] + 400.0, "about the point: {:?}", pointed.cell);
        // Words that reach the foot: the row after them has no room, and it stands in the nearest
        // clear place, on the canvas.
        let full = serde_json::json!([{ "op": "place", "node": "headline", "state": "belief-2", "at": { "col": [1, 12], "row": [3, 12] }, "fork": true }]);
        s.tool("deck_patch", serde_json::json!({ "ops": full }), by).unwrap();
        let [cw, ch] = s.canvas_size().unwrap().map(|v| v as f32);
        let low = s.inserting_aimed("belief-2", body, None, None, None).unwrap();
        let [x, y, w, h] = low.cell;
        assert!(
            x >= 0.0 && y >= 0.0 && x + w <= cw + 0.5 && y + h <= ch + 0.5,
            "on the canvas: {:?} in {cw}×{ch}",
            low.cell
        );
    }

    /// B1's thumbnails timed (lift-up PERF-4): every state's digest after opening, after an edit
    /// to one state, and asked again with nothing changed, by the memo and by a frame at rest.
    /// `cargo test -p scaena-session --release -- --ignored b1_digests --nocapture`.
    #[test]
    #[ignore]
    fn b1_digests_timed() {
        let dir = "../../tests/bench/b1.scaena";
        let read = |p: &str| std::fs::read(format!("{dir}/{p}")).unwrap();
        let mut s = Session::new(
            &String::from_utf8(read("deck.json")).unwrap(),
            &String::from_utf8(read("theme.json")).unwrap(),
        )
        .unwrap();
        for font in std::fs::read_dir(format!("{dir}/fonts")).unwrap() {
            let name = font.unwrap().file_name().into_string().unwrap();
            s.add_file(&format!("fonts/{name}"), read(&format!("fonts/{name}")));
        }
        let states = s.states();
        let shown = states[5].clone();
        let timed = |s: &mut Session, what: &str, by: &dyn Fn(&mut Session, &str) -> String| {
            s.boxes(&shown).unwrap();
            let started = std::time::Instant::now();
            for st in &states {
                by(s, st);
            }
            let took = started.elapsed();
            let stood = s.rest.as_ref().is_some_and(|(st, _)| *st == shown);
            println!(
                "{what}: {:.1} ms for {} states; the shown layout {}",
                took.as_secs_f64() * 1000.0,
                states.len(),
                if stood { "stands" } else { "was let go" }
            );
        };
        let memo = |s: &mut Session, st: &str| s.digest(st).unwrap();
        let frame = |s: &mut Session, st: &str| s.frame(st, f64::INFINITY).unwrap().digest().unwrap();
        let edit = |s: &mut Session, n: usize| {
            let mut deck = s.deck.clone();
            deck.states[20]
                .props
                .get_mut("body")
                .unwrap()
                .insert("text".into(), serde_json::json!(format!("Edited {n}")));
            s.set_deck(deck);
        };
        timed(&mut s, "frame: after opening", &frame);
        edit(&mut s, 1);
        timed(&mut s, "frame: after an edit to one state", &frame);
        timed(&mut s, "frame: nothing changed", &frame);
        let mut s = s;
        s.digests.clear();
        edit(&mut s, 2);
        timed(&mut s, "memo: after opening", &memo);
        edit(&mut s, 3);
        timed(&mut s, "memo: after an edit to one state", &memo);
        timed(&mut s, "memo: nothing changed", &memo);
    }

    /// Set `s` up for the golden frame `name`, and say which state it is and when: `state`
    /// at rest, or `state@fraction` of the transition into it, each in the deck's own canvas
    /// or, after `~`, in a format (`9x16` for `9:16`).
    fn golden(s: &mut Session, name: &str) -> (String, f64) {
        let (frame, format) = match name.split_once('~') {
            Some((frame, format)) => (frame, Some(format.replace('x', ":"))),
            None => (name, None),
        };
        s.set_format(format.as_deref()).unwrap();
        match frame.split_once('@') {
            Some((state, at)) => (state.to_string(), at.parse::<f64>().unwrap() * s.duration(state).unwrap()),
            None => (frame.to_string(), f64::INFINITY),
        }
    }

    /// The session is the engine the native tests drive: its frames hash to the
    /// native goldens' digests (`raw.fnv1a`). The browser smoke check compares the
    /// WASM build against the same file.
    #[test]
    fn frames_match_the_native_raw_digests() {
        let mut s = torture();
        let expected = std::fs::read_to_string("../../tests/golden/torture/raw.fnv1a").unwrap();
        for line in expected.lines() {
            let (name, digest) = line.split_once(' ').unwrap();
            let (state, t) = golden(&mut s, name);
            assert_eq!(s.frame(&state, t).unwrap().digest().unwrap(), digest, "{name}");
        }
    }

    /// The CPU painter paints a session's frames as the golden rasters hold them (SPEC
    /// §13.5), from the files a page hands over: images, color glyphs, shaders, a frame of a
    /// transition, and another format's canvas.
    #[cfg(feature = "cpu")]
    #[test]
    fn pixels_match_the_golden_rasters() {
        use scaena_paint::{Raster, diff};
        let mut s = torture();
        for name in ["images", "emoji", "shaders", "morph@0.5", "formats~9x16"] {
            let png = std::fs::read(format!("../../tests/golden/torture/{name}.png")).unwrap();
            let expected = Raster::from_png(&png).unwrap();
            let (state, t) = golden(&mut s, name);
            let got = s.pixels(&state, t, expected.width).unwrap();
            assert_eq!((got.width, got.height), (expected.width, expected.height), "{name}");
            let d = diff::compare(&expected, &got).unwrap();
            assert!(d.passes(), "{name}: {d}");
        }
    }

    /// A frame held for its shaders, its rows worked out in bands, some here and the rest
    /// from their spec as another worker would, paints what `pixels` paints (PLAN 2.28); a
    /// call about a frame that is not held, or rows not in it, is an error.
    #[cfg(feature = "cpu")]
    #[test]
    fn shaders_worked_out_in_bands_paint_what_pixels_paints() {
        let mut s = torture();
        for (state, t) in [("shaders", f64::INFINITY), ("shaders", 300.0), ("images", f64::INFINITY)] {
            let width = 1280;
            let want = s.pixels(state, t, width).unwrap();
            let count = s.shading(state, t, width).unwrap();
            assert_eq!(count > 0, state == "shaders", "{state}");
            for i in 0..count {
                let spec = s.shader_spec(i).unwrap();
                for (n, [first, rows]) in s.shader_bands(i, 3).unwrap().into_iter().enumerate() {
                    match n {
                        0 => s.shade(i, first, rows).unwrap(),
                        _ => s
                            .shader_band(i, first, rows)
                            .unwrap()
                            .copy_from_slice(&shader_rows(&spec, first, rows).unwrap()),
                    }
                }
            }
            assert!(s.shaded().unwrap() == want, "{state} at {t}");
        }
        assert!(matches!(s.shaded(), Err(Error::Shading(_))));
        assert!(matches!(s.shade(0, 0, 1), Err(Error::Shading(_))));
        let count = s.shading("shaders", f64::INFINITY, 640).unwrap();
        assert!(matches!(s.shader_spec(count), Err(Error::Shading(_))));
        let [first, rows] = *s.shader_bands(0, 1).unwrap().last().unwrap();
        assert!(matches!(s.shade(0, first, rows + 1), Err(Error::Shading(_))));
        assert!(matches!(s.shader_band(0, u32::MAX, 2), Err(Error::Shading(_))));
        let spec = s.shader_spec(0).unwrap();
        assert!(matches!(shader_rows(&spec, first + rows, 1), Err(Error::Shading(_))));
        assert!(matches!(shader_rows(&spec[..spec.len() / 2], 0, 1), Err(Error::Paint(PaintError::Shader(_)))));
    }

    #[cfg(feature = "cpu")]
    #[test]
    fn oversized_shading_and_shader_rows_are_refused_before_allocating() {
        let mut s = torture();
        // 10000 × 5625 = 56.25M pixels > MAX_PIXELS (33.55M); refused before holding or allocating.
        assert!(matches!(s.shading("images", f64::INFINITY, 10_000), Err(Error::Paint(PaintError::Size(_, _)))));
        assert!(matches!(s.shading("shaders", f64::INFINITY, 10_000), Err(Error::Paint(PaintError::Size(_, _)))));
        assert!(matches!(s.shading("shaders", f64::INFINITY, 0), Err(Error::Paint(PaintError::Size(_, _)))));

        // A Spec whose shader box exceeds MAX_PIXELS is refused before allocating rows.
        let huge_spec = scaena_core::shader::Spec {
            op: scaena_core::displaylist::Op::Shader {
                rect: [0.0, 0.0, 8192.0, 4097.0],
                kind: scaena_core::displaylist::ShaderKind::Grain,
                seed: 1,
                t: 0.0,
                palette: vec![
                    scaena_core::displaylist::Color([0, 0, 0, 255]),
                    scaena_core::displaylist::Color([255, 255, 255, 255]),
                ],
                params: Default::default(),
            },
            device: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            size: [8192, 4097],
        };
        let bytes = huge_spec.to_bytes().unwrap();
        assert!(matches!(shader_rows(&bytes, 0, 1), Err(Error::Paint(PaintError::Size(_, _)))));
    }

    /// A frame held for its shaders' rows is painted with the files it was drawn with (PLAN
    /// 2.28): a page's worker answers what else it is asked while helpers work the rows out, and
    /// an edit meanwhile that builds the engine again from other pictures changes no frame held.
    #[cfg(feature = "cpu")]
    #[test]
    fn a_frame_held_is_painted_with_the_files_it_was_drawn_with() {
        let mut s = torture();
        let want = s.pixels("images", f64::INFINITY, 640).unwrap();
        assert_eq!(s.shading("images", f64::INFINITY, 640).unwrap(), 0);
        // Meanwhile, a photo goes where the test card was: the engine is built again without it.
        let json = s.deck.to_json().unwrap().replace("assets/test-card.png", "assets/baseline-420.jpg");
        s.set_deck(Deck::from_json(&json).unwrap());
        assert!(s.pixels("images", f64::INFINITY, 640).unwrap() != want);
        assert!(s.shaded().unwrap() == want, "the frame held is painted as it was drawn");
    }

    /// What stands where comes from the state at rest in the format shown, laid out once and
    /// kept until the deck or the format changes (ADR-0013).
    #[test]
    fn a_state_at_rest_says_what_stands_where() {
        let mut s = torture();
        let boxes = s.boxes("containers").unwrap();
        let label = boxes.iter().find(|b| b.node == "card-tag-label").unwrap();
        let [x, y, w, h] = label.rect;
        let hits = s.hit("containers", [x + w / 2.0, y + h / 2.0]).unwrap();
        assert_eq!(hits[0].node, "card-tag-label");
        assert_eq!(hits[0].containers, ["card"]);
        // Kept: asking again lays out nothing, and answers the same.
        assert!(s.rest.as_ref().is_some_and(|(state, _)| state == "containers"));
        assert_eq!(s.boxes("containers").unwrap(), boxes);
        // Another format lays the deck out again, and the boxes are that layout's.
        s.set_format(Some("9:16")).unwrap();
        assert!(s.rest.is_none());
        let tall = s.boxes("formats").unwrap();
        assert!(tall.iter().all(|b| b.rect[0] + b.rect[2] <= 1080.01), "{tall:?}");
        assert!(matches!(s.boxes("nowhere"), Err(Error::Engine(EngineError::UnknownState(_)))));
    }

    /// A state's layers (PLAN 2.50), as `scaena inspect --layers` says them: nested as their
    /// containers hold them, a stack's children in the order it lays them out, a frame's
    /// topmost first.
    #[test]
    fn a_states_layers_nest_as_their_containers_hold_them() {
        let s = torture();
        let layers = s.layers("containers").unwrap();
        let held = |node: &str| {
            let layer = layers.iter().find(|l| l.node == node).unwrap();
            layer.children.iter().map(|l| l.node.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(held("stats"), ["stat-a", "stat-b", "stat-c"]);
        assert_eq!(held("card"), ["card-tag-label", "card-tag", "card-photo"]);
        assert!(layers.iter().all(|l| l.shown || l.node.starts_with("image-")), "{layers:?}");
        assert!(matches!(s.layers("nowhere"), Err(Error::Engine(EngineError::UnknownState(_)))));
    }

    /// A shape's outline is what a pointer edits it by (PLAN 2.68): a polygon's points, a
    /// line's two where it gives none, a rect's radius among the theme's steps; in 9:16 too,
    /// in the box that format gives it. What is no shape has none.
    #[test]
    fn a_shapes_outline_is_where_the_state_draws_it() {
        let mut s = torture();
        let tri = s.outline("shapes", "shape-tri").unwrap().unwrap();
        assert_eq!((tri.kind, tri.points.len(), tri.fewest), ("polygon", 3, 3));
        let rule = s.outline("shapes", "shape-rule").unwrap().unwrap();
        assert_eq!(rule.points, [[0.0, 0.5], [1.0, 0.5]]);
        let panel = s.outline("shapes", "shape-panel").unwrap().unwrap();
        assert_eq!((panel.radius, panel.radii.len()), (Some(panel.radii[3]), 6));
        let boxed =
            |s: &mut Session, node: &str| s.boxes("shapes").unwrap().into_iter().find(|b| b.node == node).unwrap();
        assert_eq!(tri.rect, boxed(&mut s, "shape-tri").rect);
        assert!(s.outline("shapes", "nowhere").unwrap().is_none());
        if let Some(format) = s.formats().first().cloned() {
            s.set_format(Some(&format)).unwrap();
            let there = s.outline("shapes", "shape-tri").unwrap().unwrap();
            assert_eq!(there.rect, boxed(&mut s, "shape-tri").rect);
        }
    }

    /// The point of an image under a press is the image's own, in fractions of its crop: what
    /// a focal point picked there names (PLAN 2.45). Off the image, or on a node that is no
    /// image, there is none.
    #[test]
    fn a_press_on_an_image_says_the_point_of_it_drawn_there() {
        let mut s = torture();
        let boxes = s.boxes("images").unwrap();
        let rect = |node: &str| boxes.iter().find(|b| b.node == node).unwrap().rect;
        // Cover, about its middle: the box's middle is the image's.
        let [x, y, w, h] = rect("image-cover");
        assert_eq!(s.focal_at("images", "image-cover", [x + w / 2.0, y + h / 2.0]).unwrap(), Some([0.5, 0.5]));
        // Filled from the middle half of the card: the box's left edge is the crop's.
        let [x, y, _, h] = rect("image-fill");
        let [fx, fy] = s.focal_at("images", "image-fill", [x, y + h / 2.0]).unwrap().unwrap();
        assert!(fx.abs() < 1e-3 && (fy - 0.5).abs() < 1e-3, "{fx}, {fy}");
        // Contained in its box, the card leaves bands above and below it, where it is not.
        let [x, y, w, _] = rect("image-contain");
        assert_eq!(s.focal_at("images", "image-contain", [x + w / 2.0, y + 1.0]).unwrap(), None);
        let [x, y, w, h] = rect("case");
        assert_eq!(s.focal_at("images", "case", [x + w / 2.0, y + h / 2.0]).unwrap(), None);
    }

    /// A view paints the part of the canvas it shows at the size shown: what a frame twice
    /// the size shows there, text, shapes, and images to within a level's rounding (PLAN 2.46).
    /// A shader's grain is per device pixel, counted from the corner of what it covers on the
    /// raster, so a view grains its own; its smooth part lies where the larger frame has it.
    /// The strip's thumbnails and exports never see the view.
    #[test]
    fn a_view_paints_what_a_larger_frame_shows_there() {
        use scaena_paint::Painter;
        let mut s = torture();
        for state in ["mesh", "containers", "images"] {
            let whole = s.pixels(state, f64::INFINITY, 3840).unwrap();
            s.set_view(Some([960.0, 540.0, 960.0, 540.0])).unwrap();
            let dl = s.viewed(state, f64::INFINITY).unwrap();
            assert_eq!(dl.viewport, [960.0, 540.0]);
            let part = s.painter.paint(&dl, &s.store, 1920.0 / dl.viewport[0]).unwrap();
            assert_eq!((part.width, part.height), (1920, 1080));
            // The part's pixel (x, y) is the whole's (1920 + x, 1080 + y).
            let ours = |x: usize, y: usize, c: usize| part.rgba[(y * 1920 + x) * 4 + c];
            let theirs = |x: usize, y: usize, c: usize| whole.rgba[((1080 + y) * 3840 + 1920 + x) * 4 + c];
            if state == "mesh" {
                // Each 20 × 20 block's mean, grain and all, within two levels.
                for (bx, by, c) in (0..54).flat_map(|by| (0..96).flat_map(move |bx| (0..4).map(move |c| (bx, by, c)))) {
                    let sum = |f: &dyn Fn(usize, usize, usize) -> u8| {
                        (0..400).map(|i| u32::from(f(bx * 20 + i % 20, by * 20 + i / 20, c))).sum::<u32>()
                    };
                    assert!(sum(&ours).abs_diff(sum(&theirs)) <= 2 * 400, "{state}: block ({bx}, {by}) differs");
                }
            } else {
                for (x, y, c) in (0..1080).flat_map(|y| (0..1920).flat_map(move |x| (0..4).map(move |c| (x, y, c)))) {
                    assert!(ours(x, y, c).abs_diff(theirs(x, y, c)) <= 1, "{state}: ({x}, {y}) differs");
                }
            }
            // The thumbnails' frames are the whole canvas still.
            assert_eq!(s.pixels(state, f64::INFINITY, 480).unwrap().width, 480);
            assert_eq!(s.frame(state, f64::INFINITY).unwrap().viewport, [1920.0, 1080.0]);
            s.set_view(None).unwrap();
        }
        assert!(s.set_view(Some([0.0, 0.0, 0.0, 540.0])).is_err(), "a view has a size");
        assert!(s.set_view(Some([f32::NAN, 0.0, 960.0, 540.0])).is_err(), "and a place");
    }

    /// A drag asks where its node may go once, and each move after snaps with what it was
    /// told, laying nothing out. The patch it ends with applies as any edit does, and the
    /// node stands where the drag said (ADR-0013).
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_snaps_its_node_and_the_patch_puts_it_there() {
        use scaena_ops::inspect::SnapMode;
        let mut s = torture();
        let found = s.targets("containers", "tally").unwrap().clone();
        let (cell, pitch) = (found.cell, found.columns[1][0] - found.columns[0][0]);
        let mut snapped = None;
        for dx in [10.0, 0.6 * pitch, 1.1 * pitch] {
            snapped = s
                .snap("containers", "tally", SnapMode::Move, [cell[0] + dx, cell[1], cell[2], cell[3]], false)
                .unwrap();
            let kept = |(state, node, t): &(String, String, _)| state == "containers" && node == "tally" && *t == found;
            assert!(s.targets.len() == 1 && s.targets.iter().all(kept), "kept, once");
        }
        let snapped = snapped.unwrap();
        assert_eq!(
            snapped.patch,
            [
                serde_json::json!({ "op": "place", "node": "tally", "at": { "col": [2, 12], "row": 5 }, "state": "containers" })
            ]
        );
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": snapped.patch }), by).unwrap();
        assert!(s.targets.is_empty(), "the deck changed, and with it where things stand");
        assert_eq!(s.targets("containers", "tally").unwrap().cell, snapped.cell);
        // A way that does not place a node is no target, and a node not on screen is an error.
        assert!(s.snap("containers", "stat-a", SnapMode::Move, cell, false).unwrap().is_none());
        assert!(s.targets("containers", "title").is_err());
    }

    /// Each slot says the words that head its state, which a slide list reads its row by (lift-up
    /// 10-24b USE-4): the cover by its display line, the agenda by its headline.
    #[test]
    fn each_slot_says_its_headline() {
        let mut s = trails();
        let slots = s.slots().unwrap();
        let headline = |state: &str| {
            let slot = slots.as_array().unwrap().iter().find(|s| s["state"] == state).unwrap();
            slot["headline"].clone()
        };
        assert_eq!(headline("cover"), "High Country Trails");
        assert_eq!(headline("agenda"), "Tonight");
        // And the text that heads it, which an editor types in when a finding asks for its headline
        // (editor dogfood 6).
        let node = |state: &str| {
            slots.as_array().unwrap().iter().find(|s| s["state"] == state).unwrap()["headlineNode"].clone()
        };
        assert_eq!(node("cover"), "cover-title");
        assert_eq!(node("agenda"), "agenda-title");
    }

    /// Each slot but the first slide's says where its slide's words would go, folded into the slide
    /// before it (editor dogfood 6), what an editor names before the fold: the grants' body takes
    /// the budget's, and the title takes the agenda's into its notes.
    #[cfg(feature = "editor")]
    #[test]
    fn each_slot_says_where_its_slide_folds() {
        let mut s = trails();
        let slots = s.slots().unwrap();
        let to =
            |state: &str| slots.as_array().unwrap().iter().find(|s| s["state"] == state).unwrap()["foldsTo"].clone();
        assert_eq!(to("cover"), serde_json::Value::Null);
        assert_eq!(to("agenda"), "notes");
        assert_eq!(to("budget"), "place");
        let folded = s.folding("budget", None).unwrap();
        assert_eq!((folded.said.as_str(), folded.refused), ("Folded slide 12 into slide 11", None));
    }

    /// The trails example, the site's demo deck, its files handed over as a page hands them.
    fn trails() -> Session {
        let dir = "../../docs/examples";
        let read = |p: &str| std::fs::read_to_string(format!("{dir}/{p}")).unwrap();
        let mut s = Session::new(&read("trails.deck.json"), &read("themes/dusk.theme.json")).unwrap();
        for f in [
            "Fraunces-VF.ttf",
            "Inter-VF.ttf",
            "JetBrainsMono-VF.ttf",
            "Fraunces-Italic-VF.ttf",
            "Inter-Italic-VF.ttf",
            "JetBrainsMono-Italic-VF.ttf",
        ] {
            s.add_file(&format!("fonts/{f}"), std::fs::read(format!("{dir}/fonts/{f}")).unwrap());
        }
        for name in ["budget", "funding", "hours", "miles", "segments", "work"] {
            let path = format!("data/trails-{name}.csv");
            s.add_file(&path, std::fs::read(format!("{dir}/{path}")).unwrap());
        }
        for path in s.image_files() {
            s.add_file(&path, std::fs::read(format!("{dir}/{path}")).unwrap());
        }
        s
    }

    /// A copy, duplicated in a format or on the deck's own canvas, stands clear of its node in
    /// each the node lays out in; a paste brings a layout only for a format the deck lays out
    /// anew, and goes where it is put in each (ADR-0020, PLAN 2.86).
    #[cfg(feature = "editor")]
    #[test]
    fn a_copy_stands_clear_of_its_node_in_every_format() {
        let by = || assistant::Caller { author: "user", at: None };
        let rect =
            |s: &mut Session, n: &str| s.boxes("budget").unwrap().into_iter().find(|b| b.node == n).unwrap().rect;
        let apart = |a: [f32; 4], b: [f32; 4]| {
            a[0] >= b[0] + b[2] || b[0] >= a[0] + a[2] || a[1] >= b[1] + b[3] || b[1] >= a[1] + a[3]
        };
        for shown in [Some("9:16"), None] {
            let mut s = trails();
            s.set_format(shown).unwrap();
            let added = s.duplicating("budget", "budget-why").unwrap();
            s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by()).unwrap();
            for format in [Some("9:16"), None] {
                s.set_format(format).unwrap();
                let (node, copy) = (rect(&mut s, "budget-why"), rect(&mut s, &added.id));
                assert!(apart(node, copy), "duplicated in {shown:?}, in {format:?}: {node:?} and {copy:?}");
            }
        }
        // Into a deck that lays nothing out anew, the copy brings no layout.
        let mut s = trails();
        let clip = s.copying("budget", &["budget-why"]).unwrap();
        let mut r = revenue();
        let pasted = r.pasting(&clip, "intro", [400.0, 400.0]).unwrap();
        assert!(!serde_json::to_string(&pasted.patch).unwrap().contains("formats"), "{:?}", pasted.patch);
        // Into its own deck, shown in 9:16, it goes where it is put there too.
        s.set_format(Some("9:16")).unwrap();
        let pasted = s.pasting(&clip, "budget", [540.0, 300.0]).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by()).unwrap();
        assert!(rect(&mut s, &pasted.id) != rect(&mut s, "budget-why"));
    }

    /// In a format where a node lays out anew, a drag writes its layout there, and the deck's
    /// own canvas keeps it where it stood (ADR-0020, PLAN 2.85).
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_in_a_format_moves_its_node_there_alone() {
        use scaena_ops::inspect::SnapMode;
        let mut s = trails();
        let own = s.targets("process", "process-title").unwrap().cell;
        s.set_format(Some("9:16")).unwrap();
        let found = s.targets("process", "process-title").unwrap().clone();
        let (cell, pitch) = (found.cell, found.rows[1][0] - found.rows[0][0]);
        let snapped = s
            .snap("process", "process-title", SnapMode::Move, [cell[0], cell[1] + 1.1 * pitch, cell[2], cell[3]], false)
            .unwrap()
            .unwrap();
        assert_eq!(snapped.patch[0]["format"], "9:16", "{:?}", snapped.patch);
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": snapped.patch }), by).unwrap();
        assert!(s.targets("process", "process-title").unwrap().cell[1] > cell[1], "moved down in 9:16");
        s.set_format(None).unwrap();
        assert_eq!(s.targets("process", "process-title").unwrap().cell, own, "and where it stood in its own");
    }

    /// A drag as a presentation app's (PLAN 3.19, ADR-0024): the card let go a column to the left
    /// and 3 units off goes onto the grid's tracks, which draw it in, and takes their cells, its
    /// guides down the column it lands on; let go with nothing to draw it in, it lands where it
    /// was let go, by a `rect`.
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_lands_where_it_is_let_go_the_grid_drawing_it_in() {
        let mut s = torture();
        let found = s.targets("containers", "card").unwrap().clone();
        let card = found.cell;
        let step = found.columns[1][0] - found.columns[0][0];
        let to = [card[0] - step + 3.0, card[1], card[2], card[3]];
        let (landed, guides) = s.guided_freely("containers", "card", to, false, 6.0).unwrap().unwrap();
        assert_eq!(landed.cell[0], card[0] - step, "{landed:?}");
        assert_eq!(landed.patch[0]["at"], serde_json::json!({ "col": [8, 11], "row": [6, 8] }), "{landed:?}");
        assert!(guides.iter().any(|g| g[0] == g[2] && (g[0] - (card[0] - step)).abs() <= 0.5), "{guides:?}");

        let away = [card[0] + 40.0, card[1] + 17.0, card[2], card[3]];
        let (left, _) = s.guided_freely("containers", "card", away, false, 0.0).unwrap().unwrap();
        assert_eq!(left.cell, away.map(f32::round), "{left:?}");
        let rect = &left.patch[0]["at"]["rect"];
        assert_eq!(rect[0], serde_json::json!(away[0].round()), "{left:?}");
        assert_eq!(rect[1], serde_json::json!(away[1].round()), "{left:?}");

        // A stack's child goes by its order, which nothing lands it out of.
        let flow = s.targets("containers", "stat-b").unwrap().cell;
        assert!(s.guided_freely("containers", "stat-b", flow, false, 6.0).unwrap().is_none());
    }

    /// Guides (PLAN 2.57): the theme's grid in the format shown, and where a box a drag moves
    /// meets what else draws. Off the grid, a box within reach of another's edge goes onto it,
    /// and its patch puts it there; on the grid, it lands on the tracks alone. Several moved
    /// together off the grid go as one box.
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_meets_what_else_draws_and_off_the_grid_goes_onto_it() {
        use scaena_ops::inspect::SnapMode;
        let mut s = torture();
        let wide = s.grid().unwrap();
        assert_eq!(
            (wide.canvas, wide.columns.len(), wide.rows.len(), wide.baselines.len()),
            ([1920.0, 1080.0], 12, 8, 112)
        );
        s.set_format(Some("9:16")).unwrap();
        assert_eq!(s.grid().unwrap().canvas, [1080.0, 1920.0], "the format shown's grid");
        s.set_format(None).unwrap();

        let boxes = s.boxes("containers").unwrap();
        let rect = |node: &str| boxes.iter().find(|b| b.node == node).unwrap().rect;
        let (card, photo) = (s.targets("containers", "card").unwrap().cell, rect("board-photo"));
        // Off the grid, its left edge 3 units right of the photo's: onto it, in whole units.
        let to = [photo[0] + 3.0, card[1] - 37.0, card[2], card[3]];
        let (snapped, guides) = s.guided("containers", "card", SnapMode::Free, to, false, 6.0).unwrap().unwrap();
        assert_eq!(snapped.cell[0], photo[0].round(), "{snapped:?}");
        assert_eq!(snapped.patch[0]["at"]["rect"][0], serde_json::json!(photo[0].round()));
        let down = guides.iter().find(|g| g[0] == g[2] && (g[0] - photo[0]).abs() <= 0.5);
        assert!(down.is_some_and(|g| g[1] <= photo[1] && g[3] >= snapped.cell[1] + snapped.cell[3]), "{guides:?}");
        // No reach: it stays where the drag left it.
        let (left, _) = s.guided("containers", "card", SnapMode::Free, to, false, 0.0).unwrap().unwrap();
        assert_eq!(left.cell[0], (photo[0] + 3.0).round());
        // On the grid, the tracks alone place it: a box 3 units off its cells lands in them, and
        // its edges meet the grid's other boxes where they stand on the same tracks.
        let nudged = [card[0] + 3.0, card[1], card[2], card[3]];
        let (moved, lines) = s.guided("containers", "card", SnapMode::Move, nudged, false, 6.0).unwrap().unwrap();
        assert_eq!(moved.cell, card, "{moved:?}");
        assert_eq!(moved.patch[0]["at"], serde_json::json!({ "col": [9, 12], "row": [6, 8] }));
        assert!(lines.iter().any(|g| g[1] == g[3] && g[1] == card[1]), "its top meets the board's: {lines:?}");
        // Into a slot or a stack's order, no guides.
        let flow = s.targets("containers", "stat-b").unwrap().cell;
        let (_, none) = s.guided("containers", "stat-b", SnapMode::Order, flow, false, 6.0).unwrap().unwrap();
        assert!(none.is_empty());

        // The card and the board moved together off the grid, 2 units right of where they stand:
        // the box around them goes back onto the canvas's middle and its left margin's edges.
        let both = ["board".to_string(), "card".to_string()];
        let (arranged, lines) = s.together("containers", &both, [2.0, 0.0], true, false, 6.0).unwrap().unwrap();
        let board = s.targets("containers", "board").unwrap().cell;
        assert_eq!(arranged.landed[0].cell[0], board[0], "{arranged:?}");
        assert!(lines.iter().any(|g| g[0] == g[2]), "{lines:?}");
        // Not off the grid, they go by the tracks, and nothing aligns them.
        let (on_grid, _) = s.together("containers", &both, [2.0, 0.0], false, false, 6.0).unwrap().unwrap();
        assert!(on_grid.patch.is_empty(), "two units is no track: {on_grid:?}");
    }

    /// A drag shows its node moved in the frames at rest, from the layout the session keeps,
    /// and nothing is laid out while it moves. Before a drop, the editor hears which states
    /// the patch changes, as the patch itself says once made; a resize previews the frame its
    /// patch makes, and a drop makes it (ADR-0013).
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_shows_its_node_moved_and_a_resize_its_patch() {
        use scaena_ops::inspect::SnapMode;
        let mut s = torture();
        let still = s.frame("containers", f64::INFINITY).unwrap();
        assert!(s.rest.as_ref().is_some_and(|(state, _)| state == "containers"), "laid out once, and kept");
        assert_eq!(s.boxes("containers").unwrap().len(), s.rest.as_ref().unwrap().1.boxes().len());

        s.set_moving(Some((vec!["tally".into()], [30.0, 0.0])));
        let moved = s.frame("containers", f64::INFINITY).unwrap();
        assert_ne!(moved, still);
        assert!(s.rest.as_ref().is_some_and(|(state, _)| state == "containers"));
        s.set_moving(None);
        assert_eq!(s.frame("containers", f64::INFINITY).unwrap(), still);

        // Which states a move changes, said before it is made, and by the patch once made.
        let found = s.targets("containers", "tally").unwrap().clone();
        let (cell, pitch) = (found.cell, found.columns[1][0] - found.columns[0][0]);
        let to = [cell[0] + pitch, cell[1], cell[2], cell[3]];
        let snapped = s.snap("containers", "tally", SnapMode::Move, to, false).unwrap().unwrap();
        let reach = s.reach(&snapped.patch).unwrap();
        assert!(reach.contains(&"containers".to_string()), "{reach:?}");
        let by = assistant::Caller { author: "user", at: None };
        let dry = s.tool("deck_patch", serde_json::json!({ "ops": snapped.patch, "dry_run": true }), by).unwrap();
        let said: serde_json::Value = serde_json::from_str(&dry.result).unwrap();
        assert_eq!(said["states"], serde_json::json!(reach));
        // Kept to the state, it changes no state it did not.
        let forked = s.snap("containers", "tally", SnapMode::Move, to, true).unwrap().unwrap();
        assert_eq!(forked.patch[0]["fork"], true);
        let kept = s.reach(&forked.patch).unwrap();
        assert!(kept.contains(&"containers".to_string()) && kept.iter().all(|state| reach.contains(state)));

        // A resize, previewed: the frame its patch makes, with nothing made until it is. The
        // board's areas fill it, so a narrower board draws them narrower.
        let board = s.targets("containers", "board").unwrap().cell;
        let narrower = [board[0], board[1], board[2] - pitch, board[3]];
        let resize = s.snap("containers", "board", SnapMode::Resize, narrower, false).unwrap().unwrap();
        assert!(!resize.patch.is_empty());
        s.preview(Some(&resize.patch)).unwrap();
        let previewed = s.frame("containers", f64::INFINITY).unwrap();
        assert_ne!(previewed, still);
        s.preview(None).unwrap();
        assert_eq!(s.frame("containers", f64::INFINITY).unwrap(), still);
        s.preview(Some(&resize.patch)).unwrap();
        s.set_moving(Some((vec!["tally".into()], [30.0, 0.0])));
        s.tool("deck_patch", serde_json::json!({ "ops": resize.patch }), by).unwrap();
        assert!(s.moving.is_none() && s.previewing.is_none(), "the deck changed: the drag is over");
        assert_eq!(s.frame("containers", f64::INFINITY).unwrap(), previewed);
    }

    /// Several nodes at once (PLAN 2.42): a drag of two draws both moved, over the rest, and
    /// `arranging` gives one patch that puts them in place, written where each placement
    /// lives: moved together, aligned, or ordered by `z`. Children of two containers, or of a
    /// stack, are an error that says why.
    #[cfg(feature = "editor")]
    #[test]
    fn several_nodes_move_align_and_order_at_once() {
        use scaena_ops::arrange::{Align, How, Order};
        let mut s = torture();
        let still = s.frame("containers", f64::INFINITY).unwrap();
        s.set_moving(Some((vec!["tally".into()], [0.0, -114.0])));
        let one = s.frame("containers", f64::INFINITY).unwrap();
        s.set_moving(Some((vec!["tally".into(), "card".into()], [0.0, -114.0])));
        let two = s.frame("containers", f64::INFINITY).unwrap();
        assert!(two != one && two != still, "both move, not one");
        s.set_moving(None);

        let nodes = ["tally".to_string(), "card".to_string()];
        let up = s.arranging("containers", &nodes, How::Together { by: [0.0, -114.0], free: false }, false).unwrap();
        let up = up.expect("the grid moves them");
        assert_eq!(up.landed.iter().map(|l| l.node.as_str()).collect::<Vec<_>>(), ["tally", "card"]);
        assert_eq!(up.patch.len(), 2, "{:?}", up.patch);
        let left = s.arranging("containers", &nodes, How::Align(Align::Left), false).unwrap().unwrap();
        assert_eq!(
            left.patch,
            [
                serde_json::json!({ "op": "place", "node": "card", "at": { "col": [1, 4], "row": [6, 8] }, "state": "containers" })
            ]
        );
        let front =
            s.arranging("containers", &["card-photo".into()], How::Order(Order::Front), false).unwrap().unwrap();
        assert_eq!(front.patch[0]["prop"], "z");

        // Made, the card stands at the tally's left edge.
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": left.patch }), by).unwrap();
        assert!(s.targets.is_empty(), "the deck changed, and with it where things stand");
        let card = s.targets("containers", "card").unwrap().cell[0];
        assert_eq!(card, s.targets("containers", "tally").unwrap().cell[0]);

        let two_holders = ["tally".to_string(), "card-photo".to_string()];
        let e = s.arranging("containers", &two_holders, How::Align(Align::Left), false).unwrap_err().to_string();
        assert!(e.contains("arrange what one container holds"), "{e}");
        let stacked = ["stat-a".to_string(), "stat-b".to_string()];
        let e = s.arranging("containers", &stacked, How::Align(Align::Top), false).unwrap_err().to_string();
        assert!(e.contains("the stack `stats`"), "{e}");
    }

    /// A node listed before or after another (PLAN 2.50), as the layers panel drops it: by `z`
    /// in a frame, by the order it lays them out in a stack; into another container, or onto
    /// the canvas, placed as that one places what it holds. Each patch made, the layers list it
    /// there.
    #[cfg(feature = "editor")]
    #[test]
    fn a_node_listed_before_another_goes_there_in_the_layers() {
        use scaena_ops::arrange::How;
        let mut s = torture();
        let next = |to: &str, after: bool| How::Next { to: to.into(), after };
        let held = |s: &Session, node: &str| {
            let layers = s.layers("containers").unwrap();
            let layer = layers.iter().find(|l| l.node == node).unwrap().clone();
            layer.children.into_iter().map(|l| l.node).collect::<Vec<_>>()
        };
        let by = || assistant::Caller { author: "user", at: None };
        assert_eq!(held(&s, "card"), ["card-tag-label", "card-tag", "card-photo"]);
        // A frame's, by `z`: the photo goes over the tag's label.
        let over =
            s.arranging("containers", &["card-photo".into()], next("card-tag-label", false), false).unwrap().unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": over.patch }), by()).unwrap();
        assert_eq!(held(&s, "card"), ["card-photo", "card-tag-label", "card-tag"]);
        // A stack's, by its order: the last stat goes first.
        let first = s.arranging("containers", &["stat-c".into()], next("stat-a", false), false).unwrap().unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": first.patch }), by()).unwrap();
        assert_eq!(held(&s, "stats"), ["stat-c", "stat-a", "stat-b"]);
        // Where it is already, nothing to make.
        let there = s.arranging("containers", &["stat-a".into()], next("stat-c", true), false).unwrap().unwrap();
        assert!(there.patch.is_empty(), "{:?}", there.patch);
        // Before a child of another container: into that one, placed as it places what it
        // holds, just over it (`place` with `parent`).
        let card =
            s.arranging("containers", &["stat-a-label".into()], next("card-tag", false), false).unwrap().unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": card.patch }), by()).unwrap();
        assert_eq!(held(&s, "card"), ["card-photo", "card-tag-label", "stat-a-label", "card-tag"]);
        assert_eq!(held(&s, "stats"), ["stat-c", "stat-a", "stat-b"], "the stat keeps its figure");
        // Into a group, first among what it holds; then out again onto the canvas, just over it.
        let into = How::Into { holder: "marks".into() };
        let group = s.arranging("containers", &["tally".into()], into, false).unwrap().unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": group.patch }), by()).unwrap();
        assert_eq!(held(&s, "marks"), ["tally", "marks-dot", "marks-ring"]);
        let out = s.arranging("containers", &["tally".into()], next("marks", false), false).unwrap().unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": out.patch }), by()).unwrap();
        let roots: Vec<String> = s.layers("containers").unwrap().into_iter().map(|l| l.node).collect();
        let at = |node: &str| roots.iter().position(|r| r == node).unwrap();
        assert_eq!(at("tally") + 1, at("marks"), "{roots:?}");
        assert_eq!(held(&s, "marks"), ["marks-dot", "marks-ring"]);
        // Into what it holds, refused with why.
        let e = s.arranging("containers", &["stats".into()], How::Into { holder: "stat-a".into() }, false);
        let e = e.unwrap_err().to_string();
        assert!(e.contains("a node goes into nothing it holds"), "{e}");
    }

    /// A burst of typing that takes a headline away from its beat's claim is reported once it
    /// ends, against the source as it began, with the patch that restates the claim; a keystroke
    /// within it is no report of its own (lift-up FUNC-2).
    #[cfg(feature = "editor")]
    #[test]
    fn a_typed_headline_that_leaves_its_claim_is_reported_once() {
        let mut s = revenue();
        let begun = s.source();
        assert!(s.compile(&begun).valid);
        for (from, to, text) in [(8, 15, "t"), (9, 9, "ripled")] {
            let op = serde_json::json!([{ "op": "replace_text", "node": "title", "state": "revenue", "from": from, "to": to, "text": text }]);
            assert!(s.typed(&op, None).unwrap());
        }
        let found = s.restated(&begun);
        assert_eq!(found.len(), 1, "one beat, for the whole burst: {found:?}");
        assert_eq!((found[0].beat.as_str(), found[0].says.as_deref()), ("doubled", Some("Revenue tripled")));
        assert_eq!(found[0].path, "/spine/sections/1/beats/0/claim");
        // Against the source the burst left, nothing more is stale; and a source that makes no deck
        // reports nothing.
        assert!(s.restated(&s.source()).is_empty());
        assert!(s.restated("not a deck").is_empty());
        // The fix restates it as a patch, which leaves nothing stale behind it.
        let fix = serde_json::Value::Array(found[0].fix.clone());
        let before = s.source();
        let by = assistant::Caller { author: "user", at: None };
        let called = s.tool("deck_patch", serde_json::json!({ "ops": fix }), by).unwrap();
        assert!(called.edited, "{}", called.result);
        assert!(!called.result.contains("\"restated\""), "{}", called.result);
        assert!(s.restated(&before).is_empty());
        assert_eq!(s.deck.spine.as_ref().unwrap().sections[1].beats[0].claim, "Revenue tripled");
    }

    /// Text on the canvas (ADR-0013, PLAN 2.32): where a caret stands in a text, from the
    /// layout the frames at rest draw; and typing, a `replace_text` written where the text
    /// lives, which the next frame shows. A keystroke the deck cannot take says why.
    #[cfg(feature = "editor")]
    #[test]
    fn typing_on_the_canvas_writes_where_the_text_lives() {
        let mut s = revenue();
        let before = s.frame("revenue", f64::INFINITY).unwrap();
        let carets = s.carets("revenue", "title").unwrap().unwrap();
        assert_eq!(carets.text, "Revenue doubled", "as `revenue` shows it");
        assert!(s.rest.as_ref().is_some_and(|(state, _)| state == "revenue"), "from the layout kept at rest");
        assert!(s.carets("revenue", "rev").unwrap().is_none(), "a chart is no text");

        let ops = serde_json::json!([
            { "op": "replace_text", "node": "title", "state": "revenue", "from": 8, "to": 15, "text": "tripled" }
        ]);
        assert!(s.typed(&ops, None).unwrap());
        let deck = s.deck.to_value().unwrap();
        assert_eq!(deck["states"][1]["props"]["title"]["text"], "Revenue tripled", "where `revenue` sets it");
        assert_eq!(deck["nodes"]["title"]["text"], "Q3 Review");
        assert_eq!(s.carets("revenue", "title").unwrap().unwrap().text, "Revenue tripled");
        assert_ne!(s.frame("revenue", f64::INFINITY).unwrap(), before, "the frame shows it");

        let past = serde_json::json!([{ "op": "replace_text", "node": "title", "state": "revenue", "from": 99, "to": 99, "text": "!" }]);
        let e = s.typed(&past, None).unwrap_err();
        assert!(e.to_string().contains("15 characters"), "{e}");
    }

    /// A quoted figure typed over (dogfood-5 item 13): one the words still say keeps its quote,
    /// and one changed is told, by its source and column, as quoting its data no more.
    #[cfg(feature = "editor")]
    #[test]
    fn a_figure_typed_over_says_what_it_quotes_no_more() {
        let mut s = revenue();
        let quote = serde_json::json!({ "data": "@q3", "row": { "quarter": "2026-Q3", "product": "Pro" }, "column": "revenue", "format": "$.1f" });
        let style = serde_json::json!([{ "op": "style_text", "node": "title", "state": "revenue", "from": 8, "to": 15, "look": { "quote": quote } }]);
        assert!(s.typed(&style, None).unwrap());
        assert!(s.unquoted().is_empty(), "a look given unquotes nothing");
        let over = |s: &mut Session, text: &str| {
            let ops = serde_json::json!([{ "op": "replace_text", "node": "title", "state": "revenue", "from": 8, "to": 13, "text": text }]);
            assert!(s.typed(&ops, None).unwrap());
        };
        over(&mut s, "about $19.4");
        assert!(s.unquoted().is_empty(), "the words still say it: {:?}", s.unquoted());
        let figure = "$19.4";
        let from = "Revenue about ".chars().count();
        let ops = serde_json::json!([{ "op": "replace_text", "node": "title", "state": "revenue", "from": from, "to": from + 5, "text": "$19.5" }]);
        assert!(s.typed(&ops, None).unwrap());
        assert_eq!(
            s.unquoted(),
            [Unquoted { node: "title".into(), figure: figure.into(), data: "q3".into(), column: "revenue".into() }]
        );
        // The next key, in what is words now, unquotes nothing more.
        let ops = serde_json::json!([{ "op": "replace_text", "node": "title", "state": "revenue", "from": from + 5, "to": from + 5, "text": "!" }]);
        assert!(s.typed(&ops, None).unwrap());
        assert!(s.unquoted().is_empty());
    }

    /// A text on the grid typed past the foot of its cells grows down the grid to hold its
    /// lines, in the same change, as a presentation app's text box grows (PLAN 2.32): its place
    /// and width kept, and nothing left for lint E100 to find.
    #[cfg(feature = "editor")]
    #[test]
    fn a_text_typed_past_its_cells_grows_to_hold_its_lines() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let n = s.inserts().iter().position(|i| i.label == "Text · body").unwrap();
        // Over the title, with the rows down to it for the text to grow into.
        let added = s.inserting("close", n, [960.0, 120.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let id = added.id.clone();
        let stands = |s: &mut Session| s.boxes("close").unwrap().into_iter().find(|b| b.node == id).unwrap().rect;
        let before = stands(&mut s);
        let written = s.carets("close", &id).unwrap().unwrap().text.chars().count();
        let lines = "Three trails surveyed\nTwo need new bridges\nOne closes for winter\nThe fourth comes next year";
        let ops = serde_json::json!([
            { "op": "replace_text", "node": id, "state": "close", "from": 0, "to": written, "text": lines }
        ]);
        assert!(s.typed(&ops, None).unwrap());
        let after = stands(&mut s);
        assert_eq!(after[..3], before[..3], "its place and its width kept");
        assert!(after[3] > before[3], "{before:?} grown to {after:?}");
        let linted = s.tool("deck_lint", serde_json::json!({}), by).unwrap();
        assert!(!linted.result.contains(&format!("text `{id}` does not fit")), "{}", linted.result);
        assert_eq!(s.carets("close", &id).unwrap().unwrap().text, lines);
    }

    /// Insert's text in the role the theme keeps for code is code (PLAN 2.132, ADR-0029): in no
    /// language until one is named, and set in that role; no other text Insert offers is code.
    /// Each kind of code token as the theme draws it (PLAN 2.144): derived where the theme names
    /// none, the theme's where it names one, and moved where that does not read on the surface.
    #[cfg(feature = "editor")]
    #[test]
    fn code_colors_say_how_each_kind_is_drawn() {
        let mut s = revenue();
        let colors = s.code_colors().unwrap();
        let kinds: Vec<&str> = colors.iter().map(|c| c.kind.as_str()).collect();
        assert_eq!(kinds, scaena_core::code::Class::KINDS.map(|c| c.name()));
        assert_eq!((colors[0].said.as_str(), colors[6].said.as_str()), ("Keywords", "Comments"));
        assert!(colors.iter().all(|c| c.named.is_none() && !c.moved && c.drawn.len() == 7), "{colors:?}");
        // Dusk is dark: its surface, named for strings, cannot read on itself, and is moved.
        let syntax = serde_json::json!({ "keyword": { "color": "accent" }, "string": { "color": "surface" } });
        let ops = serde_json::json!([{ "op": "add", "path": "/code", "value": { "syntax": syntax } }]);
        let by = assistant::Caller { author: "user", at: None };
        s.tool("theme_edit", serde_json::json!({ "ops": ops }), by).unwrap();
        let colors = s.code_colors().unwrap();
        assert_eq!(colors[0].named.as_deref(), Some("accent"));
        let string = colors.iter().find(|c| c.kind == "string").unwrap();
        assert_eq!(string.named.as_deref(), Some("surface"));
        assert!(string.moved, "{string:?}");
        assert!(colors.iter().filter(|c| c.named.is_none()).all(|c| !c.moved));
    }

    #[cfg(feature = "editor")]
    #[test]
    fn inserted_code_is_code_in_the_themes_code_role() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let inserts = s.inserts();
        let code = inserts.iter().position(|i| i.label == "Text · code").expect("Dusk keeps a code role");
        assert_eq!(inserts[code].node["code"], serde_json::json!({ "language": "plain" }));
        assert!(inserts.iter().filter(|i| i.label != "Text · code").all(|i| i.node.get("code").is_none()));
        let added = s.inserting("close", code, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let props = &s.deck().nodes[&added.id].props;
        assert_eq!(props.get("role"), Some(&serde_json::json!("code")));
        assert_eq!(props.get("code"), Some(&serde_json::json!({ "language": "plain" })));
    }

    /// Code pasted is a code text in its language, tidied and sized to its lines; Copy Code gives
    /// its words back; and its box says its language, which its chip shows (PLAN 2.133).
    #[cfg(feature = "editor")]
    #[test]
    fn pasted_code_is_a_code_text_sized_to_its_lines() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let source = "\tfn main() {\r\n\t    println!(\"hi\");\r\n\t}\r\n";
        let hints = scaena_ops::clipboard::Hints { file: Some("main.rs".into()), ..Default::default() };
        let clip = scaena_ops::clipboard::of_text(&s.deck, &s.theme, source, &hints).unwrap();
        let pasted = s.pasting(&clip, "close", [960.0, 540.0]).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by()).unwrap();
        let props = &s.deck().nodes[&pasted.id].props;
        assert_eq!(props.get("code"), Some(&serde_json::json!({ "language": "rust" })));
        assert_eq!(props.get("text"), Some(&serde_json::json!("fn main() {\n    println!(\"hi\");\n}")));
        // Three lines in a box no taller than they need, and no shorter than a twelfth of the canvas.
        let [_, _, _, h] = pasted.cell;
        assert!(h <= 1080.0 / 4.0, "{:?}", pasted.cell);
        assert_eq!(s.code_words("close", &pasted.id).unwrap(), "fn main() {\n    println!(\"hi\");\n}");
        assert!(s.code_words("close", "title").is_err(), "a text that is no code");
        let chip = s.boxes_json("close").unwrap().into_iter().find(|b| b["node"] == pasted.id.as_str()).unwrap();
        assert_eq!(chip["code"], serde_json::json!({ "language": "rust", "said": "Rust" }));
        // Prose pastes as words, and Paste as Text pastes code as words too.
        let prose =
            scaena_ops::clipboard::of_text(&s.deck, &s.theme, "Margins held through the quarter.", &Default::default());
        assert!(prose.unwrap().nodes.values().all(|n| n.get("code").is_none()));
        let plain = scaena_ops::clipboard::Hints { plain: true, ..Default::default() };
        let words = scaena_ops::clipboard::of_text(&s.deck, &s.theme, source, &plain).unwrap();
        assert!(words.nodes.values().all(|n| n.get("code").is_none() && n["role"] == "body"));
        assert_eq!(s.tidied("\t\tx = 1\n\t\ty = 2\n", "python"), "x = 1\ny = 2");
    }

    /// Code pasted over the whole of a Plain Text block takes the language it reads as, in the same
    /// run of typing, and still grows (PLAN 2.133).
    #[cfg(feature = "editor")]
    #[test]
    fn a_plain_text_block_takes_its_pastes_language() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let code = s.inserts().iter().position(|i| i.label == "Text · code").unwrap();
        let added = s.inserting("close", code, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let typed_over = s.code_words("close", &added.id).unwrap().chars().count();
        let python = "import sys\n\ndef main(argv):\n    for arg in argv[1:]:\n        print(arg)\n    return 0\n";
        let ops = serde_json::json!([{ "op": "replace_text", "node": added.id, "state": "close", "from": 0, "to": typed_over, "text": python }]);
        assert!(s.typed(&ops, None).unwrap());
        let props = &s.deck().nodes[&added.id].props;
        assert_eq!(props.get("code"), Some(&serde_json::json!({ "language": "python" })));
        assert_eq!(s.code_words("close", &added.id).unwrap(), python);
        // A paste over part of it, or over a block in a language, names none.
        let ops = serde_json::json!([{ "op": "replace_text", "node": added.id, "state": "close", "from": 0, "to": 6, "text": "SELECT" }]);
        assert!(s.typed(&ops, None).unwrap());
        assert_eq!(s.deck().nodes[&added.id].props.get("code"), Some(&serde_json::json!({ "language": "python" })));
    }

    /// Characters selected on the canvas take a look (PLAN 2.38): ⌘B's from the weight the
    /// engine sets them in, and the inspector's from the run of the first of them.
    #[cfg(feature = "editor")]
    #[test]
    fn characters_selected_take_a_look_where_the_text_lives() {
        let mut s = revenue();
        let before = s.frame("revenue", f64::INFINITY).unwrap();
        // Dusk's headline is 550, short of bold: ⌘B makes "doubled" bold. Its display is 600,
        // bold itself, so ⌘B on the intro's title takes it to 400.
        assert_eq!(s.bolding("revenue", "title", 8, 15).unwrap(), serde_json::json!({ "style/weight": 700 }));
        assert_eq!(s.bolding("intro", "title", 0, 2).unwrap(), serde_json::json!({ "style/weight": 400 }));
        let look = serde_json::json!({ "style/weight": 700, "style/color": "accent" });
        let ops = serde_json::json!([{ "op": "style_text", "node": "title", "state": "revenue", "from": 8, "to": 15, "look": look }]);
        assert!(s.typed(&ops, None).unwrap());
        assert_eq!(
            s.deck.to_value().unwrap()["states"][1]["props"]["title"]["runs"],
            serde_json::json!([{ "text": "Revenue " }, { "text": "doubled", "style": { "weight": 700, "color": "accent" } }])
        );
        assert_ne!(s.frame("revenue", f64::INFINITY).unwrap(), before, "the frame shows it");
        assert_eq!(s.carets("revenue", "title").unwrap().unwrap().text, "Revenue doubled");
        // Bold now by a weight of its own: ⌘B takes that away.
        assert_eq!(s.bolding("revenue", "title", 8, 15).unwrap(), serde_json::json!({ "style/weight": null }));
        let offered = s.character_choices("revenue", "title", 10, 12).unwrap();
        let value = |prop: &str| offered.fields.iter().find(|f| f.prop == prop).and_then(|f| f.value.clone());
        assert_eq!((value("style/weight"), value("style/color")), (Some(700.into()), Some("accent".into())));
        assert!(s.bolding("revenue", "rev", 0, 1).is_err(), "a chart is no text");
    }

    /// The carets say where a text's links go from (PLAN 2.70): each stretch of characters a
    /// link goes from, and where to, which ⌘K shows in its field so the link is read and kept.
    #[cfg(feature = "editor")]
    #[test]
    fn the_carets_say_where_each_link_goes_from() {
        let mut s = revenue();
        assert_eq!(s.carets_json("revenue", "title").unwrap()["links"], serde_json::json!([]), "no link yet");
        let link = serde_json::json!({ "link": { "href": "https://example.com/q3" } });
        let ops = serde_json::json!([{ "op": "style_text", "node": "title", "state": "revenue", "from": 8, "to": 15, "look": link }]);
        assert!(s.typed(&ops, None).unwrap());
        let to = serde_json::json!({ "link": { "state": "intro" } });
        let ops = serde_json::json!([{ "op": "style_text", "node": "title", "state": "revenue", "from": 0, "to": 3, "look": to }]);
        assert!(s.typed(&ops, None).unwrap());
        assert_eq!(
            s.carets_json("revenue", "title").unwrap()["links"],
            serde_json::json!([[0, 3, { "state": "intro" }], [8, 15, { "href": "https://example.com/q3" }]]),
            "UTF-16 offsets, as a page counts them"
        );
    }

    /// A theme chosen in the editor (PLAN 2.39): one that ships, which the page carries, or one
    /// the bundle holds, re-themes the deck by `user`, and frames are drawn in it; one that
    /// would leave the deck invalid is refused, with why, and the deck keeps its theme. A
    /// theme named in an edit of the source is drawn in too.
    #[cfg(feature = "editor")]
    #[test]
    fn a_theme_chosen_in_the_editor_re_themes_the_deck_or_says_why_not() {
        let mut s = revenue();
        let dir = "../../docs/examples";
        let before = s.frame("revenue", f64::INFINITY).unwrap();
        let theme = |deck: &Deck| deck.theme.clone().and_then(|t| t.as_str().map(String::from));

        let daybreak = std::fs::read_to_string(format!("{dir}/authorability/themes/daybreak.theme.json")).unwrap();
        let themed = s.retheme("themes/daybreak.theme.json", Some(&daybreak), BTreeMap::new(), None).unwrap();
        assert!(themed.applied && !themed.refused, "{themed:?}");
        assert_eq!(theme(&s.deck).as_deref(), Some("themes/daybreak.theme.json"));
        assert_eq!(s.files.get("themes/daybreak.theme.json").map(Vec::as_slice), Some(daybreak.as_bytes()));
        assert_eq!(s.theme.name, "Daybreak");
        let day = s.frame("revenue", f64::INFINITY).unwrap();
        assert_ne!(day, before, "drawn in Daybreak");
        assert_eq!(s.themes().1, ["themes/daybreak.theme.json", "themes/dusk.theme.json"]);
        assert!(s.retheme("themes/daybreak.theme.json", None, BTreeMap::new(), None).is_err(), "in it already");

        // Back to the bundle's own: drawn as it was.
        s.retheme("themes/dusk.theme.json", None, BTreeMap::new(), None).unwrap();
        assert_eq!(s.theme.name, "Dusk");
        assert_eq!(s.frame("revenue", f64::INFINITY).unwrap(), before);

        // A theme that lacks a role the deck uses is refused, and says so.
        let mut thin: serde_json::Value = serde_json::from_slice(&s.files["themes/dusk.theme.json"]).unwrap();
        thin["type"]["roles"].as_object_mut().unwrap().remove("display");
        let thin = thin.to_string();
        let themed = s.retheme("themes/dusk.theme.json", Some(&thin), BTreeMap::new(), None).unwrap();
        assert!(themed.refused && !themed.applied);
        assert_eq!(themed.theme, "themes/dusk-2.theme.json", "the bundle's own Dusk is kept");
        assert!(themed.added.iter().any(|f| f.code == "E102" && f.message.contains("display")), "{:?}", themed.added);
        assert_eq!(theme(&s.deck).as_deref(), Some("themes/dusk.theme.json"));
        assert!(!s.files.contains_key("themes/dusk-2.theme.json"), "nothing written");

        // The theme a source names, once compiled.
        let source = s.source().replace("themes/dusk.theme.json", "themes/daybreak.theme.json");
        assert!(s.compile(&source).valid);
        assert_eq!(s.theme.name, "Daybreak");
        assert_eq!(s.frame("revenue", f64::INFINITY).unwrap(), day);
    }

    /// A theme chosen in the editor recolors each text it would leave too faint to read where it
    /// stands (PLAN 2.82): on the trails example, Daybreak sets the storm slide's words dark on
    /// its dark photo, so the re-theme sets each in Daybreak's color that reads there, in the
    /// one write the page's undo takes back.
    #[cfg(feature = "editor")]
    #[test]
    fn a_theme_chosen_in_the_editor_recolors_what_it_would_leave_too_faint() {
        let mut s = trails();
        let before = s.deck.to_value().unwrap();
        let daybreak = std::fs::read_to_string("../../docs/examples/authorability/themes/daybreak.theme.json").unwrap();
        let themed = s.retheme("themes/daybreak.theme.json", Some(&daybreak), BTreeMap::new(), None).unwrap();
        assert!(themed.applied && !themed.refused, "{themed:?}");
        let recolored: Vec<_> = themed.recolored.iter().filter_map(|f| f.node.as_deref()).collect();
        assert_eq!(recolored, ["storm-note", "storm-title"], "{:?}", themed.recolored);
        assert!(themed.added.iter().all(|f| !matches!(f.code.as_str(), "E110" | "E111")), "{:?}", themed.added);
        let after = s.deck.to_value().unwrap();
        for node in recolored {
            let color = after["nodes"][node]["style"]["color"].as_str();
            assert!(color.is_some_and(|c| !c.starts_with('#')), "{node} takes a color of the theme: {color:?}");
            assert_ne!(after["nodes"][node], before["nodes"][node]);
        }
    }

    /// A page reads a caret from the deck its source says (PLAN 2.32): the session says
    /// whether that deck is the one shown, so the page compiles the source first when it is not.
    #[test]
    fn the_session_says_whether_the_deck_shown_is_compiled_from_a_source() {
        let mut s = revenue();
        let source = s.source();
        assert!(!s.compiled_from(&source), "nothing is compiled yet");
        assert!(s.compile(&source).valid);
        assert!(s.compiled_from(&source));
        assert!(!s.compiled_from(&source.replace("Revenue doubled", "Revenue tripled")));

        let ops = serde_json::json!([
            { "op": "replace_text", "node": "title", "state": "revenue", "from": 0, "to": 0, "text": "Net " }
        ]);
        assert!(s.typed(&ops, None).unwrap());
        assert!(!s.compiled_from(&source), "typing wrote over it");
        let typed = s.source();
        assert!(s.compile(&typed).valid);
        assert!(s.compiled_from(&typed));

        // A source that compiles but does not validate leaves the deck shown as it was.
        let invalid = typed.replacen("role:display", "role:nowhere", 1);
        assert!(!s.compile(&invalid).valid);
        assert!(!s.compiled_from(&invalid));
        assert!(!s.compiled_from(&typed), "the deck shown is from it, but it is not the source compiled last");
    }

    /// Insert in a format shown (PLAN 2.106, SPEC §3.4): a star, an up arrow, and a rectangle
    /// start in the box their shapes take on the canvas the format lays out, as on the deck's own.
    #[cfg(feature = "editor")]
    #[test]
    fn a_shape_inserted_in_a_format_shown_starts_in_the_box_its_shape_takes() {
        let mut s = revenue();
        s.set_format(Some("9:16")).unwrap();
        for (label, aspect) in [("Shape · star", 1.0515), ("Shape · up-arrow", 0.625), ("Shape · rect", 1.0)] {
            let n = s.inserts().iter().position(|i| i.label == label).unwrap();
            let [_, _, w, h] = s.inserting("revenue", n, [540.0, 960.0], None).unwrap().cell;
            let off = w / h / aspect;
            assert!(off > 0.75 && off < 1.35, "{label}: {w} × {h}, {} wide over tall", w / h);
        }
    }

    /// Words in a shape (PLAN 2.108): a star inserted takes words; the patch that gives it some adds
    /// an empty text that stands inside it, which its box names, the layers list under it, and
    /// what is written there draws there.
    #[cfg(feature = "editor")]
    #[test]
    fn a_shape_is_given_words_that_stand_inside_it() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let n = s.inserts().iter().position(|i| i.label == "Shape · star").unwrap();
        let star = s.inserting("revenue", n, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": star.patch }), by()).unwrap();
        let shape = |s: &mut Session| {
            s.boxes_json("revenue").unwrap().into_iter().find(|b| b["node"] == star.id.as_str()).unwrap()
        };
        assert_eq!(shape(&mut s)["takesWords"], true);
        assert!(shape(&mut s).get("words").is_none());
        let given = s.wording("revenue", &star.id).unwrap();
        assert_eq!(given.id, format!("{}-words", star.id));
        s.tool("deck_patch", serde_json::json!({ "ops": given.patch }), by()).unwrap();
        let path = format!("/nodes/{}/text", given.id);
        let write = serde_json::json!([{ "op": "replace", "path": path, "value": "Ship it" }]);
        s.tool("deck_patch", serde_json::json!({ "ops": write }), by()).unwrap();
        assert_eq!(shape(&mut s)["words"], given.id.as_str());
        let boxes = s.boxes("revenue").unwrap();
        let outer = boxes.iter().find(|b| b.node == star.id).unwrap().rect;
        let inner = boxes.iter().find(|b| b.node == given.id).unwrap().rect;
        let within = inner[0] > outer[0] && inner[1] > outer[1];
        assert!(within && inner[0] + inner[2] < outer[0] + outer[2] && inner[1] + inner[3] < outer[1] + outer[3]);
        // The words draw there, and the layers list them under the star.
        let hits = s.hit("revenue", [inner[0] + inner[2] / 2.0, inner[1] + inner[3] / 2.0]).unwrap();
        assert_eq!(hits.first().map(|h| h.node.as_str()), Some(given.id.as_str()));
        let layers = s.layers("revenue").unwrap();
        let held = layers.iter().find(|l| l.node == star.id).unwrap();
        assert_eq!(held.children.iter().map(|l| l.node.as_str()).collect::<Vec<_>>(), [given.id.as_str()]);
        // A shape holding words is given them back, nothing added.
        assert!(s.wording("revenue", &star.id).unwrap().patch.is_empty());
        // A copy of the star copies its words, which the copy places.
        let copy = s.duplicating("revenue", &star.id).unwrap();
        let words = copy.patch.iter().find(|op| op["op"] == "add_node" && op["node"]["type"] == "text");
        assert_eq!(
            words.map(|op| op["node"]["at"]["parent"].clone()),
            Some(serde_json::json!(copy.id)),
            "{:?}",
            copy.patch
        );
    }

    /// The pen (PLAN 2.114): a stroke across the revenue example's chart slide is a new drawing
    /// where it was drawn, a path shape on its own view in the theme's accent, round at its ends; a
    /// second stroke joins it, one more curve of its path, its box grown to take it in and what it
    /// drew first where it was; moved, a third still lands where it is drawn; a stroke onto what is
    /// no drawing starts another; a press alone is a dot; and a stroke of no point is refused.
    #[cfg(feature = "editor")]
    #[test]
    fn a_stroke_of_the_pen_is_a_drawing_that_later_strokes_join() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let rect = |s: &mut Session, node: &str| -> [f32; 4] {
            let boxes = s.boxes_json("revenue").unwrap();
            let b = boxes.iter().find(|b| b["node"] == node).unwrap_or_else(|| panic!("no box of `{node}`"));
            serde_json::from_value(b["rect"].clone()).unwrap()
        };
        let wave: Vec<[f32; 2]> =
            (0..=40).map(|i| [200.0 + i as f32 * 10.0, 700.0 + 40.0 * (i as f32 / 4.0).sin()]).collect();
        let first = s.inking("revenue", &wave, None).unwrap();
        assert_eq!(first.id, "drawing");
        let node = &first.patch[0]["node"];
        assert_eq!((node["type"].as_str(), node["kind"].as_str()), (Some("shape"), Some("path")), "{node}");
        assert_eq!(node["stroke"]["paint"], "accent");
        assert_eq!((node["stroke"]["cap"].as_str(), node["stroke"]["join"].as_str()), (Some("round"), Some("round")));
        assert!(node.get("fill").is_none(), "ink is unfilled: {node}");
        s.tool("deck_patch", serde_json::json!({ "ops": first.patch }), by()).unwrap();
        let drawn = rect(&mut s, "drawing");
        // Its box takes in the stroke and its width, and little more.
        assert!(drawn[0] <= 198.0 && drawn[0] >= 190.0 && drawn[0] + drawn[2] >= 602.0, "{drawn:?}");
        assert!(drawn[1] <= 660.0 && drawn[1] + drawn[3] >= 740.0 && drawn[3] < 100.0, "{drawn:?}");
        // A second stroke joins it.
        let line: Vec<[f32; 2]> = (0..=10).map(|i| [300.0 + i as f32 * 20.0, 900.0]).collect();
        let second = s.inking("revenue", &line, Some("drawing")).unwrap();
        assert_eq!(second.id, "drawing");
        let ops: Vec<&str> = second.patch.iter().filter_map(|op| op["op"].as_str()).collect();
        assert_eq!(ops, ["replace", "replace", "place"], "{:?}", second.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": second.patch }), by()).unwrap();
        let grown = rect(&mut s, "drawing");
        assert_eq!((grown[0], grown[1]), (drawn[0], drawn[1]), "what it drew first stays where it was");
        assert!(grown[1] + grown[3] >= 902.0, "{grown:?}");
        let path = s.deck.nodes["drawing"].props["path"].as_str().unwrap().to_string();
        assert_eq!(path.matches('M').count(), 2, "{path}");
        // Moved, a stroke still lands where it is drawn.
        let at = s.targets("revenue", "drawing").unwrap().clone();
        let moved =
            at.snap(scaena_engine::geometry::Snap::Free, [grown[0] + 100.0, grown[1], grown[2], grown[3]]).unwrap();
        let place: Vec<serde_json::Value> =
            moved.ops(Some("revenue"), false).iter().map(|op| serde_json::to_value(op).unwrap()).collect();
        s.tool("deck_patch", serde_json::json!({ "ops": place }), by()).unwrap();
        let dot = [[1500.0, 200.0]];
        let third = s.inking("revenue", &dot, Some("drawing")).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": third.patch }), by()).unwrap();
        let last = rect(&mut s, "drawing");
        assert_eq!(last[0], grown[0] + 100.0, "what it drew stays where it was moved to: {last:?}");
        assert!(last[1] <= 198.0 && last[0] + last[2] >= 1502.0, "the dot is drawn where it was pressed: {last:?}");
        // Onto what is no drawing, a stroke starts another.
        let other = s.inking("revenue", &line, Some("title")).unwrap();
        assert_eq!(other.id, "drawing-2");
        assert!(s.inking("revenue", &[], None).is_err(), "a stroke of no point");
        // Locked while the pen is up, it takes no stroke: the stroke starts another (PLAN 2.95).
        let lock = serde_json::json!([{ "op": "add", "path": "/nodes/drawing/locked", "value": true }]);
        s.tool("deck_patch", serde_json::json!({ "ops": lock }), by()).unwrap();
        let path = s.deck.nodes["drawing"].props["path"].clone();
        let onto_locked = s.inking("revenue", &line, Some("drawing")).unwrap();
        assert_eq!(onto_locked.id, "drawing-2", "{:?}", onto_locked.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": onto_locked.patch }), by()).unwrap();
        assert_eq!(s.deck.nodes["drawing"].props["path"], path, "the locked drawing's strokes are as they were");
        assert_eq!(rect(&mut s, "drawing"), last, "and it stands where it stood");
    }

    /// Connectors (PLAN 2.109): two nodes joined by an arrow, which its box names with the line a
    /// pointer picks it by, which the canvas reaches by that line alone, and which runs from where
    /// either end stands while a drag moves it, nothing laid out.
    /// Diagrams (PLAN 2.110): the revenue example's subtitle, given three lines, the last two under
    /// the first, drawn as a hierarchy in its place: a box for each, the first above the others,
    /// clear of each other, each holding its words inside it; a line from the first down to each
    /// under it, which leaves its foot and meets their tops; and the subtitle gone from the intro.
    #[cfg(feature = "editor")]
    #[test]
    fn a_texts_lines_are_drawn_as_a_diagram_whose_boxes_hold_their_words() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let lines = serde_json::json!([
            { "op": "replace", "path": "/nodes/subtitle/text", "value": "Lead\nDesign\nBuild" },
            { "op": "add", "path": "/nodes/subtitle/list",
              "value": [{ "kind": "bullet" }, { "kind": "bullet", "level": 1 }, { "kind": "bullet", "level": 1 }] }
        ]);
        s.tool("deck_patch", serde_json::json!({ "ops": lines }), by()).unwrap();
        let made = s.diagramming("intro", "subtitle", scaena_ops::diagrams::Diagram::Hierarchy).unwrap();
        assert_eq!(made.id, "subtitle-hierarchy");
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by()).unwrap();
        let boxes = s.boxes_json("intro").unwrap();
        let rect = |node: &str| -> [f32; 4] {
            let b = boxes.iter().find(|b| b["node"] == node).unwrap_or_else(|| panic!("no box for {node}"));
            serde_json::from_value(b["rect"].clone()).unwrap()
        };
        let [lead, design, build] = ["subtitle-hierarchy-1", "subtitle-hierarchy-2", "subtitle-hierarchy-3"].map(rect);
        assert!(lead[1] + lead[3] < design[1] && design[1] == build[1], "{lead:?} {design:?} {build:?}");
        assert!(design[0] + design[2] < build[0], "side by side: {design:?} {build:?}");
        let middle = |r: [f32; 4]| r[0] + r[2] / 2.0;
        assert!((middle(lead) - (middle(design) + middle(build)) / 2.0).abs() < 1.0, "centered over them");
        assert!((lead[2] - design[2]).abs() < 1.0, "one column wide: {lead:?} {design:?}");
        for id in ["subtitle-hierarchy-1", "subtitle-hierarchy-2", "subtitle-hierarchy-3"] {
            let (outer, inner) = (rect(id), rect(&format!("{id}-words")));
            let inside = inner[0] >= outer[0]
                && inner[1] >= outer[1]
                && inner[0] + inner[2] <= outer[0] + outer[2]
                && inner[1] + inner[3] <= outer[1] + outer[3];
            assert!(inside, "{id}'s words inside it: {inner:?} {outer:?}");
        }
        let line =
            boxes.iter().find(|b| b["joins"] == serde_json::json!(["subtitle-hierarchy-1", "subtitle-hierarchy-2"]));
        let route: Vec<[f32; 2]> = serde_json::from_value(line.unwrap()["route"].clone()).unwrap();
        assert_eq!(route.len(), 4, "a line that turns twice: {route:?}");
        assert!(
            route[0][1] > lead[1] + lead[3] && route[3][1] < design[1],
            "down from its foot to their top: {route:?}"
        );
        assert!(!boxes.iter().any(|b| b["node"] == "subtitle"), "the subtitle gone from the intro");
    }

    /// A stroke of the pen drawn while the canvas shows a format the deck lays out anew (PLAN
    /// 2.114, ADR-0020): the drawing is placed anew there, where it was drawn, and on the deck's own
    /// canvas at the same share of it, on the slide in both. A stroke added there keeps what it
    /// drew first where it was on the deck's own canvas too.
    #[cfg(feature = "editor")]
    #[test]
    fn a_stroke_drawn_in_another_format_stands_on_the_slide_in_each() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let rect = |s: &mut Session| -> [f32; 4] {
            let boxes = s.boxes_json("revenue").unwrap();
            let b = boxes.iter().find(|b| b["node"] == "drawing").unwrap_or_else(|| panic!("no drawing"));
            serde_json::from_value(b["rect"].clone()).unwrap()
        };
        s.set_format(Some("9:16")).unwrap();
        let wave: Vec<[f32; 2]> =
            (0..=40).map(|i| [300.0 + i as f32 * 10.0, 1600.0 + 40.0 * (i as f32 / 4.0).sin()]).collect();
        let drawn = s.inking("revenue", &wave, None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": drawn.patch }), by()).unwrap();
        let there = rect(&mut s);
        assert!(there[1] > 1500.0 && there[1] + there[3] < 1700.0, "where it was drawn in 9:16: {there:?}");
        s.set_format(None).unwrap();
        let own = rect(&mut s);
        assert!(own[1] >= 0.0 && own[1] + own[3] <= 1080.0 && own[0] + own[2] <= 1920.0, "on the slide: {own:?}");
        assert!((own[1] / 1080.0 - there[1] / 1920.0).abs() < 0.01, "at the same share of it: {own:?} {there:?}");
        // Another stroke in 9:16 grows the drawing there; on 16:9 what it drew first stays put.
        s.set_format(Some("9:16")).unwrap();
        let line: Vec<[f32; 2]> = (0..=10).map(|i| [300.0 + i as f32 * 20.0, 1750.0]).collect();
        let second = s.inking("revenue", &line, Some("drawing")).unwrap();
        assert_eq!(second.id, "drawing");
        s.tool("deck_patch", serde_json::json!({ "ops": second.patch }), by()).unwrap();
        s.set_format(None).unwrap();
        // The box squeezed from 9:16 drew the wave across its middle: the box grown is that drawing
        // at the same scale and place, and the second stroke's height below it.
        let grown = rect(&mut s);
        assert!((grown[1] - own[1]).abs() < 1.0, "{grown:?} {own:?}");
        assert!(grown[0] >= own[0] && grown[0] + grown[2] <= own[0] + own[2] + 1.0, "{grown:?} {own:?}");
        assert!(grown[3] > own[3], "grown to take the second stroke in: {grown:?} {own:?}");
    }

    /// A diagram takes its text's place (PLAN 2.110): the box the text had, though the text was
    /// aligned in its slot, which sizes nothing, and in a stack its share of the stack's room;
    /// listed where the text was, so it lays out, paints, and reads in the text's turn. Each step
    /// has room for its words.
    #[cfg(feature = "editor")]
    #[test]
    fn a_diagram_takes_its_texts_place_and_turn() {
        use scaena_ops::diagrams::Diagram;
        let by = || assistant::Caller { author: "user", at: None };
        let rect = |s: &mut Session, state: &str, node: &str| -> [f32; 4] {
            let boxes = s.boxes_json(state).unwrap();
            let b = boxes.iter().find(|b| b["node"] == node).unwrap_or_else(|| panic!("no box for {node}"));
            serde_json::from_value(b["rect"].clone()).unwrap()
        };
        let steps = |s: &mut Session, state: &str, id: &str| -> Vec<[f32; 4]> {
            (1..=3).map(|k| rect(s, state, &format!("{id}-{k}"))).collect()
        };

        // Aligned to the foot of its slot.
        let mut s = revenue();
        let lines = serde_json::json!([
            { "op": "replace", "path": "/nodes/subtitle/text", "value": "Plan\nBuild\nShip" },
            { "op": "replace", "path": "/nodes/subtitle/at", "value": { "in": "subtitle", "align": { "y": "end" } } }
        ]);
        s.tool("deck_patch", serde_json::json!({ "ops": lines }), by()).unwrap();
        let was = rect(&mut s, "intro", "subtitle");
        let made = s.diagramming("intro", "subtitle", Diagram::Process).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by()).unwrap();
        assert_eq!(rect(&mut s, "intro", &made.id), was, "the box the subtitle had");
        for step in steps(&mut s, "intro", &made.id) {
            assert!(step[2] > 40.0 && step[3] > 40.0, "a step with room for its words: {step:?}");
        }

        // In a column stack, between two texts, none with an index of its own: one that fills its
        // cells, and one in another stack, as tall as what it holds.
        let cells = serde_json::json!({ "col": [2, 11], "row": [3, 11] });
        for (outer, at) in [(None, cells.clone()), (Some(cells), serde_json::json!({ "parent": "outer" }))] {
            let mut s = revenue();
            let mut card = vec![
                serde_json::json!({ "op": "add", "path": "/nodes/card", "value": { "type": "stack", "axis": "y", "at": at } }),
                serde_json::json!({ "op": "add", "path": "/states/0/props/card", "value": {} }),
            ];
            if let Some(cells) = outer {
                card.push(serde_json::json!({ "op": "add", "path": "/nodes/outer",
                    "value": { "type": "stack", "axis": "y", "at": cells } }));
                card.push(serde_json::json!({ "op": "add", "path": "/states/0/props/outer", "value": {} }));
            }
            card.extend([
                serde_json::json!({ "op": "replace", "path": "/nodes/title/at", "value": { "parent": "card" } }),
                serde_json::json!({ "op": "replace", "path": "/nodes/subtitle/text", "value": "Plan\nBuild\nShip" }),
                serde_json::json!({ "op": "replace", "path": "/nodes/subtitle/at", "value": { "parent": "card" } }),
                serde_json::json!({ "op": "add", "path": "/nodes/tail",
                    "value": { "type": "text", "role": "body", "text": "Last", "at": { "parent": "card" } } }),
                serde_json::json!({ "op": "add", "path": "/states/0/props/tail", "value": {} }),
            ]);
            s.tool("deck_patch", serde_json::json!({ "ops": card }), by()).unwrap();
            let was = rect(&mut s, "intro", "subtitle");
            let made = s.diagramming("intro", "subtitle", Diagram::Process).unwrap();
            s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by()).unwrap();
            let (title, holder, tail) =
                (rect(&mut s, "intro", "title"), rect(&mut s, "intro", &made.id), rect(&mut s, "intro", "tail"));
            assert!((holder[3] - was[3]).abs() < 1.0, "the subtitle's share of the stack: {holder:?} {was:?}");
            assert!(
                title[1] < holder[1] && holder[1] < tail[1],
                "in the subtitle's turn: {title:?} {holder:?} {tail:?}"
            );
            for step in steps(&mut s, "intro", &made.id) {
                assert!(step[2] > 40.0 && step[3] > 10.0, "a step with room for its words: {step:?}");
            }
        }

        // The trails example's hours: the steps read where the meaning did, before the aside.
        let mut s = trails();
        let lines =
            serde_json::json!([{ "op": "replace", "path": "/nodes/hours-meaning/text", "value": "Plan\nBuild\nShip" }]);
        s.tool("deck_patch", serde_json::json!({ "ops": lines }), by()).unwrap();
        let made = s.diagramming("hours", "hours-meaning", Diagram::Process).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by()).unwrap();
        let read: Vec<String> = s.reads("hours").unwrap().into_iter().map(|p| p.node).collect();
        let at = |node: &str| read.iter().position(|n| n == node).unwrap_or_else(|| panic!("{node} unread: {read:?}"));
        assert!(at(&format!("{}-3-words", made.id)) < at("hours-aside"), "{read:?}");
        for step in steps(&mut s, "hours", &made.id) {
            assert!(step[2] > 40.0 && step[3] > 40.0, "each step shows: {step:?}");
        }
    }

    /// A diagram deletes its text, and nothing deletes what is locked (PLAN 2.95): a locked text,
    /// or one in a locked container, is not drawn as a diagram, and says why.
    #[cfg(feature = "editor")]
    #[test]
    fn a_locked_text_is_not_drawn_as_a_diagram() {
        use scaena_ops::diagrams::Diagram;
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        let locked = serde_json::json!([
            { "op": "replace", "path": "/nodes/subtitle/text", "value": "Plan\nBuild\nShip" },
            { "op": "add", "path": "/nodes/subtitle/locked", "value": true }
        ]);
        s.tool("deck_patch", serde_json::json!({ "ops": locked }), by()).unwrap();
        let refused = s.diagramming("intro", "subtitle", Diagram::Process).unwrap_err().to_string();
        assert!(refused.contains("locked"), "{refused}");
        let unlocked = serde_json::json!([{ "op": "remove", "path": "/nodes/subtitle/locked" }]);
        s.tool("deck_patch", serde_json::json!({ "ops": unlocked }), by()).unwrap();
        assert!(s.diagramming("intro", "subtitle", Diagram::Process).is_ok());
    }

    /// A process runs as its place does in each of the deck's formats (ADR-0020, PLAN 2.110): made
    /// while 9:16 shows, where split's body is wider than tall, it runs across there, each step
    /// about as tall as wide, and down on the deck's own 16:9 canvas, where the body is taller,
    /// each step as wide as the body.
    #[cfg(feature = "editor")]
    #[test]
    fn a_process_runs_as_its_place_does_in_each_format() {
        use scaena_ops::diagrams::Diagram;
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        let split = serde_json::json!([
            { "op": "replace", "path": "/states/0/layout", "value": "split" },
            { "op": "replace", "path": "/nodes/title/at", "value": { "in": "main" } },
            { "op": "replace", "path": "/nodes/subtitle/text", "value": "Plan\nBuild\nShip" },
            { "op": "replace", "path": "/nodes/subtitle/at", "value": { "in": "body" } }
        ]);
        let r = s.tool("deck_patch", serde_json::json!({ "ops": split }), by()).unwrap();
        assert_eq!(s.deck.states[0].layout.as_deref(), Some("split"), "{r:?}");
        s.set_format(Some("9:16")).unwrap();
        let made = s.diagramming("intro", "subtitle", Diagram::Process).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by()).unwrap();
        let holder = &s.deck.nodes[&made.id].props;
        assert_eq!(holder.get("axis"), Some(&serde_json::json!("y")), "down on the deck's own canvas");
        assert_eq!(holder["formats"]["9:16"]["axis"], "x", "across in 9:16");
        for format in [Some("9:16"), None] {
            s.set_format(format).unwrap();
            let boxes = s.boxes_json("intro").unwrap();
            for k in 1..=3 {
                let b = boxes.iter().find(|b| b["node"] == format!("{}-{k}", made.id)).unwrap();
                let [_, _, w, h]: [f32; 4] = serde_json::from_value(b["rect"].clone()).unwrap();
                match format {
                    // Across, each about as tall as wide.
                    Some(_) => assert!(w / h > 0.5 && w / h < 2.0, "{format:?}: step {k} is {w} × {h}"),
                    // Down, each the body's width, a third of its height: no sliver.
                    None => assert!(w >= h && h > 200.0, "{format:?}: step {k} is {w} × {h}"),
                }
            }
        }
    }

    #[cfg(feature = "editor")]
    #[test]
    fn a_connector_is_picked_by_its_line_and_follows_a_drag() {
        use scaena_core::displaylist::Op;
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let joined = s.connecting("revenue", "title", "rev", true).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": joined.patch }), by()).unwrap();
        let boxes = s.boxes_json("revenue").unwrap();
        let arrow = boxes.iter().find(|b| b["node"] == joined.id.as_str()).unwrap();
        assert_eq!(arrow["joins"], serde_json::json!(["title", "rev"]));
        let route: Vec<[f32; 2]> = serde_json::from_value(arrow["route"].clone()).unwrap();
        assert_eq!(route.len(), 2);
        // Between the boxes of what it joins: it leaves the title's and meets the chart's.
        let rect = |node: &str| -> [f32; 4] {
            let b = boxes.iter().find(|b| b["node"] == node).unwrap();
            serde_json::from_value(b["rect"].clone()).unwrap()
        };
        let (title, rev) = (rect("title"), rect("rev"));
        assert!(route[0][1] > title[1] + title[3] && route[1][1] < rev[1], "{route:?} {title:?} {rev:?}");
        // A point on its line picks it; a point of its box off the line does not.
        let middle = [(route[0][0] + route[1][0]) / 2.0, (route[0][1] + route[1][1]) / 2.0];
        let top = |s: &mut Session, at: [f32; 2]| s.hit("revenue", at).unwrap().first().map(|h| h.node.clone());
        assert_eq!(top(&mut s, middle), Some(joined.id.clone()));
        let off = [middle[0] + 40.0, middle[1]];
        assert_ne!(top(&mut s, off), Some(joined.id.clone()));
        // A drag of the chart runs the arrow to where the chart is drawn; at rest, as it was.
        let drawn = |dl: &DisplayList| {
            dl.ops.iter().find(|op| matches!(op, Op::Layer { node: Some(n), .. } if *n == joined.id)).cloned().unwrap()
        };
        let still = drawn(&s.frame("revenue", f64::INFINITY).unwrap());
        s.set_moving(Some((vec!["rev".into()], [0.0, 120.0])));
        let moved = drawn(&s.frame("revenue", f64::INFINITY).unwrap());
        assert_ne!(moved, still, "the arrow follows the chart");
        s.set_moving(Some((vec!["note".into()], [0.0, 120.0])));
        assert_eq!(drawn(&s.frame("revenue", f64::INFINITY).unwrap()), still, "what it does not join moves alone");
        s.set_moving(None);
        assert_eq!(drawn(&s.frame("revenue", f64::INFINITY).unwrap()), still);
        // Its points are its route's: nothing of it to reshape.
        assert!(s.outline("revenue", &joined.id).unwrap().is_none());
        // Copied with what it joins, its copy joins their copies; copied alone, it is a line.
        let clip = s.copying("revenue", &["title", "rev", joined.id.as_str()]).unwrap();
        let pasted = s.pasting(&clip, "revenue", [960.0, 540.0]).unwrap();
        let copy =
            pasted.patch.iter().find(|op| op["op"] == "add_node" && op["node"].get("connect").is_some()).unwrap();
        let ends = [&copy["node"]["connect"]["from"], &copy["node"]["connect"]["to"]];
        assert!(ends.iter().all(|e| e.as_str().is_some_and(|e| e != "title" && e != "rev")), "{copy}");
        assert!(
            !pasted.patch.iter().any(|op| op["op"] == "place" && op["node"] == copy["id"]),
            "what it joins places it"
        );
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by()).unwrap();
        let alone = s.copying("revenue", &[joined.id.as_str()]).unwrap();
        let line = s.pasting(&alone, "revenue", [300.0, 900.0]).unwrap();
        assert!(line.patch.iter().all(|op| op["node"].get("connect").is_none()), "a line that joins nothing");
        // It runs as it ran: its points its route's, as fractions of its box.
        let ran = boxes.iter().find(|b| b["node"] == joined.id.as_str()).unwrap();
        let [x, y, w, h]: [f32; 4] = serde_json::from_value(ran["rect"].clone()).unwrap();
        let ran: Vec<[f32; 2]> = route.iter().map(|p| [(p[0] - x) / w, (p[1] - y) / h]).collect();
        let pasted = line.patch.iter().find(|op| op["op"] == "add_node").unwrap();
        assert_eq!(pasted["node"]["points"], serde_json::json!(ran), "{pasted}");
        // ⌘D refuses it, an arrangement passes it by, and its end deleted from the deck takes it.
        assert!(s.duplicating("revenue", &joined.id).unwrap_err().to_string().contains("follows what it joins"));
        let nodes = ["title".to_string(), "note".to_string(), joined.id.clone()];
        let how = scaena_ops::arrange::How::Align(scaena_ops::arrange::Align::Left);
        let aligned = s.arranging("revenue", &nodes, how, false);
        assert!(aligned.as_ref().is_ok_and(|a| !format!("{a:?}").contains(&joined.id)), "{aligned:?}");
        let gone = s.deleting("revenue", &["rev"], true).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": gone }), by()).unwrap();
        assert!(!s.deck.nodes.contains_key(&joined.id), "the connector to what the deck lost goes with it");
    }

    /// Words in a shape copied (PLAN 2.108): on the revenue example's chart slide, which the next
    /// slide carries on from, a star with words is duplicated, copied and pasted, and cut and
    /// pasted, each patch taken, its copy and its words kept to the slide; and its words selected
    /// alone duplicate the star with them.
    #[cfg(feature = "editor")]
    #[test]
    fn a_shape_with_words_is_copied_on_a_slide_the_next_carries_on_from() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let n = s.inserts().iter().position(|i| i.label == "Shape · star").unwrap();
        let star = s.inserting("revenue", n, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": star.patch }), by()).unwrap();
        let given = s.wording("revenue", &star.id).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": given.patch }), by()).unwrap();
        let taken = |s: &mut Session, patch: &[serde_json::Value]| {
            let called = s.tool("deck_patch", serde_json::json!({ "ops": patch }), by());
            assert!(called.as_ref().is_ok_and(|c| c.edited), "{:?}", called.map(|c| c.result));
        };
        let on = |s: &Session, state: &str, node: &str| {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            snaps.iter().any(|snap| snap.state_id == state && snap.nodes.contains_key(node))
        };
        // ⌘D: the copy and its words, on this slide and not the next.
        let copy = s.duplicating("revenue", &star.id).unwrap();
        taken(&mut s, &copy.patch);
        let words = |s: &Session, shape: &str| {
            let deck = &s.deck;
            deck.nodes.iter().find(|(_, n)| scaena_core::tracking::words_of(deck, n) == Some(shape)).unwrap().0.clone()
        };
        let copied = words(&s, &copy.id);
        assert!(on(&s, "mix", &copy.id) && on(&s, "mix", &copied));
        assert!(!on(&s, "close", &copy.id) && !on(&s, "close", &copied), "kept to its slide");
        // Copied and pasted.
        let clip = s.copying("revenue", &[star.id.as_str()]).unwrap();
        let pasted = s.pasting(&clip, "revenue", [300.0, 300.0]).unwrap();
        taken(&mut s, &pasted.patch);
        assert!(on(&s, "revenue", &words(&s, &pasted.id)) && !on(&s, "close", &pasted.id));
        // The words alone, as Enter or the layers reach them: ⌘D copies the star with them.
        let again = s.duplicating("revenue", &given.id).unwrap();
        assert_eq!(s.deck.nodes[&star.id].node_type, scaena_core::document::NodeType::Shape);
        taken(&mut s, &again.patch);
        assert_eq!(s.deck.nodes[&again.id].node_type, scaena_core::document::NodeType::Shape, "{:?}", again.patch);
        assert!(on(&s, "revenue", &words(&s, &again.id)));
        // Cut, then pasted.
        let cut = s.copying("revenue", &[star.id.as_str()]).unwrap();
        let gone = s.deleting("revenue", &[star.id.as_str()], false).unwrap();
        taken(&mut s, &gone);
        assert!(!s.deck.nodes.contains_key(&star.id) && !s.deck.nodes.contains_key(&given.id));
        let back = s.pasting(&cut, "revenue", [960.0, 540.0]).unwrap();
        taken(&mut s, &back.patch);
        assert!(on(&s, "revenue", &words(&s, &back.id)));
    }

    /// Connectors go where an object goes (PLAN 2.109): on the revenue example's chart slide, the
    /// title joined to the chart by an arrow is deleted with them in one patch, and from this
    /// slide on; grouped with them, the group holds the two and the arrow still joins them; and
    /// duplicated with them, its copy joins their copies, one patch, the copies selected.
    #[cfg(feature = "editor")]
    #[test]
    fn a_connector_goes_with_what_it_joins_deleted_grouped_and_duplicated() {
        let by = || assistant::Caller { author: "user", at: None };
        let joined = |s: &mut Session| {
            let joined = s.connecting("revenue", "title", "rev", true).unwrap();
            s.tool("deck_patch", serde_json::json!({ "ops": joined.patch }), by()).unwrap();
            joined.id
        };
        let taken = |s: &mut Session, patch: &[serde_json::Value]| {
            let called = s.tool("deck_patch", serde_json::json!({ "ops": patch }), by());
            assert!(called.as_ref().is_ok_and(|c| c.edited), "{:?}", called.map(|c| c.result));
        };
        // Delete, and Shift+Delete, with the connector selected last, as a marquee lists it.
        for everywhere in [false, true] {
            let mut s = revenue();
            let arrow = joined(&mut s);
            let gone = s.deleting("revenue", &["rev", "note", arrow.as_str()], everywhere).unwrap();
            taken(&mut s, &gone);
            let boxes = s.boxes_json("revenue").unwrap();
            assert!(!boxes.iter().any(|b| b["node"] == "rev" || b["node"] == arrow.as_str()), "{everywhere}");
            assert!(!s.deck.nodes.contains_key(&arrow), "shown nowhere after, it goes from the deck: {everywhere}");
        }
        // ⌘G: the group holds what it joins; the arrow, on the slide, still joins them.
        let mut s = revenue();
        let arrow = joined(&mut s);
        let group = s.grouping("revenue", &["title".into(), "rev".into(), arrow.clone()]);
        taken(&mut s, &group.patch);
        let boxes = s.boxes_json("revenue").unwrap();
        let parent = |node: &str| boxes.iter().find(|b| b["node"] == node).map(|b| b["parent"].clone());
        assert_eq!(parent("title"), Some(serde_json::json!(group.id)));
        assert_eq!(parent("rev"), Some(serde_json::json!(group.id)));
        let line = boxes.iter().find(|b| b["node"] == arrow.as_str()).unwrap();
        assert_eq!(
            (line["parent"].clone(), line["joins"].clone()),
            (serde_json::Value::Null, serde_json::json!(["title", "rev"]))
        );
        let alone = s.grouping("revenue", std::slice::from_ref(&arrow));
        let refused = s.tool("deck_patch", serde_json::json!({ "ops": alone.patch }), by());
        assert!(refused.is_err_and(|e| e.to_string().contains("group what it joins")));
        // ⌘D: copies of the two, and of the arrow joining them.
        let mut s = revenue();
        let arrow = joined(&mut s);
        let made = s.duplicating_all("revenue", &["title", "rev", arrow.as_str()]).unwrap();
        assert_eq!(made.ids.len(), 3, "{:?}", made.ids);
        taken(&mut s, &made.patch);
        let boxes = s.boxes_json("revenue").unwrap();
        let copy = boxes.iter().find(|b| b["node"] == made.ids[2].as_str()).unwrap();
        assert_eq!(copy["joins"], serde_json::json!([made.ids[0], made.ids[1]]));
        assert!(s.duplicating_all("revenue", &[arrow.as_str()]).is_err(), "a connector alone follows what it joins");
    }

    /// Words taken away on a step (PLAN 2.108): the shape's box names none there, and a double
    /// click given them back there, one `show_node`.
    #[cfg(feature = "editor")]
    #[test]
    fn words_taken_away_on_a_step_are_given_back_there() {
        let mut s = revenue();
        let by = || assistant::Caller { author: "user", at: None };
        let n = s.inserts().iter().position(|i| i.label == "Shape · star").unwrap();
        let star = s.inserting("revenue", n, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": star.patch }), by()).unwrap();
        let given = s.wording("revenue", &star.id).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": given.patch }), by()).unwrap();
        let hide = s.deleting("mix", &[given.id.as_str()], false).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": hide }), by()).unwrap();
        let named = |s: &mut Session, state: &str| {
            let boxes = s.boxes_json(state).unwrap();
            boxes.iter().find(|b| b["node"] == star.id.as_str()).unwrap().get("words").cloned()
        };
        assert_eq!(named(&mut s, "revenue"), Some(serde_json::json!(given.id)));
        assert_eq!(named(&mut s, "mix"), None, "words the step does not show");
        let back = s.wording("mix", &star.id).unwrap();
        assert_eq!(back.id, given.id);
        assert_eq!(back.patch, [serde_json::json!({ "op": "show_node", "node": given.id, "state": "mix" })]);
        s.tool("deck_patch", serde_json::json!({ "ops": back.patch }), by()).unwrap();
        assert_eq!(named(&mut s, "mix"), Some(serde_json::json!(given.id)));
    }

    /// A chart a person gave alt text reads by it; one with none is described from its data as it
    /// is when read (F6): through `html`, the player's live region and the single file, `parts`,
    /// the Mac's VoiceOver, and the deck the PDF's writer tags, each hearing a cell edited in the
    /// Data tab at once, with no step that could be missed.
    #[cfg(feature = "editor")]
    #[test]
    fn a_chart_with_no_alt_is_heard_as_its_data_reads_now() {
        let mut s = revenue();
        let html = |s: &mut Session| s.reading("revenue").unwrap();
        let parts = |s: &mut Session| {
            let parts = s.reads("revenue").unwrap();
            parts.into_iter().find(|p| p.node == "rev").map(|p| p.text).unwrap_or_default()
        };
        let tagged = |s: &Session| {
            let prepared = scaena_export::pdf::Prepared::from_bytes(&s.pdf_laid_out(false).unwrap()).unwrap();
            // The page that draws the chart: a slide at its last state, as the PDF draws each.
            let snaps = scaena_core::resolve_states(&prepared.deck).unwrap();
            let paged = |x: &&scaena_core::Snapshot| prepared.pages.iter().any(|p| p.state == x.state_id);
            let snap = snaps.iter().filter(paged).find(|x| x.nodes.contains_key("rev")).unwrap();
            let read = scaena_core::reading::readings(&prepared.deck, &BTreeMap::new(), snap);
            read["rev"].alt.clone().unwrap_or_default()
        };
        // A person's own alt text wins.
        assert_eq!(parts(&mut s), "Quarterly revenue by product, Q4 2025 through Q3 2026.");
        let gone = serde_json::json!([{ "op": "remove", "path": "/nodes/rev/alt" }]);
        let by = || assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": gone }), by()).unwrap();
        let said = parts(&mut s);
        assert!(said.starts_with("Bar chart: Core, Pro"), "{said}");
        assert!(said.contains("2025-Q4 $18.2"), "{said}");
        assert!(html(&mut s).contains("2025-Q4 $18.2"));
        assert!(tagged(&s).contains("2025-Q4 $18.2"), "{}", tagged(&s));
        // A cell edited in the Data tab is heard at once, by every reader.
        let edit = scaena_ops::data::DataEdit {
            source: "q3".into(),
            edits: vec![scaena_ops::data::RowEdit::Set { row: 0, column: "revenue".into(), value: "20.2".into() }],
        };
        s.data_edit(&edit, false, by()).unwrap();
        for heard in [parts(&mut s), html(&mut s), tagged(&s)] {
            assert!(heard.contains("2025-Q4 $20.2") && !heard.contains("$18.2"), "{heard}");
        }
    }

    /// The revenue example, its files handed over as a page hands them.
    fn revenue() -> Session {
        let dir = "../../docs/examples";
        let read = |p: &str| std::fs::read_to_string(format!("{dir}/{p}")).unwrap();
        let mut s = Session::new(&read("revenue.deck.json"), &read("themes/dusk.theme.json")).unwrap();
        for path in [
            "fonts/Fraunces-VF.ttf",
            "fonts/Inter-VF.ttf",
            "fonts/JetBrainsMono-VF.ttf",
            "fonts/Fraunces-Italic-VF.ttf",
            "fonts/Inter-Italic-VF.ttf",
            "fonts/JetBrainsMono-Italic-VF.ttf",
            "data/q3-revenue.csv",
        ] {
            s.add_file(path, std::fs::read(format!("{dir}/{path}")).unwrap());
        }
        s
    }

    /// The code commands (PLAN 2.139), each one patch the deck takes: Make Code on prose with runs,
    /// a list, `fit: wrap`, and a delta on a later step gives a valid code text in the code role,
    /// its carets saying its tab stops; the looks, lists, and writing tools that code does not take
    /// are refused on it; Tidy Code tidies it, a second time nothing; and Not Code, from its own
    /// props and from a later step's delta, takes `code` away everywhere, the text in `body` again.
    #[cfg(feature = "editor")]
    #[test]
    fn code_commands_make_and_take_code_and_tidy_it() {
        use serde_json::json;
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        let taken = |s: &mut Session, patch: &[serde_json::Value]| {
            let called = s.tool("deck_patch", json!({ "ops": patch }), by());
            assert!(called.as_ref().is_ok_and(|c| c.edited), "{patch:?}: {:?}", called.map(|c| c.result));
        };
        // Prose with runs, a list, `fit: wrap`, and what a later step writes that code does not take.
        let look = s.bolding("revenue", "note", 0, 7).unwrap();
        taken(&mut s, &[json!({ "op": "style_text", "node": "note", "from": 0, "to": 7, "look": look })]);
        taken(&mut s, &[json!({ "op": "list", "node": "note", "from": 0, "to": 1, "kind": "bullet" })]);
        taken(
            &mut s,
            &[
                json!({ "op": "add", "path": "/nodes/note/fit", "value": "wrap" }),
                json!({ "op": "add", "path": "/states/1/props/note/hyphenate", "value": false }),
            ],
        );
        assert!(s.deck.nodes["note"].props.contains_key("runs"));
        let made = s.coding("note", Some("plain")).unwrap();
        taken(&mut s, &made);
        let note = &s.deck.nodes["note"].props;
        assert_eq!(note.get("code"), Some(&json!({ "language": "plain" })));
        assert_eq!(note.get("role"), Some(&json!("code")));
        assert_eq!(note.get("text"), Some(&json!("Revenue in $M. Enterprise recognized on delivery.")));
        for gone in ["runs", "list", "fit"] {
            assert!(!note.contains_key(gone), "{gone} stays: {note:?}");
        }
        assert!(!s.deck.states[1].props["note"].contains_key("hyphenate"));
        assert!(s.coding("note", None).is_err(), "code already");
        // Its carets say its tab stops, its first line's number, and its language.
        let carets = s.carets("revenue", "note").unwrap().unwrap();
        assert_eq!(carets.code, Some(scaena_engine::carets::CaretCode { tab: 4, from: 1, language: "plain".into() }));
        assert_eq!(
            s.carets_json("revenue", "note").unwrap()["code"],
            json!({ "tab": 4, "from": 1, "language": "plain" })
        );
        assert_eq!(s.carets_json("revenue", "title").unwrap()["code"], json!(null), "prose");
        // What code does not take: a look of its own for some characters, a list, the writing tools.
        for refused in [
            json!({ "op": "style_text", "node": "note", "from": 0, "to": 3, "look": { "style/weight": 700 } }),
            json!({ "op": "list", "node": "note", "from": 0, "to": 1, "kind": "number" }),
        ] {
            let called = s.tool("deck_patch", json!({ "ops": [refused.clone()] }), by());
            assert!(called.is_err() || called.as_ref().is_ok_and(|c| !c.edited), "{refused}: taken");
        }
        let ask = writing::Ask {
            kind: "proofread".into(),
            state: "revenue".into(),
            node: Some("note".into()),
            finding: None,
            instruction: None,
        };
        assert!(s.writing(&ask).is_err(), "proofread on code");
        // Tidy Code: its tabs to spaces, the white space after its lines and the indentation they
        // share taken off; then nothing more.
        taken(&mut s, &[json!({ "op": "replace", "path": "/nodes/note/text", "value": "\tx = 1   \n\t\ty = 2\n" })]);
        let tidy = s.tidying("revenue", "note").unwrap();
        assert!(!tidy.is_empty() && tidy.iter().all(|op| op["op"] == "replace_text"), "{tidy:?}");
        taken(&mut s, &tidy);
        assert_eq!(s.code_words("revenue", "note").unwrap(), s.tidied("\tx = 1   \n\t\ty = 2\n", "plain"));
        assert!(s.tidying("revenue", "note").unwrap().is_empty(), "tidy again");
        // Deleting whole lines must take the adjoining break, not replace an empty range.
        for (text, line) in [("café\nnext\n", "1"), ("\n\ncafé\nnext", "3"), ("\n \ncafé\nnext\n\n", "3")] {
            taken(
                &mut s,
                &[
                    json!({ "op": "replace", "path": "/nodes/note/text", "value": text }),
                    json!({ "op": "focus", "node": "note", "state": "revenue", "lines": line }),
                ],
            );
            let tidy = s.tidying("revenue", "note").unwrap();
            taken(&mut s, &tidy);
            assert_eq!(s.code_words("revenue", "note").unwrap(), s.tidied(text, "plain"));
            assert!(s.focusing("revenue", "note", "1").unwrap().is_empty(), "café stays in focus");
            assert!(s.tidying("revenue", "note").unwrap().is_empty(), "tidy again");
        }
        // Not Code, from its own props: no `code` anywhere, its role `body`.
        let not = s.uncoding("note").unwrap();
        taken(&mut s, &not);
        assert!(!s.deck.nodes["note"].props.contains_key("code"));
        assert_eq!(s.deck.nodes["note"].props.get("role"), Some(&json!("body")));
        assert!(s.uncoding("note").is_err(), "no code");
        // And from a later step's delta alone.
        taken(&mut s, &[json!({ "op": "add", "path": "/states/1/props/note/code", "value": { "language": "rust" } })]);
        assert!(s.carets("revenue", "note").unwrap().unwrap().code.is_some());
        let not = s.uncoding("note").unwrap();
        taken(&mut s, &not);
        assert!(s.deck.states.iter().all(|st| st.props.get("note").is_none_or(|p| !p.contains_key("code"))));
        assert!(s.carets("revenue", "note").unwrap().unwrap().code.is_none());
    }

    /// A walkthrough (PLAN 2.140): Walk Through Lines… adds a step for each range after the first,
    /// from the whole block to the whole block, in one patch, each gliding in at `slow`, and every
    /// state after them resolving as before; Focus on These Lines and Clear Focus set the state
    /// shown's alone, the step after it as it was; a line the code lacks is refused in a sentence;
    /// and the deck before the patch is the deck again (the editor's undo).
    #[cfg(feature = "editor")]
    #[test]
    fn a_walkthrough_adds_a_step_for_each_range_and_keeps_the_states_after_it() {
        use serde_json::json;
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        let taken = |s: &mut Session, patch: &[serde_json::Value]| {
            let called = s.tool("deck_patch", json!({ "ops": patch }), by());
            assert!(called.as_ref().is_ok_and(|c| c.edited), "{patch:?}: {:?}", called.map(|c| c.result));
        };
        let made = s.coding("note", Some("plain")).unwrap();
        taken(&mut s, &made);
        taken(&mut s, &[json!({ "op": "replace", "path": "/nodes/note/text", "value": "a\nb\nc\nd\ne" })]);
        let shown = |s: &Session| -> Vec<(String, Option<serde_json::Value>)> {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            snaps.iter().map(|snap| (snap.state_id.clone(), snap.nodes.get("note").map(|p| json!(p)))).collect()
        };
        let focus = |s: &Session, state: &str| -> serde_json::Value {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            let snap = snaps.iter().find(|x| x.state_id == state).unwrap();
            snap.nodes["note"].get("code").and_then(|c| c.get("focus")).cloned().unwrap_or(json!(null))
        };
        let before = s.deck.clone();
        let was = shown(&s);
        // Walk Through Lines…: the whole block, 2–3, 5, the whole block again.
        let steps: Vec<String> = ["1–5", "2–3", "5", "1–5"].map(String::from).to_vec();
        let walk = s.walking("revenue", "note", &steps).unwrap();
        let added: Vec<&serde_json::Value> = walk.iter().filter(|op| op["op"] == "add_state").collect();
        assert_eq!(added.len(), 3, "a step for each range after the first: {walk:#?}");
        assert!(added.iter().all(|op| op["state"]["transition"] == "slow" && op["state"]["slide"] == "revenue"));
        taken(&mut s, &walk);
        let ids: Vec<String> = added.iter().map(|op| op["state"]["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(focus(&s, "revenue"), json!(null), "the whole block first");
        assert_eq!(focus(&s, &ids[0]), json!([[2, 3]]));
        assert_eq!(focus(&s, &ids[1]), json!([5]));
        assert_eq!(focus(&s, &ids[2]), json!(null), "and the whole block last");
        let now = shown(&s);
        for (id, props) in &was {
            assert_eq!(now.iter().find(|(n, _)| n == id).map(|(_, p)| p), Some(props), "`{id}` as it was");
        }
        // The editor's undo: the deck before the patch.
        s.set_deck(before.clone());
        assert_eq!(serde_json::to_value(&s.deck).unwrap(), serde_json::to_value(&before).unwrap());
        // Focus on These Lines: `revenue`'s alone; `mix`, a step that tracks it, as it was.
        let focusing = s.focusing("revenue", "note", "2 – 4").unwrap();
        taken(&mut s, &focusing);
        assert_eq!(focus(&s, "revenue"), json!([[2, 4]]));
        assert_eq!(
            shown(&s),
            was.iter()
                .map(|(id, p)| {
                    let mut p = p.clone();
                    if id == "revenue" {
                        p.as_mut().unwrap()["code"]["focus"] = json!([[2, 4]]);
                    }
                    (id.clone(), p)
                })
                .collect::<Vec<_>>()
        );
        assert!(s.focusing("revenue", "note", "2–4").unwrap().is_empty(), "shown so already");
        // Clear Focus: every line again, and the states after it as they were.
        let clear = s.focusing("revenue", "note", "").unwrap();
        taken(&mut s, &clear);
        assert_eq!(focus(&s, "revenue"), json!(null));
        assert_eq!(shown(&s), was);
        // What the code does not have is said in a sentence.
        let lacks = s.focusing("revenue", "note", "9").unwrap_err().to_string();
        assert!(lacks.contains("The code has no line 9: its lines are 1 to 5"), "{lacks}");
        let lacks = s.walking("revenue", "note", &["1–5".into(), "6".into()]).unwrap_err().to_string();
        assert!(lacks.contains("Step 2: The code has no line 6"), "{lacks}");
        assert!(s.focusing("revenue", "title", "1").is_err(), "no code");
    }

    /// A key in a code text (PLAN 2.139), by its UTF-16 offsets as a page and Swift count them.
    #[test]
    fn a_code_key_counts_utf16_as_a_page_does() {
        use serde_json::json;
        assert_eq!(Session::keyed("é", 1, 1, "Tab", 4, None), Some(json!({ "text": "é   ", "from": 4, "to": 4 })));
        // 𝑥 is two code units: the caret after it is at 2, and Return keeps the line's indentation.
        assert_eq!(
            Session::keyed("  𝑥", 4, 4, "Return", 4, None),
            Some(json!({ "text": "  𝑥\n  ", "from": 7, "to": 7 }))
        );
        assert_eq!(Session::keyed("𝑥", 1, 1, "Tab", 4, None), None, "inside a character");
        assert_eq!(Session::keyed("x", 0, 0, "Escape", 4, None), None, "no key code answers");
        // The text's language: a Makefile's stop is a tab, a Go text indented with tabs keeps them.
        assert_eq!(
            Session::keyed("all:\n", 5, 5, "Tab", 4, Some("makefile")),
            Some(json!({ "text": "all:\n\t", "from": 6, "to": 6 }))
        );
        assert_eq!(
            Session::keyed("{\n\tx", 4, 4, "Tab", 4, Some("go")),
            Some(json!({ "text": "{\n\tx\t", "from": 5, "to": 5 }))
        );
    }

    /// Find and replace across the deck's words (PLAN 2.47, 2.83): each text, and the beat's
    /// claim and the chart's description and axis title, once for each place it is written; one match replaced
    /// alone, where its text lives; and every match by the assistant's `deck_find`, one patch.
    #[cfg(feature = "editor")]
    #[test]
    fn find_and_replace_write_each_text_where_it_lives() {
        use scaena_core::patch::Query;
        let mut s = revenue();
        let query = Query { find: "rev".into(), ..Query::default() };
        let found = s.find(&query).unwrap();
        let places: Vec<(&str, &str, usize)> =
            found.iter().map(|f| (f.node.as_deref().unwrap_or_default(), f.lives.as_str(), f.matches.len())).collect();
        assert_eq!(
            places,
            [
                ("title", "/nodes/title/text", 1),
                ("", "/spine/sections/1/beats/0/claim", 1),
                ("title", "/states/1/props/title/text", 1),
                ("rev", "/nodes/rev/alt", 1),
                ("rev", "/nodes/rev/y/title", 1),
                ("note", "/nodes/note/text", 1),
            ],
            "Review, the claim's Revenue, Revenue doubled, the description's revenue, the axis's Revenue ($M), and \
             Revenue in $M"
        );
        // One match, alone: the third place's first.
        let one = s.replacing(&query, "Inc", Some([2, 0])).unwrap();
        assert_eq!(
            one,
            [
                serde_json::json!({ "op": "replace_text", "node": "title", "from": 0, "to": 3, "text": "Inc", "state": "revenue" })
            ]
        );
        assert!(s.replacing(&query, "Inc", Some([2, 1])).is_err(), "no such match");
        assert!(s.replacing(&query, "Inc", Some([9, 0])).is_err(), "no such text");
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": one }), by).unwrap();
        assert!(s.source().contains("Incenue doubled"), "{}", s.source());
        // Every match left, by the assistant, as an MCP client calls `deck_find`.
        let called = s.tool("deck_find", serde_json::json!({ "find": "rev", "replace": "REV" }), by).unwrap();
        let result: serde_json::Value = serde_json::from_str(&called.result).unwrap();
        assert!(called.edited, "{result}");
        assert_eq!(result["matches"], 5, "{result}");
        assert_eq!(result["replaced"]["applied"], true, "{result}");
        assert!(s.source().contains("Q3 REView"), "{}", s.source());
        assert!(
            s.find(&Query { case: true, find: "Rev".into(), ..query.clone() }).unwrap().is_empty(),
            "every `Rev` is `REV` now"
        );
        // A dry run finds, and writes nothing.
        let source = s.source();
        let dry =
            s.tool("deck_find", serde_json::json!({ "find": "rev", "replace": "x", "dry_run": true }), by).unwrap();
        let result: serde_json::Value = serde_json::from_str(&dry.result).unwrap();
        assert!(!dry.edited && result["replaced"]["applied"] == false, "{result}");
        assert_eq!(s.source(), source);
    }

    /// What may be inserted goes where the pointer is, and a copy of a node beside it (PLAN
    /// 2.34): each patch adds a node new to the deck, entering in the state shown, placed on
    /// the theme's grid as a drop places it, and leaving at the next slide (PLAN 3.24); a
    /// shader fills the canvas under the rest.
    #[cfg(feature = "editor")]
    #[test]
    fn an_insert_lands_where_the_pointer_is_and_a_copy_beside_its_node() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let offered = s.inserts();
        let of = |kind: &str| offered.iter().filter(|i| i.node["type"] == kind).count();
        assert_eq!(of("text"), s.theme.typography.roles.len() - 1, "a text in each of Dusk's roles but `axis`");
        // The revenue bundle holds no PNG, and Dusk has seven backgrounds (PLAN 2.147).
        assert_eq!((of("shape"), of("image"), of("shader")), (20, 0, 7));
        let n = |label: &str| offered.iter().position(|i| i.label == label).unwrap();
        let within =
            |c: [f32; 4], p: [f32; 2]| c[0] <= p[0] && p[0] <= c[0] + c[2] && c[1] <= p[1] && p[1] <= c[1] + c[3];
        let stands = |s: &mut Session, state: &str, node: &str| {
            s.boxes(state).unwrap().into_iter().find(|b| b.node == node).map(|b| b.rect)
        };

        // On free ground, a headline lands where the pointer is: under `close`'s title.
        let free = s.inserting("close", n("Text · headline"), [960.0, 900.0], None).unwrap();
        assert!(within(free.cell, [960.0, 900.0]), "{:?}", free.cell);
        assert!(
            free.patch.iter().all(|op| op["op"] != "hide_node"),
            "the last slide's leave nowhere: {:?}",
            free.patch
        );

        // On the chart in the middle of `revenue`, it goes to the room on the grid nearest the
        // pointer, clear of what draws there as lint E101 judges it (PLAN 2.79).
        let crowded = s.at_rest("revenue").unwrap().crowded(|_| false);
        let added = s.inserting("revenue", n("Text · headline"), [960.0, 540.0], None).unwrap();
        assert_eq!(added.id, "headline");
        let ops: Vec<&str> = added.patch.iter().map(|op| op["op"].as_str().unwrap()).collect();
        assert_eq!(ops, ["add_node", "place", "place", "hide_node"]);
        assert_eq!(added.patch[0]["state"], "revenue", "it enters in the state shown");
        // Where its cells would put it on the chart in 9:16, it takes a place of its own there.
        assert_eq!((added.patch[2]["format"].as_str(), added.patch[2]["anew"].as_bool()), (Some("9:16"), Some(true)));
        assert_eq!(added.patch[3]["state"], "close", "and leaves at the next slide (PLAN 3.24)");
        let apart = |c: [f32; 4], o: [f32; 4]| {
            (c[0] + c[2]).min(o[0] + o[2]) - c[0].max(o[0]) <= 2.0
                || (c[1] + c[3]).min(o[1] + o[3]) - c[1].max(o[1]) <= 2.0
        };
        assert!(crowded.iter().all(|o| apart(added.cell, *o)), "{:?} clear of {crowded:?}", added.cell);
        assert!(!within(added.cell, [960.0, 540.0]), "off the chart: {:?}", added.cell);
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        assert_eq!(stands(&mut s, "revenue", "headline"), Some(added.cell));
        assert_eq!(stands(&mut s, "intro", "headline"), None, "nor before it");
        assert!(stands(&mut s, "mix", "headline").is_some(), "the slide's step after it tracks it");
        assert_eq!(stands(&mut s, "close", "headline"), None, "the next slide does not (PLAN 3.24)");

        // A copy beside it, under the next free id, clear of it.
        let copy = s.duplicating("revenue", "headline").unwrap();
        assert_eq!(copy.id, "headline-2");
        let [x, y, w, h] = added.cell;
        let c = copy.cell;
        assert!(
            c[0] >= x + w || c[0] + c[2] <= x || c[1] >= y + h || c[1] + c[3] <= y,
            "{c:?} clear of {:?}",
            added.cell
        );
        assert_eq!((c[2], c[3]), (w, h), "the same span");
        s.tool("deck_patch", serde_json::json!({ "ops": copy.patch }), by).unwrap();
        assert_eq!(stands(&mut s, "revenue", "headline-2"), Some(copy.cell));
        assert!(stands(&mut s, "mix", "headline-2").is_some(), "the copy shows on its slide");
        assert_eq!(stands(&mut s, "close", "headline-2"), None, "and stays there (PLAN 3.24)");
        assert_eq!(s.deck.nodes["headline-2"].props.get("text"), s.deck.nodes["headline"].props.get("text"));

        // In a slot nothing fills, a text fills it: `close` shows nothing in `subtitle`.
        let slots = s.targets("close", "title").unwrap().slots.clone();
        let (_, sub) = slots.iter().find(|(name, _)| name == "subtitle").unwrap();
        let middle = [sub[0] + sub[2] / 2.0, sub[1] + sub[3] / 2.0];
        let lede = s.inserting("close", n("Text · lede"), middle, None).unwrap();
        assert_eq!(lede.cell, *sub);
        assert_eq!(lede.patch[1]["at"], serde_json::json!({ "in": "subtitle" }), "{:?}", lede.patch);
        // Where a slot is filled, it takes the grid's cells: `title` fills `close`'s title slot.
        let (_, title) = slots.iter().find(|(name, _)| name == "title").unwrap();
        let over = s
            .inserting("close", n("Text · lede"), [title[0] + title[2] / 2.0, title[1] + title[3] / 2.0], None)
            .unwrap();
        assert!(over.patch[1]["at"].get("in").is_none(), "{:?}", over.patch);

        // A shader preset fills the canvas, under what is there.
        let shader = s.inserting("revenue", n("Shader · texture"), [10.0, 10.0], None).unwrap();
        assert_eq!(shader.cell, [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(shader.patch[0]["node"]["z"], -1);
        s.tool("deck_patch", serde_json::json!({ "ops": shader.patch }), by).unwrap();
        let topmost = s.hit("revenue", [960.0, 540.0]).unwrap();
        assert_ne!(topmost.first().map(|h| h.node.as_str()), Some("texture"), "it draws under the rest");

        // A photo dropped from the desktop is named after its file; its file keeps the name its
        // bytes give it (PLAN 2.79).
        let photo = std::fs::read("../../docs/examples/agent-run/dusk.jpg").unwrap();
        let path = scaena_store::place("Trail Head.jpg", &photo);
        s.add_file(&path, photo);
        let offered = s.inserts();
        let image = offered.iter().position(|i| i.node["src"] == path.as_str()).expect("the photo offered");
        let dropped = s.inserting("close", image, [960.0, 900.0], Some("Trail Head.jpg")).unwrap();
        assert_eq!(dropped.id, "trail-head");
        assert_eq!(dropped.patch[0]["node"]["src"], path.as_str());
        assert_eq!(
            s.inserting("close", image, [960.0, 900.0], None).unwrap().id,
            offered[image].id,
            "a click names it as offered"
        );
    }

    /// Lint's findings on `state` with `codes`, as `deck_lint` says them.
    #[cfg(feature = "editor")]
    fn found(s: &mut Session, state: &str, codes: &[&str]) -> Vec<serde_json::Value> {
        let by = assistant::Caller { author: "user", at: None };
        let lint = s.tool("deck_lint", serde_json::json!({}), by).unwrap();
        let result: serde_json::Value = serde_json::from_str(&lint.result).unwrap();
        (result["findings"].as_array().unwrap().iter())
            .filter(|f| f["state"] == state && codes.iter().any(|c| f["code"] == *c))
            .cloned()
            .collect()
    }

    /// A chart deleted from its slide, and a chart of its data pressed into the figure's place it
    /// left: it fills the slot, at its size, as the browser's walk has it (web/insert.mjs).
    #[cfg(feature = "editor")]
    #[test]
    fn a_chart_pressed_where_one_was_deleted_fills_its_place() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let gone = s.deleting("revenue", &["rev"], false).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": gone }), by).unwrap();
        let slots = s.targets("revenue", "title").unwrap().slots.clone();
        let main = slots.iter().find(|(name, _)| name == "main").unwrap().1;
        let middle = [main[0] + main[2] / 2.0, main[1] + main[3] / 2.0];
        let n = s.inserts().iter().position(|i| i.label == "Chart · q3").unwrap();
        let added = s.inserting("revenue", n, middle, None).unwrap();
        assert_eq!(added.patch[1]["at"], serde_json::json!({ "in": "main" }), "{:?}", added.patch);
        assert_eq!(added.cell, main);
    }

    /// A chart or a table fills a slot that waits for a figure, as a placeholder takes what is put
    /// on it: placed in the slot, so it goes where the slot goes, in another theme too. Dropped on
    /// a Chart slide's placeholder, the chart fills it, and re-themed in Ember, where the note
    /// stands beside the slot, nothing lies over it.
    #[cfg(feature = "editor")]
    #[test]
    fn a_chart_or_a_table_fills_the_slot_that_waits_for_it() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let offered = s.inserts();
        let n = |label: &str| offered.iter().position(|i| i.label == label).unwrap();
        let slide = |s: &mut Session, layout: &str| {
            let started = s.starting("close", Some(layout)).unwrap();
            s.tool("deck_patch", serde_json::json!({ "ops": started.patch }), by).unwrap();
            started.id
        };
        for (layout, insert) in [("figure", "Chart · q3"), ("table", "Table · q3")] {
            let state = slide(&mut s, layout);
            let slots = s.targets(&state, &format!("{state}-header")).unwrap().slots.clone();
            let main = slots.iter().find(|(name, _)| name == "main").unwrap().1;
            let middle = [main[0] + main[2] / 2.0, main[1] + main[3] / 2.0];
            let added = s.inserting(&state, n(insert), middle, None).unwrap();
            assert_eq!(added.patch[1]["at"], serde_json::json!({ "in": "main" }), "{insert}: {:?}", added.patch);
            assert_eq!(added.cell, main, "{insert}");
            // The slot goes where each format puts it: no place of its own in any.
            assert!(added.patch.iter().all(|op| op.get("format").is_none()), "{insert}: {:?}", added.patch);
            s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
            assert!(s.waiting(&state).unwrap().iter().all(|w| w.slot != "main"), "{insert}: filled");
        }
        let ember = std::fs::read_to_string("../../docs/examples/themes/ember.theme.json").unwrap();
        let themed = s.retheme("themes/ember.theme.json", Some(&ember), BTreeMap::new(), None).unwrap();
        assert!(!themed.refused);
        let over: Vec<&scaena_core::lint::Finding> = themed
            .added
            .iter()
            .filter(|f| f.code == "E101" && f.node.as_deref().is_some_and(|n| n.starts_with("q3-")))
            .collect();
        assert!(over.is_empty(), "nothing over the chart or the table in Ember: {over:?}");
    }

    /// A picture put in a layout's picture place lies under the layout's words over it, as a
    /// placeholder's picture does: on a Photo and Caption slide, the caption still reads.
    #[cfg(feature = "editor")]
    #[test]
    fn a_picture_in_a_layouts_place_lies_under_its_words() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let started = s.starting("close", Some("photo-caption")).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": started.patch }), by).unwrap();
        let state = started.id;
        let photo = std::fs::read("../../docs/examples/assets/trails-ridge.png").unwrap();
        let path = scaena_store::place("ridge.png", &photo);
        s.add_file(&path, photo);
        let image = s.inserts().iter().position(|i| i.node["src"] == path.as_str()).unwrap();
        let added = s.inserting(&state, image, [960.0, 400.0], None).unwrap();
        assert_eq!(added.patch[1]["at"], serde_json::json!({ "in": "art" }), "{:?}", added.patch);
        assert_eq!(added.patch[0]["node"]["z"], -1, "under the caption: {:?}", added.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let note = s.boxes(&state).unwrap().into_iter().find(|b| b.node.ends_with("-note")).unwrap().rect;
        let topmost = s.hit(&state, [note[0] + 10.0, note[1] + note[3] / 2.0]).unwrap();
        assert!(topmost.first().is_some_and(|h| h.node.ends_with("-note")), "{topmost:?}");
        assert!(found(&mut s, &state, &["E101"]).is_empty());

        // A background effect inserted after it goes under what is there, the picture with it,
        // which it would otherwise cover.
        let backdrop = s.inserts().iter().position(|i| i.node["type"] == "shader").unwrap();
        let effect = s.inserting(&state, backdrop, [960.0, 300.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": effect.patch }), by).unwrap();
        let drawn: Vec<String> = s.hit(&state, [960.0, 300.0]).unwrap().into_iter().map(|h| h.node).collect();
        let at = |id: &str| drawn.iter().position(|n| n == id);
        assert!(at(&added.id).is_some_and(|p| Some(p) < at(&effect.id)), "the picture over the background: {drawn:?}");
    }

    /// A picture inserted keeps its own proportions (PLAN 2.34): a 3:2 photo lands on cells of the
    /// grid that keep it to within 5%, not on a near square that crops it.
    #[cfg(feature = "editor")]
    #[test]
    fn an_inserted_picture_keeps_its_proportions() {
        let mut s = revenue();
        let photo = std::fs::read("../../docs/examples/assets/trails-ridge.png").unwrap();
        let path = scaena_store::place("ridge.png", &photo);
        s.add_file(&path, photo);
        let image = s.inserts().iter().position(|i| i.node["src"] == path.as_str()).unwrap();
        let added = s.inserting("close", image, [960.0, 880.0], None).unwrap();
        let [_, _, w, h] = added.cell;
        assert!((w / h / 1.5 - 1.0).abs() <= 0.05, "1500 × 1000 lands {w} × {h}");
        assert!(added.patch[1]["at"].get("col").is_some(), "on the grid: {:?}", added.patch);

        // Put on the chart, it takes a place of its own in 9:16, where the chart fills the slide:
        // there too in its own proportions.
        let added = s.inserting("revenue", image, [1400.0, 500.0], None).unwrap();
        let tall = added.patch.iter().find(|op| op["op"] == "place" && op["format"] == "9:16");
        assert!(tall.is_some(), "a place of its own in 9:16: {:?}", added.patch);
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        s.set_format(Some("9:16")).unwrap();
        let [_, _, w, h] = s.boxes("revenue").unwrap().into_iter().find(|b| b.node == added.id).unwrap().rect;
        assert!((w / h / 1.5 - 1.0).abs() <= 0.05, "in 9:16, 1500 × 1000 lands {w} × {h}");
    }

    /// A deck with no data inserts a chart and a table all the same, of a few rows made up for
    /// them, as a presentation app does: the patch brings the rows, the chart lays out from them,
    /// and the next insert reads the same source.
    #[cfg(feature = "editor")]
    #[test]
    fn a_chart_is_inserted_in_a_deck_with_no_data() {
        let dir = "../../docs/examples";
        let mut doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{dir}/revenue.deck.json")).unwrap()).unwrap();
        let o = doc.as_object_mut().unwrap();
        o.remove("data");
        o["nodes"].as_object_mut().unwrap().remove("rev");
        for state in o["states"].as_array_mut().unwrap() {
            if let Some(props) = state["props"].as_object_mut() {
                props.remove("rev");
            }
            if let Some(gone) = state.get_mut("remove").and_then(serde_json::Value::as_array_mut) {
                gone.retain(|id| id != "rev");
            }
            if let Some(cue) = state.get_mut("choreography").and_then(serde_json::Value::as_array_mut) {
                cue.retain(|c| c["target"] != "rev");
            }
        }
        // Its story cites no data now.
        for section in o["spine"]["sections"].as_array_mut().unwrap() {
            for beat in section["beats"].as_array_mut().unwrap() {
                beat.as_object_mut().unwrap().remove("evidence");
            }
        }
        let read = |p: &str| std::fs::read_to_string(format!("{dir}/{p}")).unwrap();
        let mut s = Session::new(&doc.to_string(), &read("themes/dusk.theme.json")).unwrap();
        for path in revenue().files.keys().filter(|p| p.starts_with("fonts/")) {
            s.add_file(path, std::fs::read(format!("{dir}/{path}")).unwrap());
        }
        let by = assistant::Caller { author: "user", at: None };
        let offered = s.inserts();
        let chart = offered.iter().position(|i| i.label == "Chart · sample").expect("a chart offered");
        let added = s.inserting("revenue", chart, [960.0, 540.0], None).unwrap();
        assert_eq!(added.patch[0]["op"], "add", "the rows first: {:?}", added.patch);
        assert_eq!(added.patch[1]["node"]["data"], "@sample");
        assert_eq!(added.patch[2]["at"], serde_json::json!({ "in": "main" }), "the figure's place waited for it");
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        assert!(s.boxes("revenue").unwrap().iter().any(|b| b.node == "sample-chart"), "it lays out");
        let again = s.inserts();
        let tables: Vec<&str> = again.iter().filter(|i| i.node["type"] == "table").map(|i| i.label.as_str()).collect();
        assert_eq!(tables, ["Table · sample"]);
        assert!(again.iter().all(|i| i.sample.is_none()), "the deck's own source now");
    }

    /// Text inserted lands clear of the words already there by the grid's gutter, and clear of
    /// them in each format the deck lays out anew (ADR-0020): on the trails cover, a Display text
    /// leaves lint nothing to find, in 16:9 or in 9:16.
    #[cfg(feature = "editor")]
    #[test]
    fn an_insert_leaves_no_format_in_error() {
        let mut s = trails();
        let by = assistant::Caller { author: "user", at: None };
        let display = s.inserts().iter().position(|i| i.label == "Text · display").unwrap();
        assert!(found(&mut s, "cover", &["E101"]).is_empty());
        let added = s.inserting("cover", display, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        assert_eq!(found(&mut s, "cover", &["E101", "E100"]), Vec::<serde_json::Value>::new(), "{:?}", added.patch);
    }

    /// A picture put on a slide with no room clear of what draws there keeps off its words at
    /// least, in each format: on the torture deck's `images`, full of pictures, a photo dropped
    /// on the label lands clear of it, in 16:9 and in 9:16, where it takes a place of its own
    /// (PLAN 2.79, ADR-0020). The picture is laid out before it is in the deck.
    #[cfg(feature = "editor")]
    #[test]
    fn a_picture_with_no_room_keeps_off_the_words() {
        let mut s = torture();
        let png = std::fs::read("../../docs/examples/assets/trails-ridge.png").unwrap();
        let path = scaena_store::place("ridge.png", &png);
        s.add_file(&path, png);
        let n = s.inserts().iter().position(|i| i.node["src"] == path.as_str()).unwrap();
        let case = s.boxes("images").unwrap().into_iter().find(|b| b.node == "case").unwrap().rect;
        let at = [case[0] + case[2] / 2.0, case[1] + case[3] / 2.0];
        let added = s.inserting("images", n, at, Some("ridge")).unwrap();
        let by = assistant::Caller { author: "user", at: None };
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let worded: Vec<serde_json::Value> = (found(&mut s, "images", &["E101"]).into_iter())
            .filter(|f| f["message"].as_str().is_some_and(|m| m.contains("`case`")))
            .collect();
        assert_eq!(worded, Vec::<serde_json::Value>::new(), "{:?}", added.patch);
    }

    /// What is inserted stays on its slide, so it lands clear of what each step of the slide
    /// draws, in each format: a headline put on the revenue chart is clear of the title in
    /// `revenue` and of the longer one `mix` sets there, in 16:9 and in 9:16 (PLAN 2.79, 3.24).
    #[cfg(feature = "editor")]
    #[test]
    fn an_insert_is_clear_of_what_each_step_of_its_slide_draws() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let headline = s.inserts().iter().position(|i| i.label == "Text · headline").unwrap();
        let added = s.inserting("revenue", headline, [1400.0, 300.0], None).unwrap();
        // In 9:16, where the chart fills the slide, it takes a place of its own (ADR-0020).
        let elsewhere = added.patch.iter().find(|op| op["op"] == "place" && op["format"] == "9:16");
        assert!(elsewhere.is_some_and(|op| op["anew"] == true), "{:?}", added.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        for state in ["revenue", "mix"] {
            assert_eq!(
                found(&mut s, state, &["E101", "E100"]),
                Vec::<serde_json::Value>::new(),
                "{state}: {:?}",
                added.patch
            );
        }
    }

    /// A hierarchy or a cycle drawn from a text inserted at its own two rows takes the rows its
    /// boxes need to hold their words: lint finds none too small to fit (PLAN 2.110).
    #[cfg(feature = "editor")]
    #[test]
    fn a_diagram_takes_the_room_its_words_need() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let blank = s.starting("close", None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": blank.patch }), by).unwrap();
        let state = blank.id;
        let body = s.inserts().iter().position(|i| i.label == "Text · body").unwrap();
        let added = s.inserting(&state, body, [960.0, 540.0], None).unwrap();
        assert!(added.patch[1]["at"].get("row").is_some(), "on two rows of its own: {:?}", added.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let lines = serde_json::json!([
            { "op": "replace", "path": "/nodes/body/text", "value": "CEO\nCTO\nCFO" },
            { "op": "add", "path": "/nodes/body/list",
              "value": [{ "kind": "bullet" }, { "kind": "bullet", "level": 1 }, { "kind": "bullet", "level": 1 }] }
        ]);
        s.tool("deck_patch", serde_json::json!({ "ops": lines }), by).unwrap();
        let made = s.diagramming(&state, "body", scaena_ops::diagrams::Diagram::Hierarchy).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by).unwrap();
        let boxes = s.boxes(&state).unwrap();
        let line = s.theme.typography.roles["body"].size * s.theme.typography.roles["body"].leading;
        for id in ["body-hierarchy-1", "body-hierarchy-2", "body-hierarchy-3"] {
            let rect = boxes.iter().find(|b| b.node == id).unwrap().rect;
            assert!(f64::from(rect[3]) >= 2.0 * line - 0.5, "{id} two lines tall: {rect:?}");
        }
        assert_eq!(found(&mut s, &state, &["W203", "E100"]), Vec::<serde_json::Value>::new());

        // A cycle of four steps from a text at its own two rows, the same.
        let blank = s.starting(&state, None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": blank.patch }), by).unwrap();
        let state = blank.id;
        let body = s.inserts().iter().position(|i| i.label == "Text · body").unwrap();
        let added = s.inserting(&state, body, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let text = serde_json::json!([
            { "op": "replace", "path": format!("/nodes/{}/text", added.id), "value": "Research\nDesign\nBuild\nLaunch" }
        ]);
        s.tool("deck_patch", serde_json::json!({ "ops": text }), by).unwrap();
        let made = s.diagramming(&state, &added.id, scaena_ops::diagrams::Diagram::Cycle).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": made.patch }), by).unwrap();
        let boxes = s.boxes(&state).unwrap();
        for k in 1..=4 {
            let id = format!("{}-{k}", made.id);
            let rect = boxes.iter().find(|b| b.node == id).unwrap().rect;
            assert!(f64::from(rect[3]) >= 2.0 * line - 0.5, "{id} two lines tall: {rect:?}");
        }
        assert_eq!(found(&mut s, &state, &["W203", "E100"]), Vec::<serde_json::Value>::new());
    }

    /// A text or a picture fills an empty slot only where the layout says it goes there (PLAN
    /// 2.34, 3.30): on a slide started in `art-left`, words put on the picture's place land about
    /// the pointer, and the place waits unseen under them, so that its words are not drawn over
    /// them; a photo fills it. With the header's words taken out, a headline fills the header,
    /// and a photo does not.
    #[cfg(feature = "editor")]
    #[test]
    fn an_insert_fills_a_slot_only_where_the_layout_says_it_goes() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let started = s.starting("revenue", Some("art-left")).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": started.patch }), by).unwrap();
        let photo = std::fs::read("../../docs/examples/agent-run/dusk.jpg").unwrap();
        let path = scaena_store::place("Trail Head.jpg", &photo);
        s.add_file(&path, photo);
        let offered = s.inserts();
        let n = |label: &str| offered.iter().position(|i| i.label == label).unwrap();
        let image = offered.iter().position(|i| i.node["src"] == path.as_str()).expect("the photo offered");
        let slots = s.targets("art-left", "art-left-header").unwrap().slots.clone();
        let rect = |name: &str| slots.iter().find(|(n, _)| n == name).unwrap().1;
        let middle = |name: &str| {
            let [x, y, w, h] = rect(name);
            [x + w / 2.0, y + h / 2.0]
        };
        let waits = |s: &mut Session| s.waiting("art-left").unwrap().into_iter().map(|w| w.slot).collect::<Vec<_>>();
        assert_eq!(waits(&mut s), ["art"], "the picture's place waits");

        // The picture's place takes no words, and a photo fills it.
        let words = s.inserting("art-left", n("Text · lede"), middle("art"), None).unwrap();
        assert!(words.patch[1]["at"].get("in").is_none(), "{:?}", words.patch);
        let pictured = s.inserting("art-left", image, middle("art"), None).unwrap();
        assert_eq!(pictured.patch[1]["at"], serde_json::json!({ "in": "art" }), "{:?}", pictured.patch);
        assert_eq!(pictured.cell, rect("art"));
        s.tool("deck_patch", serde_json::json!({ "ops": words.patch }), by).unwrap();
        assert!(waits(&mut s).is_empty(), "with words over its middle, it waits unseen under them");

        // The header takes words, and no photo.
        let header = serde_json::json!([{ "op": "remove_node", "id": "art-left-header" }]);
        s.tool("deck_patch", serde_json::json!({ "ops": header }), by).unwrap();
        assert_eq!(waits(&mut s), ["header"]);
        let headline = s.inserting("art-left", n("Text · headline"), middle("header"), None).unwrap();
        assert_eq!(headline.patch[1]["at"], serde_json::json!({ "in": "header" }), "{:?}", headline.patch);
        let over = s.inserting("art-left", image, middle("header"), None).unwrap();
        assert!(over.patch[1]["at"].get("in").is_none(), "{:?}", over.patch);
    }

    /// A drag draws what is offered over the cells it covers, each edge on the nearest track's as
    /// a resize snaps, or, off the grid, where it was drawn; a line or an arrow runs the way the
    /// drag went, straight across where it was nearly level or upright (PLAN 2.48).
    #[cfg(feature = "editor")]
    #[test]
    fn a_drag_draws_over_the_cells_it_covers_and_a_line_the_way_it_went() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let offered = s.inserts();
        let n = |label: &str| offered.iter().position(|i| i.label == label).unwrap();
        let grid = s.targets("revenue", "title").unwrap().clone();
        let step = grid.columns[1][0] - grid.columns[0][0];
        let on = |tracks: &[[f32; 2]], at: f32, side: usize| tracks.iter().any(|t| (t[side] - at).abs() < 0.01);
        let near = |a: f32, b: f32| (a - b).abs() <= step / 2.0 + 0.01;
        let points = |added: &scaena_ops::inspect::Added| -> Option<Vec<[f64; 2]>> {
            let p = added.patch[0]["node"].get("points")?.as_array()?.clone();
            Some(p.iter().map(|xy| [xy[0].as_f64().unwrap(), xy[1].as_f64().unwrap()]).collect())
        };

        // A rectangle drawn from one point to another: each edge a track's, the nearest the drag's.
        let drag = [[300.0, 200.0], [1100.0, 700.0]];
        let rect = s.drawing("revenue", n("Shape · rect"), drag, false).unwrap();
        assert_eq!(rect.id, "rect");
        let ops: Vec<&str> = rect.patch.iter().map(|op| op["op"].as_str().unwrap()).collect();
        assert_eq!(ops, ["add_node", "place", "hide_node"]);
        assert_eq!(rect.patch[0]["state"], "revenue", "it enters in the state shown");
        assert_eq!(rect.patch[2]["state"], "close", "and leaves at the next slide (PLAN 3.24)");
        let [x, y, w, h] = rect.cell;
        let (cols, rows) = (&grid.columns, &grid.rows);
        assert!(on(cols, x, 0) && on(cols, x + w, 1) && on(rows, y, 0) && on(rows, y + h, 1), "{:?}", rect.cell);
        assert!(near(x, 300.0) && near(x + w, 1100.0) && near(y, 200.0) && near(y + h, 700.0), "{:?}", rect.cell);
        // Drawn the other way, from the far corner, it lands the same.
        let back = s.drawing("revenue", n("Shape · rect"), [drag[1], drag[0]], false).unwrap();
        assert_eq!(back.cell, rect.cell);
        s.tool("deck_patch", serde_json::json!({ "ops": rect.patch }), by).unwrap();
        let stands = s.boxes("revenue").unwrap().into_iter().find(|b| b.node == "rect").map(|b| b.rect);
        assert_eq!(stands, Some(rect.cell), "it stands where it was drawn");

        // Off the grid, where it was drawn, in whole canvas units: a `rect`.
        let free = s.drawing("revenue", n("Shape · ellipse"), [[301.4, 199.6], [700.2, 520.0]], true).unwrap();
        assert_eq!(free.cell, [301.0, 200.0, 399.0, 320.0]);
        assert_eq!(free.patch[1]["at"], serde_json::json!({ "rect": [301.0, 200.0, 399.0, 320.0] }));

        // A line runs the way the drag went: up and to the right, from the bottom left corner.
        let line = s.drawing("revenue", n("Shape · line"), [[400.0, 900.0], [1200.0, 300.0]], false).unwrap();
        assert_eq!(points(&line), Some(vec![[0.0, 1.0], [1.0, 0.0]]));
        // Nearly level, it is level: from left to right, a line's own way, nothing written.
        let level = s.drawing("revenue", n("Shape · line"), [[400.0, 500.0], [1200.0, 560.0]], false).unwrap();
        assert_eq!(points(&level), None);
        // An arrow drawn from right to left points left, and one drawn up, up.
        let left = s.drawing("revenue", n("Shape · arrow"), [[1200.0, 500.0], [400.0, 480.0]], false).unwrap();
        assert_eq!(points(&left), Some(vec![[1.0, 0.5], [0.0, 0.5]]));
        let up = s.drawing("revenue", n("Shape · arrow"), [[600.0, 900.0], [640.0, 200.0]], false).unwrap();
        assert_eq!(points(&up), Some(vec![[0.5, 1.0], [0.5, 0.0]]));
        s.tool("deck_patch", serde_json::json!({ "ops": up.patch }), by).unwrap();
        assert!(s.boxes("revenue").unwrap().iter().any(|b| b.node == "arrow"), "the deck takes it");

        // A shader fills its slot, as Insert puts it, however it was drawn.
        let shader = s.drawing("revenue", n("Shader · texture"), drag, false).unwrap();
        assert_eq!(shader.cell, [0.0, 0.0, 1920.0, 1080.0]);
    }

    /// Delete takes a node out of the state shown and the states that track it from there; one
    /// that no state shows then goes from the deck, so a node inserted and deleted leaves
    /// nothing behind. Shift+Delete takes it from the deck. A container goes with what it holds,
    /// what it holds first (PLAN 2.34).
    #[cfg(feature = "editor")]
    #[test]
    fn a_node_deleted_leaves_the_state_shown_and_one_inserted_leaves_nothing() {
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let ops = |patch: &[serde_json::Value]| -> Vec<String> {
            patch
                .iter()
                .map(|op| format!("{} {}", op["op"].as_str().unwrap(), op.get("node").or(op.get("id")).unwrap()))
                .collect()
        };
        let shows = |s: &Session, node: &str| -> Vec<String> {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            snaps.iter().filter(|snap| snap.nodes.contains_key(node)).map(|snap| snap.state_id.clone()).collect()
        };

        // The title leaves `mix`; `close` shows it again, by its own delta.
        assert_eq!(shows(&s, "title"), ["intro", "revenue", "mix", "close"]);
        let delete = s.deleting("mix", &["title"], false).unwrap();
        assert_eq!(ops(&delete), [r#"hide_node "title""#]);
        s.tool("deck_patch", serde_json::json!({ "ops": delete }), by).unwrap();
        assert_eq!(shows(&s, "title"), ["intro", "revenue", "close"]);

        // A headline inserted in `revenue`, deleted there: no state shows it, so it goes.
        let n = s.inserts().iter().position(|i| i.label == "Text · headline").unwrap();
        let added = s.inserting("revenue", n, [960.0, 540.0], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by).unwrap();
        let delete = s.deleting("revenue", &["headline"], false).unwrap();
        assert_eq!(ops(&delete), [r#"remove_node "headline""#]);
        s.tool("deck_patch", serde_json::json!({ "ops": delete }), by).unwrap();
        assert!(!s.deck.nodes.contains_key("headline"));

        // Shift+Delete: the chart goes from the deck.
        let delete = s.deleting("revenue", &["rev"], true).unwrap();
        assert_eq!(ops(&delete), [r#"remove_node "rev""#]);
        s.tool("deck_patch", serde_json::json!({ "ops": delete }), by).unwrap();
        assert!(!s.deck.nodes.contains_key("rev") && shows(&s, "rev").is_empty());
        assert!(s.deleting("revenue", &["rev"], false).is_err(), "nothing is there to delete");

        // A copy of a container holds copies of what it holds.
        let mut t = torture();
        let copy = t.duplicating("containers", "card").unwrap();
        assert!(t.typed(&serde_json::json!(copy.patch), None).unwrap(), "the deck takes {:?}", copy.patch);
        let snaps = scaena_core::resolve_states(&t.deck).unwrap();
        let snap = snaps.iter().find(|snap| snap.state_id == "containers").unwrap();
        let parent = |id: &str| {
            snap.nodes[id].get("at").and_then(|a| a.get("parent")).and_then(|p| p.as_str()).map(String::from)
        };
        let held_by = |p: &str| snap.nodes.keys().filter(|id| parent(id).as_deref() == Some(p)).count();
        assert!(held_by("card") > 0);
        assert_eq!(held_by(&copy.id), held_by("card"), "the copy holds what the card holds");

        // A container goes with what it holds, what it holds first.
        let s = torture();
        let card: Vec<String> = {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            let snap = snaps.iter().find(|snap| snap.state_id == "containers").unwrap();
            let parent = |id: &str| {
                snap.nodes[id].get("at").and_then(|a| a.get("parent")).and_then(|p| p.as_str()).map(String::from)
            };
            snap.nodes
                .keys()
                .filter(|id| parent(id).is_some_and(|p| p == "card" || parent(&p).as_deref() == Some("card")))
                .cloned()
                .collect()
        };
        assert!(!card.is_empty(), "the card holds nodes");
        for everywhere in [false, true] {
            let delete = s.deleting("containers", &["card"], everywhere).unwrap();
            let named: Vec<&str> =
                delete.iter().map(|op| op.get("node").or(op.get("id")).unwrap().as_str().unwrap()).collect();
            assert_eq!(named.last(), Some(&"card"), "{named:?}");
            assert!(card.iter().all(|id| named.contains(&id.as_str())), "{named:?} has {card:?}");
            let mut tried = torture();
            assert!(tried.typed(&serde_json::json!(delete), None).unwrap(), "the deck takes {delete:?}");
            assert!(shows(&tried, "card").iter().all(|state| state != "containers"));
        }
    }

    /// A copy goes on the clipboard as JSON, with what it reads, and pastes where the pointer
    /// pressed under an id new to the deck, as Insert places a node: one patch (PLAN 2.37).
    #[cfg(feature = "editor")]
    #[test]
    fn a_copy_pastes_where_the_pointer_pressed_with_what_it_reads() {
        use scaena_ops::clipboard::read;
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let stands = |s: &mut Session, state: &str, node: &str| {
            s.boxes(state).unwrap().into_iter().find(|b| b.node == node).map(|b| b.rect)
        };
        let keys = |m: Vec<&String>| m.into_iter().cloned().collect::<Vec<String>>();

        // The chart, with its data source and the file it reads.
        let clip = s.copying("revenue", &["rev"]).unwrap();
        assert_eq!((clip.node.as_str(), keys(clip.nodes.keys().collect())), ("rev", vec!["rev".to_string()]));
        assert_eq!(clip.nodes["rev"]["type"], "chart");
        assert_eq!(clip.nodes["rev"]["data"], "@q3");
        assert_eq!(keys(clip.data.keys().collect()), ["q3"]);
        assert_eq!(keys(clip.files.keys().collect()), ["data/q3-revenue.csv"]);
        let rect = stands(&mut s, "revenue", "rev").unwrap();
        assert_eq!(clip.share, [rect[0] / 1920.0, rect[1] / 1080.0, rect[2] / 1920.0, rect[3] / 1080.0]);
        // As the clipboard holds it, and back.
        assert_eq!(read(&serde_json::to_string(&clip).unwrap()).unwrap(), Some(clip.clone()));

        // Pasted in `close`, about a point: a chart of its own there, reading the same source.
        let pasted = s.pasting(&clip, "close", [700.0, 600.0]).unwrap();
        assert_eq!(pasted.id, "rev-2");
        assert!(pasted.findings.is_empty() && pasted.files.is_empty(), "{pasted:?}");
        let ops: Vec<&str> = pasted.patch.iter().map(|op| op["op"].as_str().unwrap()).collect();
        assert_eq!(ops, ["add_node", "place"]);
        assert_eq!(pasted.patch[0]["state"], "close", "it enters in the state shown");
        assert_eq!((pasted.cell[2], pasted.cell[3]), (rect[2], rect[3]), "the box it was copied with");
        let [x, y, w, h] = pasted.cell;
        assert!(x <= 700.0 && 700.0 <= x + w && y <= 600.0 && 600.0 <= y + h, "{:?}", pasted.cell);
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by).unwrap();
        assert_eq!(stands(&mut s, "close", "rev-2"), Some(pasted.cell));
        assert_eq!(s.deck.nodes["rev-2"].props.get("data"), Some(&serde_json::json!("@q3")));
        assert_eq!(s.deck.data.len(), 1, "no source is declared twice");

        // Pasted on the first slide, it stays there (PLAN 3.24).
        let early = s.pasting(&clip, "intro", [700.0, 600.0]).unwrap();
        let ops: Vec<&str> = early.patch.iter().map(|op| op["op"].as_str().unwrap()).collect();
        assert_eq!(ops, ["add_node", "place", "hide_node"]);
        s.tool("deck_patch", serde_json::json!({ "ops": early.patch }), by).unwrap();
        assert!(stands(&mut s, "intro", &early.id).is_some());
        assert_eq!(stands(&mut s, "revenue", &early.id), None, "the next slide does not show it");
        s.tool("deck_patch", serde_json::json!({ "ops": [{ "op": "remove_node", "id": early.id }] }), by).unwrap();

        // From a bundle whose file of that name holds other rows: the file comes in under a
        // name of its own, and so the source that reads it.
        let mut other = revenue();
        let csv = "quarter,product,revenue,customers\nQ3,Core,12,40\n";
        other.add_file("data/q3-revenue.csv", csv.as_bytes().to_vec());
        let theirs = other.copying("revenue", &["rev"]).unwrap();
        let pasted = s.pasting(&theirs, "close", [1400.0, 600.0]).unwrap();
        assert_eq!(pasted.id, "rev-3");
        assert_eq!(pasted.files, ["data/q3-revenue-2.csv"]);
        assert_eq!(s.files.get("data/q3-revenue-2.csv").map(Vec::as_slice), Some(csv.as_bytes()), "handed over");
        let ops: Vec<&str> = pasted.patch.iter().map(|op| op["op"].as_str().unwrap()).collect();
        assert_eq!(ops, ["add", "add_node", "place"]);
        assert_eq!(pasted.patch[0]["path"], "/data/q3-2");
        assert_eq!(pasted.patch[0]["value"]["source"], "data/q3-revenue-2.csv");
        assert_eq!(pasted.patch[1]["node"]["data"], "@q3-2");
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by).unwrap();
        assert_eq!(s.deck.data.len(), 2);

        // Text from anywhere else is no clip, and pastes as a text in the body role; a clip
        // that is damaged or newer is refused, with why.
        assert_eq!(read("Q3 Review").unwrap(), None);
        assert_eq!(read(r#"{ "kind": "scaena/deck" }"#).unwrap(), None);
        let refused = |text: &str| read(text).unwrap_err().message;
        let newer = serde_json::to_string(&scaena_ops::clipboard::Clip {
            version: scaena_ops::clipboard::VERSION + 1,
            ..clip.clone()
        })
        .unwrap();
        assert!(refused(&newer).contains("newer"), "{}", refused(&newer));
        assert!(refused(r#"{ "kind": "scaena/clip", "version": 1 }"#).contains("damaged"));
        let text = scaena_ops::clipboard::of_text(&s.deck, &s.theme, "Margins held.\n", &Default::default()).unwrap();
        let pasted = s.pasting(&text, "close", [960.0, 900.0]).unwrap();
        assert_eq!(pasted.id, "body");
        assert_eq!(
            pasted.patch[0]["node"],
            serde_json::json!({ "type": "text", "role": "body", "text": "Margins held." })
        );
        s.tool("deck_patch", serde_json::json!({ "ops": pasted.patch }), by).unwrap();
        assert!(stands(&mut s, "close", "body").is_some());
        assert!(
            scaena_ops::clipboard::of_text(&s.deck, &s.theme, " \n", &Default::default()).is_err(),
            "nothing to paste"
        );
    }

    /// A CSV dropped on the canvas becomes a data source (the first-deck walk): declared as
    /// `data_attach` declares it, under an id made from its name and new to the deck, each column
    /// typed. Its patch adds it beside the deck's sources, or makes `data` in a deck with none, and
    /// Insert then offers a chart of it. A file that does not read is refused, with why.
    #[test]
    fn a_data_file_dropped_on_the_canvas_is_attached_as_a_source() {
        let by = || assistant::Caller { author: "user", at: None };
        let csv = "month,visits\nApril,1200\nMay,1850\nJune,2900\n";

        // Beside the source the deck has.
        let mut s = revenue();
        let path = s.placing("visits.csv", csv.as_bytes());
        assert_eq!(path, "data/visits.csv");
        s.add_file(&path, csv.as_bytes().to_vec());
        let a = s.attaching(&path, None).unwrap();
        let attached = a.attached.as_ref().expect("a source new to the deck");
        assert!(attached.attached, "{attached:?}");
        assert_eq!((a.data.as_str(), attached.rows), ("visits", 3));
        assert_eq!(a.patch.len(), 1, "{:?}", a.patch);
        assert_eq!(a.patch[0]["path"], "/data/visits");
        assert_eq!(a.patch[0]["value"]["source"], "data/visits.csv");
        assert_eq!(a.patch[0]["value"]["schema"], serde_json::json!({ "month": "string", "visits": "number" }));
        assert!(s.inserts().iter().all(|i| i.label != "Chart · visits"), "nothing is declared before the patch");
        s.tool("deck_patch", serde_json::json!({ "ops": a.patch }), by()).unwrap();
        assert_eq!(s.deck.data.keys().collect::<Vec<_>>(), ["q3", "visits"]);
        let chart = s.inserts().into_iter().find(|i| i.label == "Chart · visits").expect("a chart of it");
        assert_eq!((chart.node["kind"].as_str(), chart.node["data"].as_str()), (Some("bar"), Some("@visits")));

        // The same file again is where it was, and a chart of it reads the source that reads it.
        assert_eq!(s.placing("visits.csv", csv.as_bytes()), path);
        let again = s.attaching(&path, None).unwrap();
        assert_eq!((again.data.as_str(), again.attached.is_none(), again.patch.len()), ("visits", true, 0));
        // Other rows under the same name go beside it: `visits` reads the rows it read.
        let more = "month,visits\nJuly,3400\n";
        let other = s.placing("visits.csv", more.as_bytes());
        assert_eq!(other, "data/visits-2.csv");
        s.add_file(&other, more.as_bytes().to_vec());
        let b = s.attaching(&other, None).unwrap();
        assert_eq!((b.data.as_str(), b.attached.as_ref().map(|a| a.rows)), ("visits-2", Some(1)));
        assert_eq!(s.files["data/visits.csv"], csv.as_bytes());

        // A new deck has no sources: the patch makes `data`.
        let examples = std::path::Path::new("../../docs/examples");
        let fonts: BTreeMap<String, Vec<u8>> = ["Fraunces-VF.ttf", "Inter-VF.ttf", "JetBrainsMono-VF.ttf"]
            .iter()
            .chain(&["Fraunces-Italic-VF.ttf", "Inter-Italic-VF.ttf", "JetBrainsMono-Italic-VF.ttf"])
            .map(|f| (format!("fonts/{f}"), std::fs::read(examples.join("fonts").join(f)).unwrap()))
            .collect();
        let dusk = std::fs::read_to_string(examples.join("themes/dusk.theme.json")).unwrap();
        let mut made = Session::create("dusk.theme.json", &dusk, &fonts, "Trail report").unwrap();
        made.add_file(&path, csv.as_bytes().to_vec());
        let a = made.attaching(&path, None).unwrap();
        assert_eq!(a.patch[0]["path"], "/data", "{:?}", a.patch);
        assert_eq!(a.patch[0]["value"]["visits"]["source"], "data/visits.csv");
        made.tool("deck_patch", serde_json::json!({ "ops": a.patch }), by()).unwrap();
        assert_eq!(made.deck.data.len(), 1);

        // A file that does not read as rows is refused, with why; one the bundle lacks, too.
        made.add_file("data/broken.json", b"{ not json".to_vec());
        let broken = made.attaching("data/broken.json", None).unwrap_err().to_string();
        assert!(!broken.is_empty(), "says why");
        let missing = made.attaching("data/nowhere.csv", None).unwrap_err().to_string();
        assert!(missing.contains("data/nowhere.csv"), "{missing}");
    }

    /// Cells pasted from a sheet (PLAN 2.96) become a data source, typed as the cells read (a
    /// code with its zeros stays text), and a table of it whose columns print each figure as it
    /// was copied. Too wide for the cell offered in the deck's 9:16 format, the table takes the
    /// grid's width.
    #[test]
    fn cells_pasted_from_a_sheet_become_a_source_and_a_table() {
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        assert!(s.cells("Margins held.").is_none(), "words are no sheet");
        let sheet = "Trail\tVisitors\tRevenue\tShare\tCode\r\nRidge\t1,200\t$1,234.50\t12.5%\t007\r\nCreek\t950\t$987.00\t8%\t012\r\n";
        let cells = s.cells(sheet).expect("a sheet's cells");
        let path = s.placing(&format!("{}.csv", cells.name), cells.csv.as_bytes());
        assert_eq!(path, "data/trail-visitors-revenue.csv");
        s.add_file(&path, cells.csv.as_bytes().to_vec());
        let a = s.attaching(&path, Some(cells.schema.clone())).unwrap();
        let schema = serde_json::json!({
            "Trail": "string", "Visitors": "number", "Revenue": "number", "Share": "number", "Code": "string"
        });
        assert_eq!(a.patch[0]["value"]["schema"], schema);
        s.tool("deck_patch", serde_json::json!({ "ops": a.patch }), by()).unwrap();
        let table =
            |i: &scaena_core::inserts::Insert| i.node["type"] == "table" && i.node["data"] == format!("@{}", a.data);
        let n = s.inserts().iter().position(table).expect("a table of it");
        let columns: Vec<serde_json::Value> = (cells.columns.iter().zip(&cells.formats))
            .map(|(field, format)| match format {
                Some(format) => serde_json::json!({ "field": field, "format": format }),
                None => serde_json::json!({ "field": field }),
            })
            .collect();
        let with = serde_json::json!({ "columns": columns });
        let added = s.inserting_with("close", n, [960.0, 760.0], None, with.as_object()).unwrap();
        assert_eq!(added.patch[0]["node"]["columns"][1], serde_json::json!({ "field": "Visitors", "format": ",d" }));
        assert_eq!(added.patch[0]["node"]["columns"][2], serde_json::json!({ "field": "Revenue", "format": "$,.2f" }));
        assert_eq!(added.patch[0]["node"]["columns"][3], serde_json::json!({ "field": "Share", "format": ".1~%" }));
        // Half the canvas holds its five columns in 16:9, but not in 9:16: it takes the grid's width.
        assert_eq!(added.patch[1]["at"]["col"], serde_json::json!([1, 12]), "{:?}", added.patch);
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by()).unwrap();
        let read = s.reading("close").unwrap();
        for figure in ["1,200", "950", "$1,234.50", "$987.00", "12.5%", "8%", "007"] {
            assert!(read.contains(figure), "{figure} as copied: {read}");
        }
    }

    /// A paste into a deck whose theme lacks what the copy names takes it out of the copy, and
    /// says so in findings; the deck takes the rest. A container comes with copies of what it
    /// holds, each held by the copy of what held it (PLAN 2.37).
    #[cfg(feature = "editor")]
    #[test]
    fn a_paste_takes_out_what_the_theme_lacks_and_a_container_brings_what_it_holds() {
        let mut s = revenue();
        let mut t = torture();

        // Dusk's `title` role is not the torture theme's.
        let clip = s.copying("intro", &["subtitle"]).unwrap();
        assert_eq!(clip.nodes["subtitle"]["role"], "title");
        let pasted = t.pasting(&clip, "shapes", [960.0, 900.0]).unwrap();
        assert_eq!(pasted.id, "subtitle");
        let found: Vec<(&str, Option<&str>)> =
            pasted.findings.iter().map(|f| (f.code.as_str(), f.path.as_deref())).collect();
        assert_eq!(found, [("E102", Some("/nodes/subtitle/role"))], "{:?}", pasted.findings);
        assert!(pasted.findings[0].message.contains("role `title`"), "{:?}", pasted.findings);
        // Dusk's title, 48 cu, is nearest its headline, 64, by the type scale's steps, of the roles
        // every theme has: its body, 32, is a larger step away.
        assert_eq!(clip.roles.get("title").map(String::as_str), Some("headline"));
        assert_eq!(pasted.patch[0]["node"]["role"], "headline", "in its place: {:?}", pasted.patch);
        assert!(t.typed(&serde_json::json!(pasted.patch), None).unwrap(), "the deck takes {:?}", pasted.patch);
        assert_eq!(t.deck.nodes["subtitle"].props.get("text"), s.deck.nodes["subtitle"].props.get("text"));

        // The chart brings its source and its file, which the torture bundle lacks.
        let clip = s.copying("revenue", &["rev"]).unwrap();
        let pasted = t.pasting(&clip, "shapes", [960.0, 500.0]).unwrap();
        assert_eq!(pasted.files, ["data/q3-revenue.csv"]);
        assert!(pasted.findings.is_empty(), "the torture theme has every name the chart takes: {:?}", pasted.findings);
        assert!(t.typed(&serde_json::json!(pasted.patch), None).unwrap(), "the deck takes {:?}", pasted);
        let declared = |s: &Session| serde_json::to_value(&s.deck.data["q3"]).unwrap();
        assert_eq!(declared(&t), declared(&s));
        assert!(t.boxes("shapes").unwrap().iter().any(|b| b.node == pasted.id && b.draws));

        // The card holds a photo, a tag, and the tag's label.
        let clip = t.copying("containers", &["card"]).unwrap();
        let ids: Vec<&str> = clip.nodes.keys().map(String::as_str).collect();
        assert_eq!(ids[0], "card");
        assert!(ids.contains(&"card-photo") && ids.contains(&"card-tag-label"), "{ids:?}");
        assert!(clip.files.keys().any(|p| p.starts_with("assets/")), "the photo's file: {:?}", clip.files.keys());
        let pasted = t.pasting(&clip, "containers", [300.0, 300.0]).unwrap();
        assert_eq!(pasted.id, "card-2");
        assert!(pasted.files.is_empty(), "the bundle holds the photo's bytes already");
        assert!(t.typed(&serde_json::json!(pasted.patch), None).unwrap(), "the deck takes {:?}", pasted.patch);
        let snaps = scaena_core::resolve_states(&t.deck).unwrap();
        let snap = snaps.iter().find(|snap| snap.state_id == "containers").unwrap();
        let parent = |id: &str| snap.nodes[id].get("at").and_then(|a| a.get("parent")).and_then(|p| p.as_str());
        for held in ["card-photo-2", "card-tag-2", "card-tag-label-2"] {
            assert_eq!(parent(held), Some("card-2"), "{held} is held by the copy of the card");
        }
        assert_eq!(parent("card-2"), None, "pasted at the root, where the pointer pressed");
    }

    /// A shadow the theme lacks is taken out of a paste and said in its findings, as a role is,
    /// and a theme that lacks the deck's shadows is refused, saying so, as one that lacks a role
    /// is: neither fails with an error from the engine (PLAN 2.115).
    #[cfg(feature = "editor")]
    #[test]
    fn a_shadow_the_theme_lacks_is_taken_out_of_a_paste_and_refuses_a_theme() {
        let dir = "../../docs/examples";
        let read = |p: &str| std::fs::read_to_string(format!("{dir}/{p}")).unwrap();
        let mut s = revenue();
        let card = serde_json::json!({ "type": "shape", "kind": "rect", "fill": "accent", "shadow": "raised",
            "at": { "rect": [120, 760, 360, 200] } });
        let add = serde_json::json!([
            { "op": "add", "path": "/nodes/card", "value": card },
            { "op": "add", "path": "/states/1/props/card", "value": {} }
        ]);
        assert!(s.typed(&add, None).unwrap(), "the deck takes the card");
        let clip = s.copying("revenue", &["card"]).unwrap();
        assert_eq!(clip.nodes["card"]["shadow"], "raised");

        // Dusk with no shadows.
        let mut bare: serde_json::Value = serde_json::from_str(&read("themes/dusk.theme.json")).unwrap();
        bare["tokens"].as_object_mut().unwrap().remove("shadow");
        let bare = bare.to_string();
        let mut t = Session::new(&read("revenue.deck.json"), &bare).unwrap();
        for (path, bytes) in s.files.iter().filter(|(p, _)| p.starts_with("fonts/") || p.starts_with("data/")) {
            t.add_file(path, bytes.clone());
        }
        let pasted = t.pasting(&clip, "revenue", [700.0, 600.0]).unwrap();
        let found: Vec<(&str, Option<&str>)> =
            pasted.findings.iter().map(|f| (f.code.as_str(), f.path.as_deref())).collect();
        assert_eq!(found, [("E102", Some("/nodes/card/shadow"))], "{:?}", pasted.findings);
        assert!(pasted.findings[0].message.contains("shadow `raised`"), "{:?}", pasted.findings);
        assert!(pasted.findings[0].hint.as_deref().is_some_and(|h| h.contains("taken out")), "{:?}", pasted.findings);
        assert!(pasted.patch[0]["node"].get("shadow").is_none(), "{:?}", pasted.patch);
        assert!(t.typed(&serde_json::json!(pasted.patch), None).unwrap(), "the deck takes {:?}", pasted.patch);

        // The deck with the card, in the theme with no shadows: refused, with the shadow it names.
        let themed = s.retheme("themes/bare.theme.json", Some(&bare), BTreeMap::new(), None).unwrap();
        assert!(themed.refused && !themed.applied, "{themed:?}");
        let worse: Vec<(&str, Option<&str>)> =
            themed.added.iter().map(|f| (f.code.as_str(), f.path.as_deref())).collect();
        assert!(worse.contains(&("E102", Some("/nodes/card/shadow"))), "{worse:?}");
    }

    /// ⌘G's patch groups the nodes selected under an id new to the deck, where they stand,
    /// and `ungroup` gives the deck back as it was (PLAN 2.43).
    #[cfg(feature = "editor")]
    #[test]
    fn grouping_makes_a_group_where_they_stand_and_ungroup_gives_the_deck_back() {
        let mut t = torture();
        let before = serde_json::to_string(&t.deck).unwrap();
        let boxes = t.boxes("containers").unwrap();
        let grouped = t.grouping("containers", &["tally".to_string(), "card".to_string()]);
        assert_eq!(grouped.id, "group");
        assert!(t.typed(&serde_json::json!(grouped.patch), None).unwrap(), "the deck takes {:?}", grouped.patch);
        let after = t.boxes("containers").unwrap();
        let rect =
            |boxes: &[scaena_engine::geometry::NodeBox], n: &str| boxes.iter().find(|b| b.node == n).map(|b| b.rect);
        for node in ["tally", "card", "card-photo"] {
            assert_eq!(rect(&after, node), rect(&boxes, node), "{node} stands where it stood");
        }
        let parent = |n: &str| after.iter().find(|b| b.node == n).and_then(|b| b.parent.clone());
        assert_eq!((parent("tally"), parent("card")), (Some("group".into()), Some("group".into())));
        assert_eq!(t.grouping("containers", &["marks".to_string()]).id, "group-2", "the next is free");
        assert!(t.typed(&serde_json::json!([{ "op": "ungroup", "group": "group" }]), None).unwrap());
        assert_eq!(serde_json::to_string(&t.deck).unwrap(), before, "ungrouped, the deck is as it was");
    }

    /// Nodes copied together paste where they stood about each other, each under an id new to
    /// the deck, in one patch; one that another of them holds comes with that one (PLAN 2.42).
    #[cfg(feature = "editor")]
    #[test]
    fn several_nodes_copied_together_paste_as_they_stood() {
        let mut t = torture();
        let before = t.boxes("containers").unwrap();
        let clip = t.copying("containers", &["tally", "card", "card-photo"]).unwrap();
        assert_eq!((clip.version, clip.node.as_str()), (2, "tally"), "a clip of several is version 2");
        let more: Vec<&str> = clip.more.iter().map(|m| m.node.as_str()).collect();
        assert_eq!(more, ["card"], "the photo comes with the card that holds it");
        let ids: Vec<&str> = clip.nodes.keys().map(String::as_str).collect();
        assert_eq!(ids.iter().filter(|id| **id == "card-photo").count(), 1, "once: {ids:?}");
        let one = t.copying("containers", &["card"]).unwrap();
        assert_eq!(
            (one.version, one.more.len()),
            (1, 0),
            "a clip of one stays version 1, which Scaena before 2.42 reads"
        );

        let text = serde_json::to_string(&clip).unwrap();
        let clip = scaena_ops::clipboard::read(&text).unwrap().expect("a clip");
        let rect = |boxes: &[scaena_engine::geometry::NodeBox], node: &str| {
            boxes.iter().find(|b| b.node == node).map(|b| b.rect).unwrap_or_else(|| panic!("{node} stands nowhere"))
        };
        let (tally, card) = (rect(&before, "tally"), rect(&before, "card"));
        // In the middle, and pressed by the grid's bottom edge and its corner: the edge stops
        // all of them, never one alone.
        for (n, at) in [(2, [960.0, 540.0]), (3, [960.0, 1060.0]), (4, [1910.0, 1070.0]), (5, [10.0, 10.0])] {
            let pasted = t.pasting(&clip, "containers", at).unwrap();
            let (copy, beside) = (format!("tally-{n}"), format!("card-{n}"));
            assert_eq!((&pasted.id, pasted.also.as_slice()), (&copy, [beside.clone()].as_slice()));
            assert!(t.typed(&serde_json::json!(pasted.patch), None).unwrap(), "the deck takes {:?}", pasted.patch);
            let after = t.boxes("containers").unwrap();
            let (tally2, card2) = (rect(&after, &copy), rect(&after, &beside));
            for i in 0..2 {
                let (was, is) = (card[i] - tally[i], card2[i] - tally2[i]);
                assert!(
                    (was - is).abs() < 0.5,
                    "pasted about {at:?}, the card stands where it stood about the tally: {was} then, {is} now"
                );
            }
            assert!(after.iter().any(|b| b.node == format!("card-photo-{n}")), "with what the card holds");
        }
        let newer =
            serde_json::to_string(&scaena_ops::clipboard::Clip { version: scaena_ops::clipboard::VERSION + 1, ..clip })
                .unwrap();
        assert!(scaena_ops::clipboard::read(&newer).is_err(), "a clip newer than this Scaena reads is refused");
    }

    /// The state strip adds a step after the state shown, which shows what it shows, and a
    /// slide after the shown state's slide, empty, in its layout (PLAN 2.35).
    #[cfg(feature = "editor")]
    #[test]
    fn a_step_shows_what_the_state_before_it_shows_and_a_slide_starts_empty() {
        use scaena_ops::states::Adding;
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let ids = |s: &Session| s.deck.states.iter().map(|st| st.id.clone()).collect::<Vec<_>>();
        let shows = |s: &Session, state: &str| {
            let snaps = scaena_core::resolve_states(&s.deck).unwrap();
            snaps.into_iter().find(|snap| snap.state_id == state).unwrap()
        };

        let step = s.adding_state("revenue", Adding::Step).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": step.patch }), by).unwrap();
        assert_eq!(ids(&s), ["intro", "revenue", "revenue-2", "mix", "close"]);
        assert_eq!(shows(&s, "revenue-2").nodes, shows(&s, "revenue").nodes, "a step shows what it follows");
        assert_eq!(
            s.frame("revenue-2", f64::INFINITY).unwrap().digest().unwrap(),
            s.frame("revenue", f64::INFINITY).unwrap().digest().unwrap()
        );

        let slide = s.adding_state("revenue-2", Adding::Slide).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": slide.patch }), by).unwrap();
        assert_eq!(ids(&s), ["intro", "revenue", "revenue-2", "mix", "slide", "close"], "after the slide's last step");
        let empty = shows(&s, "slide");
        assert!(empty.nodes.is_empty(), "{:?}", empty.nodes.keys());
        assert_eq!(empty.layout.as_deref(), Some("figure"));
        // `close` tracks from the empty slide now: its own props, as before, and its title.
        assert!(shows(&s, "close").nodes.contains_key("title"));
    }

    /// The inspector edits the state shown (PLAN 2.36): a layout chosen is written where it
    /// lives, and each state that takes it from there is laid out in it; a transition, a hold,
    /// and notes are the state's own. What a choice reaches is what the editor says of it.
    #[cfg(feature = "editor")]
    #[test]
    fn a_state_chosen_in_the_inspector_changes_where_it_lives() {
        use serde_json::json;
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let field = |s: &Session, state: &str, prop: &str| {
            let offered = s.state_choices(state).unwrap();
            offered.fields.into_iter().find(|f| f.prop == prop).unwrap()
        };
        assert_eq!(field(&s, "mix", "layout").value, Some(json!("figure")));
        let at_rest = |s: &mut Session, state: &str| s.frame(state, f64::INFINITY).unwrap().digest().unwrap();
        let (revenue, mix) = (at_rest(&mut s, "revenue"), at_rest(&mut s, "mix"));

        // `mix` takes its layout from `revenue`: a layout chosen there reaches both, and kept
        // to `mix`, it reaches `mix` alone. Its hold is its own.
        let full = json!([{ "op": "set_state", "id": "mix", "prop": "layout", "value": "full" }]);
        assert_eq!(s.reach(full.as_array().unwrap()).unwrap(), ["revenue", "mix"]);
        let kept = json!([{ "op": "set_state", "id": "mix", "prop": "layout", "value": "full", "fork": true }]);
        assert_eq!(s.reach(kept.as_array().unwrap()).unwrap(), ["mix"]);
        let hold = json!([{ "op": "set_state", "id": "mix", "prop": "hold", "value": 2500 }]);
        assert_eq!(s.reach(hold.as_array().unwrap()).unwrap(), ["mix"]);

        s.tool("deck_patch", json!({ "ops": full }), by).unwrap();
        assert_eq!(field(&s, "mix", "layout").lives, Some(scaena_core::choices::Where::State("revenue".into())));
        assert_ne!(at_rest(&mut s, "revenue"), revenue, "laid out again in `full`");
        assert_ne!(at_rest(&mut s, "mix"), mix);

        // A transition chosen changes the state's cue: `slow` to `fast`, and a cut has none.
        let slow = s.duration("mix").unwrap();
        let fast = json!([{ "op": "set_state", "id": "mix", "prop": "transition/duration", "value": "fast" }]);
        s.tool("deck_patch", json!({ "ops": fast }), by).unwrap();
        assert!(s.duration("mix").unwrap() < slow);
        let cut = json!([{ "op": "set_state", "id": "mix", "prop": "transition", "value": null }]);
        s.tool("deck_patch", json!({ "ops": cut }), by).unwrap();
        assert_eq!(s.duration("mix").unwrap(), 0.0, "a state with no transition and no motions cuts in");
        assert!(
            s.state_choices("mix")
                .unwrap()
                .fields
                .iter()
                .all(|f| !f.prop.starts_with("transition/") || f.value.is_none())
        );

        // A layout without a slot for each node is not offered, and a patch that asks for one
        // anyway is refused, as validation finds it.
        let scaena_core::choices::Takes::Name { names, .. } = field(&s, "mix", "layout").takes else { panic!() };
        assert!(!names.contains(&"statement".to_string()), "{names:?}");
        let statement = json!([{ "op": "set_state", "id": "mix", "prop": "layout", "value": "statement" }]);
        let refused = s.tool("deck_patch", json!({ "ops": statement }), by).unwrap();
        let said: serde_json::Value = serde_json::from_str(&refused.result).unwrap();
        assert_eq!((said["applied"].as_bool(), refused.edited), (Some(false), false), "{said}");
    }

    /// A chart inserted from a data source reads what the inspector chooses (PLAN 2.41): a field
    /// from the columns of its data that its channel can read, and another source, which points
    /// what that source cannot serve again; each one patch by `user`, validated and linted as
    /// the editor's are, and drawn.
    #[cfg(feature = "editor")]
    #[test]
    fn a_chart_inserted_from_its_data_reads_what_the_inspector_chooses() {
        use scaena_core::choices::Takes;
        use serde_json::json;
        let mut s = revenue();
        let by = assistant::Caller { author: "user", at: None };
        let applied = |s: &mut Session, ops: serde_json::Value| {
            let called = s.tool("deck_patch", json!({ "ops": ops }), by).unwrap();
            let said: serde_json::Value = serde_json::from_str(&called.result).unwrap();
            assert_eq!(said["applied"], true, "{said}");
        };
        let field = |s: &Session, prop: &str| {
            let offered = s.choices("revenue", "q3-chart").unwrap();
            offered.fields.into_iter().find(|f| f.prop == prop).unwrap_or_else(|| panic!("no {prop}"))
        };
        let words = |s: &Session, prop: &str| match field(s, prop).takes {
            Takes::Word { words } => words,
            takes => panic!("{prop}: {takes:?}"),
        };
        let drawn = |s: &mut Session| s.frame("revenue", f64::INFINITY).unwrap().digest().unwrap();

        // The chart of `q3`, its quarters grouped by product, about the middle of the canvas.
        let offered = s.inserts();
        let n = offered.iter().position(|i| i.label == "Chart · q3").expect("a chart of each source");
        assert!(offered.iter().any(|i| i.label == "Table · q3"));
        let added = s.inserting("revenue", n, [960.0, 540.0], None).unwrap();
        assert_eq!(added.id, "q3-chart");
        applied(&mut s, json!(added.patch));
        assert_eq!(field(&s, "series/field").value, Some(json!("product")));
        assert_eq!(words(&s, "y/field"), ["revenue", "customers"], "a y reads numbers");

        // Customers, not revenue: drawn otherwise.
        let before = drawn(&mut s);
        let customers = json!([{ "op": "choose", "node": "q3-chart", "prop": "y/field", "value": "customers", "state": "revenue" }]);
        applied(&mut s, customers);
        assert_eq!(field(&s, "y/field").value, Some(json!("customers")));
        assert_ne!(drawn(&mut s), before);

        // Another source, of other columns: the chart reads its segments and their sales, and
        // its series, which that source has no column for, goes.
        let source = json!([{ "op": "add", "path": "/data/segments", "value": {
            "source": { "inline": [
                { "segment": "Core", "sales": 30.1 },
                { "segment": "Pro", "sales": 21.4 },
                { "segment": "Enterprise", "sales": 15.2 },
            ] },
            "schema": { "segment": "string", "sales": "number" },
        } }]);
        applied(&mut s, source);
        assert_eq!(words(&s, "data"), ["@q3", "@segments"]);
        let segments =
            json!([{ "op": "choose", "node": "q3-chart", "prop": "data", "value": "@segments", "state": "revenue" }]);
        applied(&mut s, segments);
        assert_eq!(
            (field(&s, "x/field").value, field(&s, "y/field").value),
            (Some(json!("segment")), Some(json!("sales")))
        );
        assert!(field(&s, "series/field").value.is_none());
        assert_eq!(words(&s, "x/field"), ["segment", "sales"]);
        drawn(&mut s);
    }

    /// Every insert the torture deck's theme and bundle offer makes a patch the deck takes, one
    /// after another, in a state laid out by the theme's grid (PLAN 2.34): each node is valid
    /// as `add_node` adds it, and lands on the grid or fills its slot. Each is validated as
    /// `deck_patch` validates a patch, which refuses one only for what validation finds, but
    /// not linted: linting the whole torture deck for each would take minutes.
    #[cfg(feature = "editor")]
    #[test]
    fn every_insert_offered_is_a_patch_the_deck_takes() {
        let mut s = torture();
        let offered = s.inserts();
        assert!(offered.iter().any(|i| i.node["type"] == "image"), "the torture bundle's PNG is offered");
        assert!(offered.iter().any(|i| i.node["type"] == "chart"), "a chart of a data source (PLAN 2.41)");
        assert!(offered.iter().any(|i| i.node["type"] == "table"), "and a table");
        for (n, insert) in offered.iter().enumerate() {
            let added =
                s.inserting("axes", n, [700.0, 400.0], None).unwrap_or_else(|e| panic!("{}: {e}", insert.label));
            let made = s.typed(&serde_json::json!(added.patch), None);
            assert!(made.unwrap_or_else(|e| panic!("{}: {e}", insert.label)), "{}: the deck took it", insert.label);
            assert!(s.deck.nodes.contains_key(&added.id), "{}", insert.label);
        }
    }

    /// A state reads as a single-file export reads it (PLAN 2.5, 2.8): these are what `scaena
    /// export --format html` writes for the revenue example's states. In another format the
    /// same nodes read, in that format's paint order.
    #[test]
    fn each_state_reads_as_a_single_file_reads_it() {
        let mut s = revenue();
        let chart = r#"<div role="img" data-node="rev" aria-label="Quarterly revenue by product, Q4 2025 through Q3 2026."></div>"#;
        let note = r#"<p data-node="note">Revenue in $M. Enterprise recognized on delivery.</p>"#;
        let read = [
            (
                "intro",
                r#"<h1 data-node="title">Q3 Review</h1><h2 data-node="subtitle">This quarter changed the shape of the business.</h2>"#.to_string(),
            ),
            ("revenue", format!(r#"<h1 data-node="title">Revenue doubled</h1>{chart}{note}"#)),
            ("mix", format!(r#"<h1 data-node="title">…and the mix shifted</h1>{chart}{note}"#)),
            ("close", r#"<h1 data-node="title">Thank you</h1>"#.to_string()),
        ];
        for (state, expected) in &read {
            assert_eq!(&s.reading(state).unwrap(), expected, "{state}");
        }
        s.set_format(Some("9:16")).unwrap();
        let tall = s.reading("revenue").unwrap();
        for node in ["title", "rev", "note"] {
            assert!(tall.contains(&format!(r#"data-node="{node}""#)), "{node} reads in 9:16: {tall}");
        }
        assert!(matches!(s.reading("nowhere"), Err(Error::Engine(EngineError::UnknownState(_)))));
    }

    /// A click on a link at rest goes where it says (PLAN 2.70): the torture deck's `links`
    /// case, its web address and its state; nothing off the link.
    #[test]
    fn a_link_is_found_where_it_is_drawn() {
        use scaena_core::displaylist::LinkTarget;
        let mut s = torture();
        let links = s.frame("links", f64::INFINITY).unwrap().links();
        assert_eq!(links.len(), 3);
        let middle = |l: &scaena_core::displaylist::LinkArea| {
            let [x, y, w, h] = l.bounds();
            [x + w / 2.0, y + h / 2.0]
        };
        assert_eq!(
            s.link_at("links", middle(&links[0])).unwrap(),
            Some(LinkTarget::Href("https://example.com/scaena/method".into()))
        );
        assert_eq!(s.link_at("links", middle(&links[2])).unwrap(), Some(LinkTarget::State("shapes".into())));
        assert_eq!(s.link_at("links", [5.0, 5.0]).unwrap(), None);
        assert_eq!(serde_json::to_string(&LinkTarget::State("shapes".into())).unwrap(), r#"{"state":"shapes"}"#);
    }

    #[test]
    fn a_deck_that_draws_with_other_files_builds_the_engine_again() {
        let mut s = torture();
        let drawn = s.frame("images", f64::INFINITY).unwrap().digest().unwrap();
        // A file the deck does not name waits: the engine stands.
        let card = std::fs::read(format!("{BUNDLE}/assets/test-card.png")).unwrap();
        s.add_file("assets/copy.png", card);
        assert!(s.engine.is_some());
        // A deck that shows it builds the engine again, and draws it: the same picture.
        let rename = |deck: &Deck, from: &str, to: &str| {
            let json = deck.to_json().unwrap().replace(from, to);
            Deck::from_json(&json).unwrap()
        };
        s.set_deck(rename(&s.deck, "assets/test-card.png", "assets/copy.png"));
        assert!(s.engine.is_none());
        assert_eq!(s.frame("images", f64::INFINITY).unwrap().digest().unwrap(), drawn);
        // One it names that was never handed over is named in the error.
        s.set_deck(rename(&s.deck, "assets/copy.png", "assets/absent.png"));
        let err = s.frame("images", f64::INFINITY).unwrap_err();
        assert!(matches!(&err, Error::Missing(p) if p == "assets/absent.png"), "{err}");
        assert_eq!(s.states().len(), 73);
    }

    /// A pen's drawing and an icon are each a path on a view (PLAN 2.104, 2.114): the drawing,
    /// stroked, is a Drawing, which Insert › Icon… adds an icon beside rather than replaces; the
    /// icon, filled, is an icon.
    #[cfg(feature = "editor")]
    #[test]
    fn a_drawing_is_a_drawing_and_an_icon_an_icon() {
        let by = || assistant::Caller { author: "user", at: None };
        let mut s = revenue();
        let drawn = s.inking("revenue", &[[100.0, 100.0], [300.0, 200.0]], None).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": drawn.patch }), by()).unwrap();
        assert_eq!(s.choices("revenue", &drawn.id).unwrap().noun.as_deref(), Some("Drawing"));
        let icon = scaena_core::inserts::Icon {
            name: "rocket".into(),
            path: "M16 16L240 16L128 240Z".into(),
            view: [0.0, 0.0, 256.0, 256.0],
        };
        let added = s.inserting_icon("revenue", &icon, [900.0, 500.0]).unwrap();
        s.tool("deck_patch", serde_json::json!({ "ops": added.patch }), by()).unwrap();
        assert_eq!(s.choices("revenue", &added.id).unwrap().noun.as_deref(), Some("Icon"));
    }

    /// A chart's marks and the rows of its source (PLAN 2.64): each bar of the revenue chart is
    /// the row of `q3` its sheet shows as that quarter and product; a row marks its bar, and a
    /// point on the bar names the row, in the format shown.
    #[cfg(feature = "editor")]
    #[test]
    fn each_mark_is_the_row_of_its_source_it_was_made_from() {
        let mut s = revenue();
        let sheet = s.data_sheet("q3").unwrap().0;
        let mut rects = Vec::new();
        for (row, cells) in sheet.rows.iter().enumerate() {
            let marks = s.marks_of("revenue", "q3", &[row]).unwrap();
            let [mark] = &marks[..] else { panic!("row {row}: {marks:?}") };
            assert_eq!((mark.node.as_str(), mark.rows.as_slice()), ("rev", [row].as_slice()));
            assert_eq!(mark.key, format!("{}\u{1f}{}", cells[0], cells[1]), "quarter and product");
            let [x, y, w, h] = mark.rect;
            let found = s.mark_at("revenue", [x + w / 2.0, y + h / 2.0]).unwrap();
            assert_eq!(found.as_ref(), Some(mark), "the bar's middle names its row");
            rects.push(mark.rect);
        }
        // Nothing reads `q3` in the intro, and no row is past its last.
        assert!(s.marks_of("intro", "q3", &[0]).unwrap().is_empty());
        assert!(s.marks_of("revenue", "q3", &[sheet.rows.len()]).unwrap().is_empty());
        // In 9:16 the chart is laid out again: each row's bar stands elsewhere, made from the same row.
        s.set_format(Some("9:16")).unwrap();
        for (row, rect) in rects.iter().enumerate() {
            let marks = s.marks_of("revenue", "q3", &[row]).unwrap();
            assert_eq!(marks.len(), 1);
            assert_ne!(&marks[0].rect, rect, "row {row}");
            let [x, y, w, h] = marks[0].rect;
            let found = s.mark_at("revenue", [x + w / 2.0, y + h / 2.0]).unwrap().unwrap();
            assert_eq!(found.rows, [row]);
        }
    }
}

#[cfg(all(test, feature = "editor"))]
mod shipped {
    use super::*;
    use serde_json::json;

    /// A new deck in the theme that ships as `theme` (`salon.theme.json`), as New makes one, a
    /// slide started in its `layout` after the first: the session, and the slide's state.
    pub(crate) fn started(theme: &str, layout: &str) -> (Session, String) {
        let examples = std::path::Path::new("../../docs/examples");
        let fonts: BTreeMap<String, Vec<u8>> =
            ["Fraunces-VF.ttf", "Fraunces-Italic-VF.ttf", "InstrumentSerif-Regular.ttf"]
                .into_iter()
                .chain(["InstrumentSerif-Italic.ttf", "Inter-VF.ttf", "Inter-Italic-VF.ttf"])
                .chain(["JetBrainsMono-VF.ttf", "JetBrainsMono-Italic-VF.ttf"])
                .map(|f| (format!("fonts/{f}"), std::fs::read(examples.join("fonts").join(f)).unwrap()))
                .collect();
        let text = std::fs::read_to_string(examples.join("themes").join(theme)).unwrap();
        let mut s = Session::create(theme, &text, &fonts, "Field notes").unwrap();
        let first = s.states()[0].clone();
        let started = s.starting(&first, Some(layout)).unwrap();
        s.tool("deck_patch", json!({ "ops": started.patch }), assistant::Caller { author: "user", at: None }).unwrap();
        (s, started.id)
    }

    /// ⌘B on words of a Salon headline, set in Instrument Serif, a family of one weight: the
    /// words are set in its weight, none synthesized, and lint says so (W232). The slide draws,
    /// every edit after it is made, and ⌘B takes the weight away again.
    #[test]
    fn a_bold_word_in_a_family_of_one_weight_is_set_in_its_weight() {
        let (mut s, state) = started("salon.theme.json", "title");
        let by = assistant::Caller { author: "user", at: None };
        let look = s.bolding(&state, "title-title", 0, 3).unwrap();
        assert_eq!(look, json!({ "style/weight": 700 }));
        let op =
            json!([{ "op": "style_text", "node": "title-title", "state": state, "from": 0, "to": 3, "look": look }]);
        assert!(s.typed(&op, None).unwrap());
        s.frame(&state, f64::INFINITY).expect("the slide draws");
        let source = s.source();
        assert!(s.compile(&source).valid);
        let linted = s.lint(Some(&state), None).unwrap();
        let said: Vec<(&str, &str)> =
            linted.findings.iter().map(|f| (f.finding.code.as_str(), f.finding.message.as_str())).collect();
        assert!(said.iter().any(|(code, message)| *code == "W232" && message.contains("`title-title`")), "{said:?}");
        let choose = json!({ "ops": [{ "op": "choose", "node": "title-subtitle", "prop": "align/x", "value": "center", "state": state }] });
        s.tool("deck_patch", choose, by).expect("another edit is made");
        assert_eq!(s.bolding(&state, "title-title", 0, 3).unwrap(), json!({ "style/weight": null }), "⌘B again");
    }

    /// An icon copied and pasted where an empty place for one stands fills it, as Insert does
    /// (PLAN G.23, SPEC §3.6): on a slide in Icon Columns, its first icon taken out.
    #[test]
    fn a_pasted_icon_fills_the_empty_place_for_one() {
        let (mut s, state) = started("dusk.theme.json", "icon-columns");
        let by = assistant::Caller { author: "user", at: None };
        let snaps = scaena_core::resolve_states(&s.deck).unwrap();
        let shown = &snaps.iter().find(|x| x.state_id == state).unwrap().nodes;
        let in_place = |place: &str| {
            let found = shown.iter().find(|(_, p)| p.get("at").and_then(|at| at.get("in")) == Some(&json!(place)));
            found.map(|(id, _)| id.clone()).unwrap()
        };
        let (first, second) = (in_place("first-icon"), in_place("second-icon"));
        let deleted = s.deleting(&state, &[first.as_str()], false).unwrap();
        s.tool("deck_patch", json!({ "ops": deleted }), by).unwrap();
        let clip = s.copying(&state, &[second.as_str()]).unwrap();
        // The first third's place for an icon, about (392, 388), as the browser's Insert fills it.
        let pasted = s.pasting(&clip, &state, [392.0, 388.0]).unwrap();
        let place = pasted.patch.iter().find(|op| op["op"] == "place").unwrap();
        assert_eq!(place["at"]["in"], "first-icon", "{:?}", pasted.patch);
    }
}

/// What the editor's gestures make (ADR-0013): each patch as a presentation app makes the edit,
/// on the decks in `docs/examples/`, and what a gesture costs on a long one.
#[cfg(all(test, feature = "editor"))]
mod gestures {
    use super::*;
    use scaena_ops::arrange::{Align, How};
    use scaena_ops::inspect::SnapMode;
    use serde_json::{Value, json};

    const EXAMPLES: &str = "../../docs/examples";

    /// The deck `docs/examples/{name}.deck.json` with every file it names handed over: its
    /// theme, its fonts, its pictures, and its data.
    fn example(name: &str) -> Session {
        let deck = std::fs::read_to_string(format!("{EXAMPLES}/{name}.deck.json")).unwrap();
        let json: Value = serde_json::from_str(&deck).unwrap();
        let theme_path = json["theme"].as_str().unwrap().to_string();
        let theme = std::fs::read_to_string(format!("{EXAMPLES}/{theme_path}")).unwrap();
        let mut s = Session::new(&deck, &theme).unwrap();
        s.add_file(&theme_path, theme.into_bytes());
        let fonts = json["fonts"].as_array().into_iter().flatten().filter_map(|f| f["file"].as_str());
        let data = json["data"].as_object().into_iter().flatten().filter_map(|(_, d)| d["source"].as_str());
        let named: Vec<String> = fonts.chain(data).map(String::from).chain(s.image_files()).collect();
        for path in named {
            s.add_file(&path, std::fs::read(format!("{EXAMPLES}/{path}")).unwrap());
        }
        s
    }

    /// The torture deck, with every file it names.
    fn torture() -> Session {
        let bundle = "../../tests/fixtures/torture.scaena";
        let read = |p: &str| std::fs::read_to_string(format!("{bundle}/{p}")).unwrap();
        let mut s = Session::new(&read("deck.json"), &read("theme.json")).unwrap();
        let deck: Value = serde_json::from_str(&read("deck.json")).unwrap();
        let fonts = deck["fonts"].as_array().into_iter().flatten().filter_map(|f| f["file"].as_str());
        let data = deck["data"].as_object().into_iter().flatten().filter_map(|(_, d)| d["source"].as_str());
        let named: Vec<String> = fonts.chain(data).map(String::from).chain(s.image_files()).collect();
        for path in named {
            s.add_file(&path, std::fs::read(format!("{bundle}/{path}")).unwrap());
        }
        s
    }

    fn by() -> assistant::Caller<'static> {
        assistant::Caller { author: "user", at: None }
    }

    fn said(findings: &[Value]) -> Vec<String> {
        findings.iter().map(|f| format!("{} {} {} {}", f["code"], f["state"], f["node"], f["message"])).collect()
    }

    /// A gesture on a deck of 38 states (higher-ed) is linted with the session's engine on the
    /// states it reaches: what it adds there is what the whole deck's lint adds, and it costs what
    /// those states cost, a fraction of what linting the whole deck before and after costs.
    #[test]
    fn a_gesture_on_a_long_deck_costs_what_the_states_it_changes_cost() {
        let mut s = example("higher-ed");
        assert_eq!(s.states().len(), 38);
        // The canvas has drawn the cover: the engine is built, its pictures decoded.
        s.frame("cover", f64::INFINITY).unwrap();
        let made = |s: &mut Session, ops: &Value| {
            let started = std::time::Instant::now();
            let (whole, _) = scaena_ops::patch::patching(&s.bundle(), ops, None).unwrap();
            let whole_took = started.elapsed();
            let source = s.source();
            let started = std::time::Instant::now();
            let called = s.tool("deck_patch", json!({ "ops": ops }), by()).unwrap();
            let took = started.elapsed();
            assert!(called.edited);
            s.compile(&source);
            (
                serde_json::from_str::<Value>(&called.result).unwrap(),
                serde_json::to_value(&whole).unwrap(),
                took,
                whole_took,
            )
        };
        // The subtitle moved down a row, as an arrow key moves it, three times over, each from the
        // deck as it was: the quickest of each kept, so a pause on a busy machine decides nothing.
        let [x, y, w, h] = s.targets("cover", "cover-sub").unwrap().cell;
        let moved = s.snap("cover", "cover-sub", SnapMode::Move, [x, y + 80.0, w, h], false).unwrap().unwrap();
        let timed: Vec<_> = (0..3).map(|_| made(&mut s, &json!(moved.patch))).collect();
        let (scoped, whole, _, _) = &timed[0];
        assert_eq!(scoped["states"], json!(["cover"]));
        assert_eq!(said(scoped["added"].as_array().unwrap()), said(whole["added"].as_array().unwrap()));
        let took = timed.iter().map(|t| t.2).min().unwrap();
        let whole_took = timed.iter().map(|t| t.3).min().unwrap();
        eprintln!("a move on higher-ed's cover: {took:?} in the session, {whole_took:?} linting the whole deck twice");
        // A session that linted the whole deck would take about as long as the whole deck linted
        // twice; one that lints the state the move changes takes well under half of it.
        assert!(took * 2 < whole_took, "{took:?} against {whole_took:?}");
        // Its words too long for its box: what the whole deck's lint adds, and nothing else.
        let long = json!([{ "op": "set_text", "node": "cover-sub", "text": "W".repeat(400) }]);
        let (scoped, whole, _, _) = made(&mut s, &long);
        assert!(said(whole["added"].as_array().unwrap()).iter().any(|f| f.starts_with("\"E100\"")), "{whole}");
        assert_eq!(said(scoped["added"].as_array().unwrap()), said(whole["added"].as_array().unwrap()));
        assert_eq!(said(scoped["removed"].as_array().unwrap()), said(whole["removed"].as_array().unwrap()));
    }

    /// A card copied or duplicated declares what it holds in the order the card does, so its copy
    /// stacks and draws as the card: the tag's label over the tag, not under it.
    #[test]
    fn a_copy_holds_what_it_holds_in_the_order_the_node_does() {
        let mut t = torture();
        let declared = |s: &Session, of: &[&str]| -> Vec<String> {
            s.deck.nodes.keys().filter(|id| of.contains(&id.as_str())).cloned().collect()
        };
        let card = declared(&t, &["card", "card-photo", "card-tag", "card-tag-label"]);
        assert_eq!(card[0], "card");
        let clip = t.copying("containers", &["card"]).unwrap();
        assert_eq!(clip.nodes.keys().cloned().collect::<Vec<_>>(), card);
        let copy = t.duplicating("containers", "card").unwrap();
        assert!(t.typed(&json!(copy.patch), None).unwrap(), "the deck takes {:?}", copy.patch);
        let copies: Vec<String> = card.iter().map(|id| format!("{id}-2")).collect();
        let copies: Vec<&str> = copies.iter().map(String::as_str).collect();
        assert_eq!(declared(&t, &copies), copies, "declared as the card's are");
        // In higher-ed's risk cards, a stack, the copy's name stands over its sentence.
        let mut s = example("higher-ed");
        let state = s.deck.states.iter().find(|st| st.props.contains_key("risk-c1")).unwrap().id.clone();
        let copy = s.duplicating(&state, "risk-c1").unwrap();
        s.tool("deck_patch", json!({ "ops": copy.patch }), by()).unwrap();
        let boxes = s.boxes(&state).unwrap();
        let top = |n: &str| boxes.iter().find(|b| b.node == n).unwrap().rect[1];
        assert!(top("risk-c1-name") < top("risk-c1-what"), "the card as it was");
        assert!(top("risk-c1-name-2") < top("risk-c1-what-2"), "and its copy");
    }

    /// Several aligned on their middles share one line, though the grid's tracks would leave a box
    /// an odd number of columns wide half a column off it: higher-ed's cover.
    #[test]
    fn several_aligned_on_their_middles_share_one_line() {
        let mut s = example("higher-ed");
        let nodes = ["cover-title".to_string(), "cover-art".to_string(), "cover-sub".to_string()];
        for (edge, axis) in [(Align::Center, 0), (Align::Middle, 1)] {
            let arranged = s.arranging("cover", &nodes, How::Align(edge), false).unwrap().unwrap();
            let lines: Vec<f32> = arranged.landed.iter().map(|l| l.cell[axis] + l.cell[axis + 2] / 2.0).collect();
            assert!(lines.iter().all(|l| (l - lines[0]).abs() <= 1.0), "{edge:?}: {lines:?}");
            let source = s.source();
            s.tool("deck_patch", json!({ "ops": arranged.patch }), by()).unwrap();
            let boxes = s.boxes("cover").unwrap();
            let drawn: Vec<f32> = (nodes.iter())
                .map(|n| boxes.iter().find(|b| &b.node == n).map(|b| b.rect[axis] + b.rect[axis + 2] / 2.0).unwrap())
                .collect();
            assert!(drawn.iter().all(|l| (l - drawn[0]).abs() <= 1.0), "{edge:?} drawn: {drawn:?}");
            s.compile(&source);
        }
    }

    /// A copy of a title as wide as the grid goes where it covers the least of the title, so the
    /// two read apart, not a column or two across with its words on the title's.
    #[test]
    fn a_wide_title_duplicated_goes_where_it_covers_the_least_of_it() {
        let examples = std::path::Path::new(EXAMPLES);
        let fonts: BTreeMap<String, Vec<u8>> = (std::fs::read_dir(examples.join("fonts")).unwrap())
            .filter_map(|f| f.ok().map(|f| f.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "ttf"))
            .map(|p| (format!("fonts/{}", p.file_name().unwrap().to_str().unwrap()), std::fs::read(p).unwrap()))
            .collect();
        let dusk = std::fs::read_to_string(examples.join("themes/dusk.theme.json")).unwrap();
        let mut s = Session::create("dusk.theme.json", &dusk, &fonts, "Scaena!").unwrap();
        let blank = s.states()[0].clone();
        let started = s.starting(&blank, Some("title")).unwrap();
        let mut ops = started.patch.clone();
        ops.push(json!({ "op": "remove_state", "id": blank }));
        s.tool("deck_patch", json!({ "ops": ops }), by()).unwrap();
        let state = started.id;
        let snaps = scaena_core::resolve_states(&s.deck).unwrap();
        let title = (snaps[0].nodes.iter())
            .find(|(_, p)| p.get("at").and_then(|a| a.get("in")) == Some(&json!("title")))
            .map(|(id, _)| id.clone())
            .unwrap();
        let [x, y, w, h] = s.targets(&state, &title).unwrap().cell;
        let copy = s.duplicating(&state, &title).unwrap();
        let c = copy.cell;
        let over =
            ((c[0] + c[2]).min(x + w) - c[0].max(x)).max(0.0) * ((c[1] + c[3]).min(y + h) - c[1].max(y)).max(0.0);
        assert!(over < 0.5 * w * h, "{c:?} covers {:.0}% of the title at {:?}", 100.0 * over / (w * h), [x, y, w, h]);
        assert!(c[1] > y, "it goes down: {c:?}");
    }

    /// A new deck's title slide, in each theme that ships here, opens as the New dialog draws the
    /// theme: the backdrop in the place for a picture, so lint finds no place left empty there
    /// (W304), where Add Slide's start of the same layout leaves it waiting.
    #[cfg(feature = "editor")]
    #[test]
    fn a_new_decks_title_slide_has_its_backdrop_and_no_empty_place() {
        let examples = std::path::Path::new(EXAMPLES);
        let fonts: BTreeMap<String, Vec<u8>> = (std::fs::read_dir(examples.join("fonts")).unwrap())
            .filter_map(|f| f.ok().map(|f| f.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "ttf"))
            .map(|p| (format!("fonts/{}", p.file_name().unwrap().to_str().unwrap()), std::fs::read(p).unwrap()))
            .collect();
        for theme in ["dusk", "ember", "salon"] {
            let file = format!("{theme}.theme.json");
            let text = std::fs::read_to_string(examples.join("themes").join(&file)).unwrap();
            let made = |start: fn(&Session, &str) -> scaena_ops::states::AddedState| {
                let mut s = Session::create(&file, &text, &fonts, "Harbor").unwrap();
                let blank = s.states()[0].clone();
                let started = start(&s, &blank);
                let mut ops = started.patch.clone();
                ops.push(json!({ "op": "remove_state", "id": blank }));
                s.tool("deck_patch", json!({ "ops": ops }), by()).unwrap();
                // Every text's words typed over, as a person writing the slide does.
                let snaps = scaena_core::resolve_states(&s.deck).unwrap();
                let typed: Vec<serde_json::Value> = (snaps[0].nodes.iter())
                    .filter_map(|(id, p)| {
                        let said = p.get("text")?.as_str()?.chars().count();
                        let words = "The harbor came back";
                        Some(json!({ "op": "replace_text", "node": id, "state": started.id, "from": 0, "to": said, "text": words }))
                    })
                    .collect();
                assert!(!typed.is_empty(), "{theme}: the title slide has words to type over");
                s.tool("deck_patch", json!({ "ops": typed }), by()).unwrap();
                let lint = s.tool("deck_lint", json!({}), by()).unwrap();
                let lint: serde_json::Value = serde_json::from_str(&lint.result).unwrap();
                let empty: Vec<serde_json::Value> = (lint["findings"].as_array().unwrap().iter())
                    .filter(|f| f["state"] == started.id && f["code"] == "W304")
                    .cloned()
                    .collect();
                let backdrop = (snaps[0].nodes.iter()).any(|(id, p)| {
                    p.get("at").and_then(|a| a.get("in")) == Some(&json!("art"))
                        && s.deck.nodes.get(id).is_some_and(|n| n.node_type == scaena_core::document::NodeType::Shader)
                });
                (empty, backdrop)
            };
            let (empty, backdrop) = made(|s, blank| s.titling(blank).unwrap());
            assert!(empty.is_empty() && backdrop, "{theme}'s new deck: {empty:#?}, backdrop {backdrop}");
            let (empty, backdrop) = made(|s, blank| s.starting(blank, Some("title")).unwrap());
            assert!(empty.len() == 1 && !backdrop, "{theme}'s title started by Add Slide waits: {empty:#?}");
        }
    }

    /// A deck compiled valid is validated once: what the compile found is what validation finds
    /// in the deck shown, so a gesture's patch and the lint after it take that, and a patch made
    /// so says what one that validates the deck again says. A file handed over or taken out, or
    /// another deck shown, lets it go.
    #[test]
    fn a_deck_compiled_valid_is_validated_once() {
        let decks = ["higher-ed", "trails", "revenue", "charts", "ridgeline"].map(|name| (name, example(name)));
        for (name, mut s) in decks.into_iter().chain([("torture", torture())]) {
            let source = s.source();
            assert!(s.compile(&source).valid, "{name}");
            let json = s.deck.to_json().unwrap();
            let fresh = scaena_core::validate::validate_bundle(&json, &editor::Handed(&s.files)).unwrap();
            assert_eq!(s.validated.as_ref(), Some(&fresh), "{name}");
            let state = s.deck.states[0].id.clone();
            let shown = scaena_core::resolve_states(&s.deck).unwrap().swap_remove(0).nodes;
            let text = |id: &&String| s.deck.nodes[*id].node_type == scaena_core::document::NodeType::Text;
            let node = shown.keys().find(text).unwrap().clone();
            let ops = json!([{ "op": "set_text", "node": node, "text": "W".repeat(400) }, { "op": "hide_node", "node": node, "state": state }]);
            let (kept, _) = scaena_ops::patch::typing(&s.bundle(), &ops, None, s.validated.clone()).unwrap();
            let (again, _) = scaena_ops::patch::typing(&s.bundle(), &ops, None, None).unwrap();
            assert_eq!(serde_json::to_value(&kept).unwrap(), serde_json::to_value(&again).unwrap(), "{name}");
        }
        let mut s = example("higher-ed");
        let source = s.source();
        s.compile(&source);
        let picture = s.files[&s.image_files()[0]].clone();
        s.add_file("assets/spare.png", picture);
        assert_eq!(s.validated, None, "a file handed over");
        s.compile(&source);
        s.remove_file("assets/spare.png").unwrap();
        assert_eq!(s.validated, None, "a file taken out");
        s.compile(&source);
        s.set_deck(s.deck.clone());
        assert_eq!(s.validated, None, "a deck shown");
    }
}
