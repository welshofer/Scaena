import Foundation
import Testing

@testable import ScaenaKit

/// What Anthropic answered, recorded for the Rust tests too.
private let answers = repository.appending(path: "crates/scaena-narrato/tests/answers")

/// What a test's providers were asked, request by request.
private actor Asked {
    private(set) var requests: [GeneratorRequest] = []

    func add(_ request: GeneratorRequest) {
        requests.append(request)
    }
}

/// The steps a generator made away from the main actor, each with whether it was made on the
/// main thread and the stack of the thread it was made on, as that thread tells them.
private final class Away: @unchecked Sendable {
    private let lock = NSLock()
    private var taken: [(step: String, main: Bool, stack: Int)] = []

    func add(_ step: String, main: Bool, stack: Int) {
        lock.withLock { taken.append((step, main, stack)) }
    }

    var steps: [(step: String, main: Bool, stack: Int)] { lock.withLock { taken } }
}

/// An Anthropic answer whose text is `text`, stopped where `cut` says it ran out of room.
private func anthropic(_ text: String, cut: Bool = false) -> Data {
    let answer: JSONValue = .object([
        "content": .array([.object(["type": .string("text"), "text": .string(text)])]),
        "stop_reason": .string(cut ? "max_tokens" : "end_turn"),
    ])
    return (try? JSONEncoder().encode(answer)) ?? Data()
}

