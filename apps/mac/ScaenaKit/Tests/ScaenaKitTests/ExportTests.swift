import Foundation
import ScaenaKit
import Testing

/// The deck's exports (PLAN 3.8): the PDF `scaena export` writes, which the app shares, shows in
/// Quick Look, and saves; and a state at rest as a PNG the width asked.
@Test func theDeckExportsAsTheCLIWritesIt() throws {
    let session = try ScaenaSession(directory: b1)
    let pdf = try session.pdf()
    #expect(pdf.starts(with: Array("%PDF-".utf8)), "a PDF")
    // With the presenter's notes: each slide smaller with its notes under it, other pages.
    let noted = try session.pdf(notes: true)
    #expect(noted.starts(with: Array("%PDF-".utf8)) && noted != pdf, "a PDF with notes")
    let png = try session.png("cover", width: 640)
    #expect(png.starts(with: [0x89, 0x50, 0x4E, 0x47]), "a PNG")
    let width = png[16..<20].reduce(0) { $0 << 8 | Int($1) }
    #expect(width == 640)
    #expect(throws: ScaenaError.self) { try session.png("cover", width: 0) }
    #expect(throws: ScaenaError.self) { try session.png("no-such-state", width: 100) }
}

/// The deck as one HTML file that plays offline, as Export To › HTML… saves it, where the engine
/// carries the web player; else an error that says so, never a page that cannot play (lift-up
/// 20261031 FUNC-3).
@Test func theDeckExportsAsOneHTMLFileWhereThePlayerIsCarried() throws {
    let session = try ScaenaSession(directory: b1)
    if ScaenaSession.carriesPlayer {
        let page = String(decoding: try session.html(name: "B1"), as: UTF8.self)
        #expect(page.lowercased().hasPrefix("<!doctype html"), "a web page")
    } else {
        #expect(throws: ScaenaError.self) { try session.html(name: "B1") }
    }
}

/// An export made away from the window is drawn in the format the window shows, as the browser's
/// Export… makes it ("in 9:16"): the snapshot's session lays out in it, so the PNG is the format's,
/// and the deck's own canvas where that is shown.
@Test func anExportIsMadeInTheFormatTheWindowShows() async throws {
    let session = try ScaenaSession(directory: tortureDeck)
    let own = try session.png("images", width: 320)
    try session.setFormat("9:16")
    let tall = try session.png("images", width: 320)
    #expect(tall != own, "9:16 lays the state out otherwise")
    #expect(try await session.snapshot().exported(.png(state: "images", width: 320)) == tall)
    try session.setFormat(nil)
    #expect(try await session.snapshot().exported(.png(state: "images", width: 320)) == own)
}

/// Whether any slide has notes, which the window asks before a PDF with the notes is made where
/// none has, as the browser's Export… says (editor dogfood 2): B1 has none, the torture deck many.
@Test func aDeckSaysWhetherAnySlideHasNotesBeforeAPDFWithThemIsMade() throws {
    #expect(!DeckEditor(session: try ScaenaSession(directory: b1)).noted, "B1's slides have no notes")
    #expect(DeckEditor(session: try ScaenaSession(directory: tortureDeck)).noted, "the torture deck's do")
}

/// A single HTML file keeps the speaker notes only where they are asked for (lift-up 20261025
/// SEC-3): Export To › HTML… makes the file the room is sent, and HTML with Notes… the one that
/// keeps them, as the browser's Export… makes each, away from the window as the session makes it.
@Test func aSingleHTMLFileKeepsTheNotesOnlyWhereAsked() async throws {
    guard ScaenaSession.carriesPlayer else { return }
    let session = try ScaenaSession(directory: tortureDeck)
    let room = try session.html(name: "Torture")
    let kept = try session.html(name: "Torture", notes: true)
    #expect(room != kept, "the notes are kept only where asked")
    let snapshot = try session.snapshot()
    #expect(try await snapshot.exported(.html(name: "Torture")) == room)
    #expect(try await snapshot.exported(.html(name: "Torture", notes: true)) == kept)
}

/// A PNG's width read as the browser's Export… field reads it, and the PNG made at it: a whole
/// number from 1 to 8192 pixels, the height keeping the canvas's aspect (lift-up 20261031 FUNC-2).
@Test func aPNGIsMadeAtTheWidthItsSheetAsks() async throws {
    #expect(PNGWidth.width("1280") == 1280 && PNGWidth.width(" 640 ") == 640 && PNGWidth.width("1") == 1 && PNGWidth.width("8192") == 8192)
    #expect(PNGWidth.width("0") == nil && PNGWidth.width("8193") == nil)
    #expect(PNGWidth.width("12.5") == nil && PNGWidth.width("wide") == nil)
    #expect(PNGWidth.width("1e30") == nil && PNGWidth.width("-1e30") == nil && PNGWidth.width("99999999999999999999") == nil && PNGWidth.width("1e308") == nil)
    let made = PNGWidth.pixels(width: 640, canvas: CGSize(width: 1920, height: 1080))
    #expect(made.width == 640 && made.height == 360, "\(made)")
    let session = try ScaenaSession(directory: b1)
    let png = try await session.snapshot().exported(.png(state: "cover", width: 640))
    // A PNG's header says its size: its width and height, big-endian, after its signature and
    // the IHDR chunk's length and type.
    let size = { (at: Int) in png[at..<(at + 4)].reduce(0) { $0 << 8 | Int($1) } }
    #expect(size(16) == 640 && size(20) == 360, "\(size(16)) × \(size(20))")
}

/// Every slide as PNGs in one zip, each named by its number (PLAN 2.122), as Share offers it.
@Test func everySlideExportsAsPNGsInOneZip() throws {
    let session = try ScaenaSession(directory: b1)
    let zipped = try session.slides(width: 320, name: "B1")
    #expect(zipped.starts(with: [0x50, 0x4B, 0x03, 0x04]), "a zip")
    #expect(zipped.range(of: Data("B1 - Slide 1.png".utf8)) != nil, "its first slide, by its number")
    #expect(throws: ScaenaError.self) { try session.slides(width: 0, name: "B1") }
}

/// An export for the Share sheet or Quick Look is written into a folder of its own, taken away
/// once it is shared or seen, and what a quit left is swept as the app starts once it is older than
/// a day (lift-up REL-5); nothing else in the folder is touched.
@Test func anExportsFolderIsTakenAwayOnceDoneAndOldOnesAreSwept() throws {
    let room = FileManager.default.temporaryDirectory.appending(path: "exports-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: room, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: room) }
    let other = room.appending(path: "Kept")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)

    let shared = try ExportFolders.write(Data("%PDF-".utf8), named: "Deck.pdf", in: room)
    #expect(try Data(contentsOf: shared) == Data("%PDF-".utf8))
    #expect(shared.deletingLastPathComponent().lastPathComponent.hasPrefix(ExportFolders.prefix))
    ExportFolders.remove(shared)
    #expect(!FileManager.default.fileExists(atPath: shared.deletingLastPathComponent().path))
    // A URL in no export folder takes nothing away.
    ExportFolders.remove(other.appending(path: "Deck.pdf"))
    #expect(FileManager.default.fileExists(atPath: other.path))

    let left = try ExportFolders.write(Data([1]), named: "Deck - Slides.zip", in: room)
    #expect(ExportFolders.sweep(now: Date(), in: room) == 0, "a folder made just now is kept")
    #expect(ExportFolders.sweep(now: Date().addingTimeInterval(2 * 24 * 60 * 60), in: room) == 1)
    #expect(!FileManager.default.fileExists(atPath: left.deletingLastPathComponent().path))
    #expect(FileManager.default.fileExists(atPath: other.path), "a folder of another name is kept")
}

/// An export is made away from the window, on a snapshot's session of its own, byte for byte what
/// the session makes; an edit after the snapshot is not in it, and a task cancelled meanwhile
/// throws, its bytes dropped (lift-up PERF-3).
@Test func anExportIsMadeAwayFromTheWindowAsTheSessionMakesIt() async throws {
    let session = try ScaenaSession(directory: b1)
    let snapshot = try session.snapshot()
    #expect(try await snapshot.exported(.pdf) == session.pdf())
    #expect(try await snapshot.exported(.notes) == session.pdf(notes: true))
    #expect(try await snapshot.exported(.png(state: "cover", width: 320)) == session.png("cover", width: 320))
    #expect(try await snapshot.exported(.slides(width: 160, name: "B1")) == session.slides(width: 160, name: "B1"))
    if ScaenaSession.carriesPlayer {
        #expect(try await snapshot.exported(.html(name: "B1")) == session.html(name: "B1"))
    }
    let state = try session.states()[0]
    let inspected: JSONValue = try session.call("inspect", ["state": .string(state)])
    let node = try #require(inspected["looks"]?.object?.keys.sorted().first)
    let op: JSONValue = [
        "op": "replace_text", "state": .string(state), "node": .string(node), "from": 0, "to": 0, "text": "Later. ",
    ]
    #expect(try session.tool("deck_patch", ["ops": [op]]).edited)
    #expect(try await snapshot.exported(.png(state: state, width: 320)) != session.png(state, width: 320))
    // Made and cancelled in one turn of the main actor, which the task waits for, so it is
    // cancelled before it runs, every time, and its export never starts.
    let cancelled = await MainActor.run {
        let task = Task { @MainActor in try await snapshot.exported(.pdf) }
        task.cancel()
        return task
    }
    await #expect(throws: CancellationError.self) { try await cancelled.value }
    // Cancelled while its export is made: the bytes are dropped once the work is done.
    let meanwhile = Task { try await snapshot.exported(.slides(width: 160, name: "B1")) }
    try await Task.sleep(for: .milliseconds(1))
    meanwhile.cancel()
    await #expect(throws: CancellationError.self) { try await meanwhile.value }
}