/// A deck made from a prompt (PLAN G.6), as New from a Prompt makes one: a file read, the arc and
/// the slides written on Anthropic's recorded answers, and the slides' pictures made by a stand-in
/// for OpenAI's images API (PLAN G.10). The model is shown each slide as it is drawn and tightens
/// the cover's title (PLAN G.13). It opens with a state for each slide and each picture among its
/// files, and each key went to its own provider alone.
@MainActor
@Test func aDeckIsMadeFromAPromptWithItsPictures() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    let slides = try Data(contentsOf: answers.appending(path: "anthropic-slides.json"))
    let jpeg = try Data(contentsOf: repository.appending(path: "tests/fixtures/jpeg/baseline-422.jpg"))
    let image = try JSONEncoder().encode(
        JSONValue.object(["data": .array([.object(["b64_json": .string(jpeg.base64EncodedString())])])]))
    let models = Data(#"{"data": [{"id": "gpt-4o"}, {"id": "dall-e-3"}, {"id": "gpt-image-1"}]}"#.utf8)
    let asked = Asked()
    let generator = Generator { request in
        await asked.add(request)
        switch request.url {
        case "https://api.openai.com/v1/models":
            return GeneratorReply(status: 200, body: models)
        case "https://api.openai.com/v1/images/generations":
            return GeneratorReply(status: 200, body: image)
        default:
            let body = request.body ?? ""
            if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
            if body.contains("runs past its place") {
                return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#))
            }
            if body.contains("art director") {
                let look = #"{"slides": [{"slide": 1, "layout": "", "title": "Carbon-negative cargo, ready to scale", "subtitle": "", "bullets": [], "why": "One idea, one line."}]}"#
                return GeneratorReply(status: 200, body: anthropic(look))
            }
            if body.contains("speechwriter") {
                let spoken = Array(repeating: "cargo", count: 150).joined(separator: " ")
                return GeneratorReply(status: 200, body: anthropic(#"{"notes": [{"slide": 1, "notes": "\#(spoken)"}]}"#))
            }
            return GeneratorReply(status: 200, body: slides)
        }
    }
    let notes = """
        # Pilots

        Three lanes ran carbon-negative for a quarter. Fuel cost rose 4%, and every shipper renewed its \
        contract for the next season.
        """
    let read = try await generator.add(name: "notes.md", data: Data(notes.utf8))
    #expect(read == .read(name: "notes.md", kind: "markdown"))

    // The deck built and every slide drawn away from the main actor (lift-up narrative PERF-3).
    let away = Away()
    generator.away = { away.add($0, main: Thread.isMainThread, stack: Thread.current.stackSize) }

    var heard: [GeneratingStep] = []
    var film: [(slide: Int, jpeg: Data)] = []
    let (session, made) = try await generator.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk",
        painter: Generator.Painter(provider: .openai, key: "sk-pictures", quality: "high"),
        drawn: { film.append(($0, $1)) }
    ) { heard.append($0) }

    #expect(made.created.created && made.created.errors == 0)
    #expect(made.arc == "Problem–Solution")
    #expect(try session.states().count == made.layouts.count)
    let pictures = made.pictures ?? 0
    #expect(pictures > 0)
    let kept = try session.bundleFiles().map(\.path).filter { $0.hasPrefix("assets/picture-") }
    #expect(kept.count == pictures)
    #expect(kept.allSatisfy { $0.hasSuffix(".jpg") })
    // What the file gave is said before the arc is asked for (narrative USE-5).
    #expect(heard.first == .grounded(name: "notes.md", kind: "markdown", kilobytes: 1, cut: false))
    #expect(heard.dropFirst().first == .choosing)
    #expect(heard.contains(.painting(pictures: pictures, model: "gpt-image-1")))
    #expect(heard.contains(.painted(pictures: pictures, unmade: [])))
    #expect(heard.contains(.making))
    #expect(heard.contains(.looking(slides: made.layouts.count)))
    #expect(heard.contains(.looked(slides: 1)))
    // Then each slide's notes written for the talk, the cover's taken (lift-up 10-25 ATTR-2).
    #expect(heard.contains(.noting(slides: made.layouts.count)))
    #expect(heard.contains(.noted(slides: 1)))
    // The rest say why they were not taken, and what they keep (W1's dogfood 6).
    #expect(heard.contains(.unnoted("Slides 2–5's notes not written by the model, Narrato's drafts kept")))
    #expect(made.looked?.first?.slide == 1)
    let looked = await asked.requests.filter { ($0.body ?? "").contains("art director") }
    #expect(looked.count == 1)
    #expect((looked.first?.body ?? "").components(separatedBy: "image/jpeg").count - 1 == made.layouts.count)
    #expect(made.words.contains("\(pictures) picture"))
    // The window is shown each slide as drawn for the model, in order, then the one its look
    // changed, the cover, drawn again (lift-up ATTR-1): each a JPEG.
    #expect(film.map { $0.slide } == Array(0..<made.layouts.count) + [0], "drawn: \(film.map { $0.slide })")
    #expect(film.allSatisfy { $0.jpeg.starts(with: [0xFF, 0xD8, 0xFF]) })
    // Built and drawn, then drawn again as the model's look changed it; fitted where a text ran on.
    let slow = away.steps.map(\.step)
    // The next round drawn while the one asked is out (lift-up 10-25 PERF-5).
    #expect(Array(slow.prefix(3)) == ["make", "drawAhead", "looked"], "the slow steps: \(slow)")
    #expect(Set(slow).isSubset(of: ["make", "drawAhead", "looked", "noted", "fitted"]), "the slow steps: \(slow)")
    #expect(away.steps.allSatisfy { !$0.main }, "a slow step was made on the main thread: \(away.steps)")
    // On a stack that holds a deck being built: a dispatch queue's 512 KB worker overflows it.
    #expect(away.steps.allSatisfy { $0.stack >= Generator.stack }, "a slow step's stack: \(away.steps)")

    // Its story (PLAN G.9), as the Story panel reads it: the arc it was written to, each slide what it
    // declares, coherence by words unscored; a fix made, and the finding gone.
    let health = try session.health()
    #expect(health.arc == "Problem–Solution")
    #expect(health.slides.count == made.layouts.count)
    #expect(health.slides.allSatisfy { $0.declared != nil })
    #expect(health.coherence.score == nil)
    if let fixable = health.findings.first(where: { $0.fix != nil }), let fix = fixable.fix {
        let applied = try session.tool("deck_patch", ["ops": .array(fix.patch)])
        #expect(applied.edited)
        #expect(try !session.health().findings.contains { $0.state == fixable.state && $0.kind == fixable.kind })
    }

    let requests = await asked.requests
    let painted = requests.filter { $0.url == "https://api.openai.com/v1/images/generations" }
    #expect(painted.count == pictures)
    // Made with the care the window chose (lift-up FUNC-5).
    #expect(painted.allSatisfy { ($0.body ?? "").contains(#""quality":"high""#) })
    for request in requests {
        let body = request.body ?? ""
        #expect(!body.contains("sk-writer") && !body.contains("sk-pictures"), "no key in a body")
        if request.url.hasPrefix("https://api.openai.com/") {
            #expect(request.headers["authorization"] == "Bearer sk-pictures")
            #expect(request.headers["x-api-key"] == nil)
        } else {
            #expect(request.headers["x-api-key"] == "sk-writer")
            #expect(request.headers["authorization"] == nil)
        }
    }
}

/// The outline before the slides (narrative FUNC-1): asked once the arc is chosen and shown to
/// settle; moved, rewritten, cut, and added to, it goes into the slides' prompt as Scaena's block,
/// and the deck's sections follow its beats. Without it asked for, the slides come at once.
@MainActor
@Test func theOutlineIsShownToSettleBeforeTheSlides() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    let slides = try Data(contentsOf: answers.appending(path: "anthropic-slides.json"))
    let outline = #"{"bigIdea": "Cargo can pay for its carbon.", "beats": [{"beat": 1, "claim": "Shipping's carbon bill is due."}, {"beat": 2, "claim": "Carriers cannot cut it with today's ships."}, {"beat": 3, "claim": "The fixes tried so far fall short."}, {"beat": 4, "claim": "Tidewater's lanes run carbon-negative."}, {"beat": 5, "claim": "Shippers pay more for them."}, {"beat": 6, "claim": "Join the round."}]}"#
    let asked = Asked()
    let generator = Generator { request in
        await asked.add(request)
        let body = request.body ?? ""
        if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
        if body.contains("planning a presentation before its slides") { return GeneratorReply(status: 200, body: anthropic(outline)) }
        if body.contains("runs past its place") { return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#)) }
        if body.contains("art director") { return GeneratorReply(status: 200, body: anthropic(#"{"slides": []}"#)) }
        return GeneratorReply(status: 200, body: slides)
    }
    var heard: [GeneratingStep] = []
    var shown: Outlined?
    let (session, made) = try await generator.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk", look: false, notes: false,
        outline: { outlined in
            shown = outlined
            // The proof moved before the mechanism, the second beat's claim rewritten, the last
            // dropped, and a beat of the person's own added.
            var settled = outlined.outline
            let proof = settled.beats.remove(at: 4)
            settled.beats.insert(proof, at: 3)
            settled.beats[1].claim = "No carrier can cut it alone."
            settled.beats.removeLast()
            settled.beats.append(.init(name: "Thanks", claim: "Thank you for listening."))
            return .settled(settled)
        }
    ) { heard.append($0) }
    #expect(shown?.arc == "Problem–Solution")
    #expect(shown?.outline.bigIdea == "Cargo can pay for its carbon.")
    #expect(shown?.outline.beats.count == 6)
    #expect(shown?.outline.beats[0].claim == "Shipping's carbon bill is due.")
    #expect(heard.contains(.outlining))
    #expect(heard.contains(.outlined(beats: 6)))
    #expect(heard.contains(.settled(beats: 6)))
    #expect(made.created.created)
    let requests = await asked.requests.filter { $0.url.hasSuffix("/v1/messages") }
    #expect(requests.count == 3, "the arc, the outline, then the slides")
    let written = requests[2].body ?? ""
    #expect(written.contains("**Outline (Scaena)**"))
    #expect(written.contains("No carrier can cut it alone."))
    #expect(written.contains("Beat 6 \\\"Thanks\\\""), "\(written)")
    #expect(!written.contains("Join the round."), "the beat dropped")
    // The deck keeps the outline, and its first section is the outline's first beat.
    let deck = try session.tool("deck_read", [:])
    #expect(deck.result["deck"]?["meta"]?["narrative"]?["outline"]?["bigIdea"]?.string == "Cargo can pay for its carbon.")
    #expect(deck.result["deck"]?["spine"]?["sections"]?[0]?["title"]?.string == "Problem")

    // Slides at once, with no outline asked for: two calls.
    let plain = Asked()
    let direct = Generator { request in
        await plain.add(request)
        let body = request.body ?? ""
        if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
        if body.contains("runs past its place") { return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#)) }
        return GeneratorReply(status: 200, body: slides)
    }
    _ = try await direct.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale"), provider: .anthropic, model: "a-model",
        key: "sk-writer", theme: "dusk", look: false, notes: false
    ) { _ in }
    let direct2 = await plain.requests.filter { $0.url.hasSuffix("/v1/messages") }
    #expect(direct2.count == 2)
    #expect(!(direct2[1].body ?? "").contains("**Outline (Scaena)**"))
}

/// An outline that does not read (lift-up REL-3): asked once more at once, then shown as unread,
/// and passed over, the slides written without one on the arc chosen, and the deck made.
@MainActor
@Test func anUnreadableOutlineIsAskedAgainThenPassedOver() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    let slides = try Data(contentsOf: answers.appending(path: "anthropic-slides.json"))
    let asked = Asked()
    let generator = Generator { request in
        await asked.add(request)
        let body = request.body ?? ""
        if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
        if body.contains("planning a presentation before its slides") {
            return GeneratorReply(status: 200, body: anthropic("I would be glad to outline this talk."))
        }
        if body.contains("runs past its place") { return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#)) }
        return GeneratorReply(status: 200, body: slides)
    }
    var heard: [GeneratingStep] = []
    var shown: [Outlined] = []
    let (_, made) = try await generator.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk", look: false, notes: false,
        outline: { outlined in
            shown.append(outlined)
            return .withoutOutline
        }
    ) { heard.append($0) }
    #expect(shown.count == 1, "shown once, when it stands unread")
    #expect(shown.first?.unread?.hasSuffix("(asked 2 times)") == true, "\(shown)")
    #expect(shown.first?.arc == "Problem–Solution")
    #expect(heard.contains(.unoutlined))
    #expect(!heard.contains(where: { if case .outlined = $0 { true } else { false } }))
    #expect(made.created.created)
    let requests = await asked.requests.filter { $0.url.hasSuffix("/v1/messages") }
    #expect(requests.count == 4, "the arc, the outline twice, then the slides")
    #expect(requests[1].body == requests[2].body, "the same outline asked once more")
    #expect(!(requests[3].body ?? "").contains("**Outline (Scaena)**"))
}

/// A provider that refuses says why in a person's words, as the pictures do (lift-up USE-3), its
/// own words left to the log, and no deck is made.
@MainActor
@Test func aProvidersRefusalIsSaidInItsWords() async throws {
    let generator = Generator { _ in
        GeneratorReply(
            status: 401, body: Data(#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#.utf8))
    }
    let refused = await #expect(throws: ScaenaError.self) {
        _ = try await generator.generate(
            brief: Brief(topic: "Anything"), provider: .anthropic, model: "a-model", key: "sk-wrong", theme: "dusk"
        ) { _ in }
    }
    #expect(refused?.message == "Anthropic didn't accept your key. Check it, or replace it.", "\(String(describing: refused))")
}

/// Slides cut short of the length asked are asked for the rest, written on from them (lift-up
/// REL-2), as the CLI and the browser ask: the deck is the two answers as one, and the rest is heard.
@MainActor
@Test func slidesCutShortAreAskedForTheRest() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    let slide = { (n: Int) in
        #"{"slideTitle": "Slide \#(n)", "layoutSuggestion": "Bullet List", "keyBullets": ["Point \#(n)"], "beatName": "Problem"}"#
    }
    let first = #"{"executiveSummary": "Cargo pays for its carbon.", "slides": ["# + (1...5).map(slide).joined(separator: ", ")
        + #", {"slideTitle": "Cut"#
    let rest = #"{"executiveSummary": "", "slides": ["# + (6...8).map(slide).joined(separator: ", ") + "]}"
    let asked = Asked()
    let generator = Generator { request in
        await asked.add(request)
        let body = request.body ?? ""
        if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
        if body.contains("runs past its place") { return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#)) }
        if body.contains("CONTINUATION") { return GeneratorReply(status: 200, body: anthropic(rest)) }
        return GeneratorReply(status: 200, body: anthropic(first, cut: true))
    }
    var heard: [GeneratingStep] = []
    let (session, made) = try await generator.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk", look: false
    ) { heard.append($0) }
    #expect(made.created.created)
    #expect(try session.states().count == 8)
    let continued = heard.contains { if case .continuing(5, _) = $0 { true } else { false } }
    #expect(continued, "\(heard)")
    let wrote = heard.contains { if case .wrote(8, false) = $0 { true } else { false } }
    #expect(wrote, "\(heard)")
    let requests = await asked.requests
    #expect(requests.contains { ($0.body ?? "").contains("cut off after slide 5 of") })
}

/// A pictures key whose image models cannot be listed loses the pictures, not the deck
/// (narrative REL-4): the slides written are made without them, as the browser makes them, and
/// why is heard in a person's words, never the provider's.
@MainActor
@Test func aPicturesKeyThatListsNoModelLosesThePicturesNotTheDeck() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    let slides = try Data(contentsOf: answers.appending(path: "anthropic-slides.json"))
    let asked = Asked()
    let generator = Generator { request in
        await asked.add(request)
        switch request.url {
        case "https://api.openai.com/v1/models":
            let refused = #"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error","code":"invalid_api_key"}}"#
            return GeneratorReply(status: 401, body: Data(refused.utf8))
        default:
            let body = request.body ?? ""
            if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
            if body.contains("runs past its place") {
                return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#))
            }
            if body.contains("art director") { return GeneratorReply(status: 200, body: anthropic(#"{"slides": []}"#)) }
            return GeneratorReply(status: 200, body: slides)
        }
    }
    var heard: [GeneratingStep] = []
    let (session, made) = try await generator.generate(
        brief: Brief(topic: "Carbon-negative cargo is ready to scale", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk",
        painter: Generator.Painter(provider: .openai, key: "sk-wrong")
    ) { heard.append($0) }
    #expect(made.created.created && made.created.errors == 0)
    #expect(try session.states().count == made.layouts.count)
    #expect((made.pictures ?? 0) == 0)
    let unmade = heard.compactMap { step -> [String]? in
        if case .painted(let pictures, let unmade) = step, pictures == 0 { return unmade }
        return nil
    }
    #expect(unmade == [["OpenAI didn't accept your key. Check it, or replace it."]], "\(heard)")
    let requests = await asked.requests
    #expect(requests.filter { $0.url == "https://api.openai.com/v1/images/generations" }.isEmpty)
    #expect(!requests.contains { ($0.body ?? "").contains("Incorrect API key") })
}

/// A deck in a script the theme's fonts do not draw takes the script's font, fetched, held to its
/// digest, and kept before any provider is asked anything (PLAN G.22). Kept, it is not fetched for
/// the next deck. A font that cannot be fetched stops the deck there, in a person's words, and a
/// deck in Ukrainian needs none.
@MainActor
@Test func aDeckInAnotherScriptTakesItsFontFirst() async throws {
    let devanagari = try Data(contentsOf: repository.appending(path: "tests/fixtures/scripts/NotoSansDevanagari-VF.ttf"))
    let kept = FileManager.default.temporaryDirectory.appending(path: "scaena-fonts-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: kept) }
    let asked = Asked()
    let fonts: Generator.Send = { request in
        await asked.add(request)
        if request.url.contains("NotoSansDevanagari") { return GeneratorReply(status: 200, body: devanagari) }
        return GeneratorReply(status: 404, body: Data())
    }
    var heard: [String] = []
    try await Generator(send: fonts, fonts: kept).prepare(language: "Hindi", theme: "dusk") { heard.append($0.words) }
    #expect(heard == ["Fetching Noto Sans Devanagari, the font a deck in Hindi is set in (0.6 MB)…"])
    #expect(await asked.requests.map(\.method) == ["GET"])
    #expect(await asked.requests.first?.url.hasPrefix("https://raw.githubusercontent.com/google/fonts/") == true)

    heard = []
    try await Generator(send: fonts, fonts: kept).prepare(language: "Hindi", theme: "ember") { heard.append($0.words) }
    #expect(heard.isEmpty, "kept, it is not fetched again")
    #expect(await asked.requests.count == 1)

    let refused = await #expect(throws: ScaenaError.self) {
        try await Generator(send: fonts, fonts: kept).prepare(language: "Japanese", theme: "dusk")
    }
    #expect(refused?.message.hasPrefix("a deck in Japanese is set in Noto Sans JP, which could not be fetched") == true, "\(String(describing: refused))")
    #expect(refused?.message.contains("PLAN") == false)

    try await Generator(send: fonts, fonts: kept).prepare(language: "Ukrainian", theme: "ember")
    #expect(await asked.requests.count == 2, "Ukrainian fetches nothing")
}

/// What a brief may ask is Narrato's: its goals, lengths, arcs, and defaults.
/// A source's host is held to where it resolves, not its name alone (lift-up 10-24b SEC-3): an
/// address on this machine or its network is refused however a name reaches it, and a host that
/// does not resolve is refused too, never let by.
@Test func aSourceIsHeldToWhereItsHostResolves() {
    for host in [
        "localhost", "127.0.0.1", "10.0.0.1", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0",
        "198.18.0.1", "240.0.0.1", "::1", "[::1]", "fd00::1", "fe80::1", "::ffff:127.0.0.1", "::127.0.0.1",
        "64:ff9b::a00:1", "nowhere.invalid", "",
    ] {
        #expect(!GeneratorReply.resolvesPublic(host), "\(host)")
    }
    // Public addresses, written as such, so no network is asked.
    for host in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111", "64:ff9b::808:808"] {
        #expect(GeneratorReply.resolvesPublic(host), "\(host)")
    }
    #expect(GeneratorReply.reached(v4: [172, 32, 0, 1]) && !GeneratorReply.reached(v4: [172, 31, 255, 255]))
}

/// The address a request connected to is held as the CLI holds one (lift-up 10-24b SEC-3,
/// `scaena_sources::fetch::reached`), as a task's metrics write it: an IPv6 address that carries
/// an IPv4 one is that one, however it carries it, and every range this machine, its network, or
/// no one reaches is refused; so is what reads as no address.
@Test func anAddressConnectedToIsHeldToThePublicInternet() {
    for refused in [
        // IPv4: this network, private, loopback, link-local, shared, the IETF's, a benchmark's,
        // documentation's, multicast, reserved, and the broadcast address.
        "0.1.2.3", "10.1.2.3", "172.16.0.1", "172.31.255.255", "192.168.0.1", "127.0.0.1", "127.255.255.254",
        "169.254.169.254", "100.64.0.1", "100.127.255.255", "192.0.0.8", "198.18.0.1", "198.19.255.255",
        "192.0.2.1", "198.51.100.1", "203.0.113.1", "224.0.0.1", "239.255.255.250", "240.0.0.1",
        "255.255.255.255",
        // IPv6: unspecified, loopback, an IPv4 address mapped, compatible, behind NAT64's prefix, or
        // 6to4's; NAT64's local prefix, unique local, link-local (with its zone too), site-local,
        // multicast, and documentation's.
        "::", "::1", "[::1]", "::ffff:127.0.0.1", "::ffff:10.0.0.1", "::ffff:7f00:1", "::127.0.0.1", "::10.0.0.1",
        "64:ff9b::127.0.0.1", "64:ff9b::a00:1", "64:ff9b::c0a8:101", "64:ff9b:1::808:808", "2002:7f00:1::1",
        "2002:a9fe:a9fe::1", "fc00::1", "fd12:3456::1", "fe80::1", "fe80::1%en0", "[fe80::1%25en0]", "febf::1",
        "fec0::1", "ff02::1", "ff05::1:3", "2001:db8::1",
        // No address at all.
        "", "example.com", "1.2.3", "1.2.3.4.5", "::ffff:1.2.3", "12345::1",
    ] {
        #expect(!GeneratorReply.reached(address: refused), "\(refused)")
    }
    for reached in [
        "1.1.1.1", "8.8.8.8", "93.184.215.14", "100.63.255.255", "100.128.0.1", "172.32.0.1", "198.17.255.255",
        "198.20.0.1", "223.255.255.255", "2606:4700:4700::1111", "[2606:4700:4700::1111]", "::ffff:8.8.8.8",
        "64:ff9b::808:808", "2002:808:808::1", "2a00:1450:4001:80b::200e",
    ] {
        #expect(GeneratorReply.reached(address: reached), "\(reached)")
    }
    #expect(!GeneratorReply.reached(v4: [1, 2, 3]) && !GeneratorReply.reached(v6: [UInt8](repeating: 0x20, count: 15)))
}

/// A redirect is followed only to a public https address by name: a page a source names cannot
/// send the app on to this machine or its network (lift-up SEC-2).
@Test func aRedirectIsFollowedOnlyToAPublicAddress() throws {
    for followed in ["https://example.com/a", "https://www.example.org./b?c", "https://cdn.example.net:8443/x"] {
        #expect(GeneratorReply.follows(URL(string: followed)!), "\(followed)")
    }
    for refused in [
        "http://example.com/a", "https://localhost/a", "https://api.localhost/a", "https://intranet/a",
        "https://127.0.0.1/a", "https://169.254.169.254/latest", "https://0x7f.0.0.1/a", "https://[::1]/a",
        "https://[fd00::1]/a", "file:///etc/hosts",
    ] {
        #expect(!GeneratorReply.follows(URL(string: refused)!), "\(refused)")
    }
}

@Test func whatABriefMayAskIsNarratos() throws {
    let choices = try Generator.choices()
    #expect(choices.goals.contains("Inform"))
    #expect(choices.goals.contains(choices.defaults.goal))
    #expect(choices.lengths.contains(choices.defaults.length))
    #expect(choices.arcs.contains("Problem–Solution"))
    #expect(!choices.modalities.isEmpty)
    #expect(choices.themes.map(\.name) == ["dusk", "daybreak", "ember", "salon"])
}

/// A server that answers every request with `Endless.chunks` chunks of 64 KB and no length.
private final class Endless: URLProtocol {
    nonisolated(unsafe) static var chunks = 64

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let response = HTTPURLResponse(
            url: request.url!, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "text/html"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        for _ in 0..<Endless.chunks {
            client?.urlProtocol(self, didLoad: Data(count: 1 << 16))
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// A source's answer is read no further than its plan's `most` (the 20261024 plan's SEC-2): one
/// that runs past it is refused as it does, saying so; one within it reads whole.
@Test func aSourcePastItsMostIsRefusedAsItIsRead() async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [Endless.self]
    let session = URLSession(configuration: configuration)
    let asked = Data(#"{"method":"GET","url":"https://example.com/page","headers":{},"most":1048576}"#.utf8)
    let request = try JSONDecoder().decode(GeneratorRequest.self, from: asked)
    Endless.chunks = 64
    let refused = await GeneratorReply.made(request, by: session)
    #expect(refused.status == 0)
    #expect(refused.text == "https://example.com/page answered with more than 1 MB", "\(refused.text.prefix(80))")
    Endless.chunks = 8
    let whole = await GeneratorReply.made(request, by: session)
    #expect(whole.status == 200 && whole.body.count == 8 << 16)
}

/// What was made says where the deck sends its audience, each address with its slide, as the
/// browser's line and `scaena generate` say it (lift-up 20261025 SEC-4).
@Test func whatWasMadeSaysWhereTheDeckLinks() throws {
    let json = #"""
        {"created": {"created": true, "errors": 0}, "arc": "Hero's Journey", "layouts": ["title", "closing"],
         "links": [{"slide": 2, "href": "https://portalderpower.org/playbook"},
                   {"slide": 2, "href": "mailto:team@tidewater.io"}]}
        """#
    let made = try JSONDecoder().decode(Generated.self, from: Data(json.utf8))
    #expect(made.words.hasSuffix(". Linked: portalderpower.org/playbook on slide 2; team@tidewater.io on slide 2"))
    let none = try JSONDecoder().decode(
        Generated.self, from: Data(#"{"created": {"created": true, "errors": 0}, "arc": "A", "layouts": []}"#.utf8))
    #expect(!none.words.contains("Linked"))
}

/// A server that answers every request with a page of a few bytes, from no address at all: what
/// a task's metrics say no public internet reached.
private final class Unplaced: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let response = HTTPURLResponse(
            url: request.url!, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "text/html"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data("<p>Inside.</p>".utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// A web source's GET is read only where the address it connected to is one the public internet
/// reaches (lift-up 10-24b SEC-3), whatever its host resolved to when it was checked, so an answer
/// rebound after the check reads nothing from this machine or its network. One answered from no
/// such address is let go unread, saying so; the engine's own requests, a provider's or a map's,
/// are not held to it, and read as they came.
@Test func aSourceAnsweredFromNoPublicAddressIsLetGo() async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [Unplaced.self]
    let session = URLSession(configuration: configuration)
    for most in [#","most":1048576"#, ""] {
        let asked = Data(#"{"method":"GET","url":"https://example.com/page","headers":{}\#(most)}"#.utf8)
        var request = try JSONDecoder().decode(GeneratorRequest.self, from: asked)
        #expect(!request.reachesPublic, "the engine's requests come without it")
        let read = await GeneratorReply.made(request, by: session)
        #expect(read.status == 200 && read.text == "<p>Inside.</p>", "\(read.text)")
        request.reachesPublic = true
        #expect(try request.urlRequest().cachePolicy == .reloadIgnoringLocalCacheData, "never from a cache")
        let refused = await GeneratorReply.made(request, by: session)
        #expect(refused.status == 0, "read \(most.isEmpty ? "whole" : "as it arrives")")
        #expect(
            refused.text
                == "https://example.com/page was answered from this machine or its network: a web source is a public address",
            "\(refused.text)")
    }
}

/// How many requests are in flight at once, and the most there were.
private actor Flight {
    private(set) var now = 0
    private(set) var most = 0

    func start() {
        now += 1
        most = max(most, now)
    }

    func end() {
        now -= 1
    }
}

/// The look's rounds asked a few at a time, as the CLI and the browser ask them (lift-up 20261025
/// PERF-2): never more than three in flight, and every reply in its request's place.
@Test func theLooksRoundsAreAskedThreeAtATime() async throws {
    let requests = try (0..<7).map { i in
        try JSONDecoder().decode(
            GeneratorRequest.self, from: Data(#"{"method": "POST", "url": "https://example.com/\#(i)", "headers": {}}"#.utf8))
    }
    let flight = Flight()
    let replies = await Generator.asked(requests, atOnce: 3) { request in
        await flight.start()
        try? await Task.sleep(nanoseconds: 50_000_000)
        await flight.end()
        return GeneratorReply(status: 200, body: Data(request.url.utf8))
    }
    #expect(replies.map { String(decoding: $0.body, as: UTF8.self) } == requests.map(\.url))
    let most = await flight.most
    #expect(most > 1 && most <= 3, "\(most) in flight at once")
}

/// Says yes the first time it is asked, and never again.
private actor Once {
    private var asked = false

    func first() -> Bool {
        defer { asked = true }
        return !asked
    }
}

/// A busy provider on one round of the look (lift-up 20261025 PERF-2, lift-up REL-1): that round
/// alone is asked again, after the wait it gave, and the rounds that answered are not; the deck is
/// made, its look said.
@MainActor
@Test func aBusyRoundOfTheLookIsAskedAgainAlone() async throws {
    let arc = try Data(contentsOf: answers.appending(path: "anthropic-arc.json"))
    // The catalog's 56 slides: the look goes in rounds of a dozen.
    let catalog = try String(contentsOf: answers.appending(path: "catalog.json"), encoding: .utf8)
    let overloaded = Data(#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#.utf8)
    let asked = Asked()
    let once = Once()
    let generator = Generator { request in
        await asked.add(request)
        let body = request.body ?? ""
        if body.contains("=== CATALOG ===") { return GeneratorReply(status: 200, body: arc) }
        if body.contains("runs past its place") { return GeneratorReply(status: 200, body: anthropic(#"{"texts": []}"#)) }
        if body.contains("art director") {
            // The second round, which opens at slide 13, is busy the first time it is asked.
            if body.contains("Slide 13 of"), await once.first() {
                return GeneratorReply(status: 529, body: overloaded, after: "1")
            }
            return GeneratorReply(status: 200, body: anthropic(#"{"slides": []}"#))
        }
        return GeneratorReply(status: 200, body: anthropic(catalog))
    }
    var heard: [GeneratingStep] = []
    let (_, made) = try await generator.generate(
        brief: Brief(topic: "Tidewater's Series A", audience: "Investors"),
        provider: .anthropic, model: "a-model", key: "sk-writer", theme: "dusk"
    ) { heard.append($0) }
    #expect(made.created.created)
    let looks = await asked.requests.compactMap(\.body).filter { $0.contains("art director") }
    #expect(Set(looks).count > 2, "the look in rounds: \(Set(looks).count)")
    #expect(looks.count == Set(looks).count + 1, "one round asked twice, the rest once")
    #expect(looks.filter { $0.contains("Slide 13 of") }.count == 2, "the busy round, asked again")
    #expect(heard.contains(.retrying(seconds: 1, tried: 1)), "\(heard)")
    #expect(heard.contains(.looked(slides: 0)), "\(heard)")
}

/// The line under way says how long it has run, and the look how many of its rounds the model has
/// answered, so the longest waits in making a deck read as work (lift-up 20261110 ATTR-1).
@Test func theLongWaitsSayHowLongAndHowFar() {
    #expect(GeneratingStep.elapsed(0) == "0 s")
    #expect(GeneratingStep.elapsed(12.7) == "12 s")
    #expect(GeneratingStep.elapsed(60) == "1 min")
    #expect(GeneratingStep.elapsed(80) == "1 min 20 s")
    #expect(GeneratingStep.elapsed(3600 + 300) == "1 h 5 min")
    #expect(GeneratingStep.elapsed(-5) == "0 s", "never less than none")
    #expect(GeneratingStep.lookedAt(round: 2, of: 3).words == "The model has looked at round 2 of 3")
}

/// A chart left drawing its own rows, and what the look let go for a figure, are said in the
/// window's lines as the browser's dialog and the CLI say them (W1 dogfood 9); the report's
/// `unbound` decodes.
@Test func aChartLeftUnboundAndAFigureLetGoAreSaid() throws {
    #expect(
        GeneratingStep.unbound(slide: 3, source: "visits", why: "its 9999 is not the file's").words
            == "Slide 3's chart keeps its own rows, not visits's: its 9999 is not the file's")
    #expect(
        GeneratingStep.refused(slide: 2, what: "the title “Sunday visits”", why: "it drops 2,475, which the slide wrote").words
            == "Slide 2 kept as made: the model asked for the title “Sunday visits”. It drops 2,475, which the slide wrote.")
    #expect(GeneratingStep.sentence("Its text runs past its place.") == "Its text runs past its place.")
    let json = #"{"created":{"created":true,"errors":0},"arc":"Problem-Solution","layouts":["title"],"unbound":[{"slide":3,"source":"visits","why":"w"}]}"#
    let report = try JSONDecoder().decode(Generated.self, from: Data(json.utf8))
    #expect(report.unbound == [Generated.Unbound(slide: 3, source: "visits", why: "w")])
}

/// A layout asked and not taken, and a bullet a chart's layout sets nowhere, are said in the
/// window's lines as the browser's dialog and the CLI say them (W1's dogfood 10); the report's
/// `fell` and `unset` decode.
@Test func aLayoutNotTakenAndABulletLeftOffAreSaid() throws {
    #expect(
        GeneratingStep.fell(slide: 4, asked: "Timeline", why: "it holds three dates").words
            == "Slide 4 could not be set as \u{201c}Timeline\u{201d} asks: it holds three dates")
    #expect(
        GeneratingStep.unset(slide: 6, words: "Up 12% since March").words
            == "Slide 6 shows its chart without \u{201c}Up 12% since March\u{201d}: its layout has no place for it")
    let json = #"""
        {"created":{"created":true,"errors":0},"arc":"Problem-Solution","layouts":["title"],
         "fell":[{"slide":4,"asked":"Timeline","layout":"bullets","why":"w"}],
         "unset":[{"slide":6,"words":"Up 12%","layout":"line-chart"}]}
        """#
    let report = try JSONDecoder().decode(Generated.self, from: Data(json.utf8))
    #expect(report.fell == [Generated.Fell(slide: 4, asked: "Timeline", layout: "bullets", why: "w")])
    #expect(report.unset == [Generated.Unset(slide: 6, words: "Up 12%", layout: "line-chart")])
    let none = #"{"created":{"created":true,"errors":0},"arc":"Problem-Solution","layouts":["title"]}"#
    let quiet = try JSONDecoder().decode(Generated.self, from: Data(none.utf8))
    #expect(quiet.fell == nil && quiet.unset == nil, "a report that says neither still decodes")
}

/// Minutes given and no length chosen ask the length the minutes take, as the browser's Minutes
/// and `scaena generate --minutes` do (W1's dogfood 10); a length the person chose stays theirs,
/// and the minutes go to the brief either way.
@Test func theMinutesAskTheLengthUnlessOneWasChosen() throws {
    #expect(Brief.minutes(typed: "20") == 20)
    #expect(Brief.minutes(typed: " 12.6 ") == 13)
    #expect(Brief.minutes(typed: "900") == 600, "held to 600")
    #expect(Brief.minutes(typed: "1e30") == 600 && Brief.minutes(typed: "99999999999999999999") == 600 && Brief.minutes(typed: "1e308") == 600)
    #expect(Brief.minutes(typed: "-1e30") == nil && Brief.minutes(typed: "-1e308") == nil)
    #expect(Brief.minutes(typed: "") == nil)
    #expect(Brief.minutes(typed: "0") == nil)
    #expect(Brief.minutes(typed: "soon") == nil)
    #expect(Brief.length(shown: "10-20", chosen: false, minutes: 20) == nil, "the default gives way")
    #expect(Brief.length(shown: "10-20", chosen: true, minutes: 20) == "10-20", "a chosen length stays")
    #expect(Brief.length(shown: "10-20", chosen: false, minutes: nil) == "10-20")
    let sent = try JSONSerialization.jsonObject(
        with: JSONEncoder().encode(Brief(topic: "Why the river floods", length: nil, minutes: 20))) as? [String: Any]
    #expect(sent?["minutes"] as? Int == 20)
    #expect(sent?["length"] == nil, "no length sent, so the minutes ask theirs")
    let unset = try JSONSerialization.jsonObject(with: JSONEncoder().encode(Brief(topic: "t"))) as? [String: Any]
    #expect(unset?["minutes"] == nil, "a brief with no minutes sends none")
}

/// A deck made, or not, is said by a notification while the person is in another app, its title
/// naming the topic short enough to read (lift-up 20261110 ATTR-4).
@Test func aDeckMadeOrNotIsSaidByItsTopic() {
    let made = DeckNotice.made(about: "Why the river floods", "Made 14 slides on the arc Hero's journey")
    #expect(made.title == "Your deck about Why the river floods is ready")
    #expect(made.body == "Made 14 slides on the arc Hero's journey")
    let failed = DeckNotice.failed(about: "Q3 results", "Anthropic refused the key.")
    #expect(failed.title == "Your deck about Q3 results was not made" && failed.body == "Anthropic refused the key.")
    let long = DeckNotice.made(about: String(repeating: "flood plain ", count: 10) + "\nmore", "x").title
    #expect(long.hasSuffix("… is ready") && !long.contains("\n"), "\(long)")
    #expect(DeckNotice.made(about: "  ", "x").title == "Your deck about your topic is ready")
}

/// A file handed to New from a Prompt is read and parsed away from the main actor, so the brief's
/// window, Cancel among it, goes on answering while a large one is read (lift-up 20261025b
/// PERF-4).
@MainActor
@Test func aSourceFileIsReadAwayFromTheMainActor() async throws {
    let generator = Generator()
    let away = Away()
    generator.away = { away.add($0, main: Thread.isMainThread, stack: Thread.current.stackSize) }
    let file = FileManager.default.temporaryDirectory.appending(path: "away-\(UUID().uuidString).md")
    try Data("# Pilots\n\nThree lanes ran carbon-negative for a quarter.\n".utf8).write(to: file)
    defer { try? FileManager.default.removeItem(at: file) }
    let read = try await generator.add(contentsOf: file)
    #expect(read == .read(name: file.lastPathComponent, kind: "markdown"))
    #expect(away.steps.map(\.step) == ["add"], "the file parsed off the main actor: \(away.steps)")
    #expect(away.steps.allSatisfy { !$0.main }, "parsed on the main thread: \(away.steps)")
}

@Test func retryingFormatsExtremeAndNegativeWaitsWithoutTrapping() {
    #expect(GeneratingStep.retrying(seconds: 5.6, tried: 0).words.contains("in 6 s"))
    #expect(GeneratingStep.retrying(seconds: -2.0, tried: 0).words.contains("in 0 s"))
    #expect(GeneratingStep.retrying(seconds: .nan, tried: 0).words.contains("in 0 s"))
    #expect(GeneratingStep.retrying(seconds: .infinity, tried: 0).words.contains("in 0 s"))
    #expect(GeneratingStep.retrying(seconds: -.infinity, tried: 0).words.contains("in 0 s"))
    #expect(GeneratingStep.retrying(seconds: 1e30, tried: 0).words.contains("in \(Int.max) s"))
}
