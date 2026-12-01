import CScaena
import Foundation
import Synchronization
import os

private let generatingLog = Logger(subsystem: "com.welshofer.Scaena", category: "generating")

/// What a brief may ask, as Narrato knows it (PLAN G.6): its goals, lengths, and ways a deck is
/// delivered, the audiences its personas name, each persona by its id, its arcs, and the defaults a
/// field left empty takes.
public struct BriefChoices: Decodable, Sendable {
    /// A persona a brief may speak to, by its id (lift-up FUNC-5).
    public struct Persona: Decodable, Sendable, Hashable {
        public let id: String
        public let name: String
    }

    public struct Modality: Decodable, Sendable, Hashable {
        public let id: String
        public let label: String
    }

    public struct Defaults: Decodable, Sendable {
        public let audience: String
        public let goal: String
        public let length: String
    }

    public let goals: [String]
    public let lengths: [String]
    public let modalities: [Modality]
    public let audiences: [String]
    public let personas: [Persona]
    public let arcs: [String]
    /// The languages Narrato writes, by their English names (lift-up 10-25b STAB-2).
    public let languages: [String]
    public let defaults: Defaults
    /// The themes that ship, to make the deck in, each with its family (PLAN T.0d).
    public let themes: [ShippedTheme]
}

/// Narrato's brief (`scaena_narrato::Brief`): what the deck is about, in the user's words, and what
/// they say of it; a field left empty takes Narrato's default.
public struct Brief: Encodable, Sendable {
    public var topic: String
    public var audience: String?
    public var goal: String?
    public var length: String?
    public var modality: String?
    public var desiredOutcomes: String?
    public var language: String?
    public var voice: String?
    /// The persona it speaks to, by its id, where the audience is in the user's own words; else the
    /// one the audience names, if any (lift-up FUNC-5).
    public var personaId: String?
    /// The minutes the talk is given, 1 to 600: the length it asks where none is chosen, and the
    /// slot health paces it against, as the browser's Minutes and `scaena generate --minutes` give
    /// them (W1's dogfood 10).
    public var minutes: Int?

    public init(
        topic: String, audience: String? = nil, goal: String? = nil, length: String? = nil, modality: String? = nil,
        desiredOutcomes: String? = nil, language: String? = nil, voice: String? = nil, personaId: String? = nil,
        minutes: Int? = nil
    ) {
        self.topic = topic
        self.audience = audience
        self.goal = goal
        self.length = length
        self.modality = modality
        self.desiredOutcomes = desiredOutcomes
        self.language = language
        self.voice = voice
        self.personaId = personaId
        self.minutes = minutes
    }

    /// The minutes typed, as the browser's Minutes reads them: a whole number from 1, held to 600;
    /// none where the field is empty or reads as none.
    public static func minutes(typed: String) -> Int? {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard let n = Double(text), n.isFinite else { return nil }
        let rounded = n.rounded()
        guard rounded >= 1 else { return nil }
        return rounded >= 600 ? 600 : Int(rounded)
    }

    /// The length the brief asks: the one shown, unless the person chose none and gave minutes,
    /// which then ask theirs, as the CLI's `--minutes` with no `--length` does.
    public static func length(shown: String, chosen: Bool, minutes: Int?) -> String? {
        if minutes != nil && !chosen { return nil }
        return shown.isEmpty ? nil : shown
    }
}

/// The deck's outline before its slides (narrative FUNC-1): the big idea, and each beat with the one
/// claim its slides must leave the audience with and the slides it takes, as the engine's
/// `scaena_narrato::Outline` keeps it.
public struct StoryOutline: Codable, Sendable, Equatable {
    public struct Beat: Codable, Sendable, Equatable {
        /// Its name: the arc's, or the person's own for a beat they added.
        public var name: String
        /// The one sentence its slides must leave the audience with.
        public var claim: String
        /// The slides it takes, as the plan spreads them.
        public var slides: Int

        public init(name: String, claim: String, slides: Int = 0) {
            self.name = name
            self.claim = claim
            self.slides = slides
        }
    }

    public var bigIdea: String
    public var beats: [Beat]

    public init(bigIdea: String, beats: [Beat]) {
        self.bigIdea = bigIdea
        self.beats = beats
    }
}

/// The outline as the model wrote it, shown for the person to settle (narrative FUNC-1): on `arc`,
/// chosen for `reasoning`, or the heuristic's where `fallback` says why.
public struct Outlined: Sendable, Equatable {
    public let outline: StoryOutline
    public let arc: String
    public let reasoning: String
    public let fallback: String?
    /// Why the outline did not read, once it was asked twice (lift-up REL-3): the person writes the
    /// slides without one, on `arc`, or stops.
    public let unread: String?

    public init(outline: StoryOutline, arc: String, reasoning: String, fallback: String? = nil, unread: String? = nil) {
        self.outline = outline
        self.arc = arc
        self.reasoning = reasoning
        self.fallback = fallback
        self.unread = unread
    }

    /// An outline as one reads, for a window shown with none written: what the screenshots CI keeps
    /// show of the step.
    public static let sample = Outlined(
        outline: StoryOutline(
            bigIdea: "A trail is kept by the people who walk it.",
            beats: [
                .init(name: "Problem: Define core challenge and stakes", claim: "The storm took fifty-two miles of trail in one night.", slides: 1),
                .init(name: "Impact: Quantify cost of inaction", claim: "Every closed mile costs the valley a season of visitors.", slides: 1),
                .init(name: "Existing Approaches: Why they fall short", claim: "Contract crews cannot reach the high sections before the snow.", slides: 1),
                .init(name: "Solution: Introduce your answer", claim: "Volunteers rebuilt it in one summer, a mile a weekend.", slides: 1),
                .init(name: "Proof: Case studies, data, demos", claim: "Ninety thousand people walked it again this year.", slides: 2),
                .init(name: "Call to Action: Next steps", claim: "Your gift keeps the crews on the trail next summer.", slides: 2),
            ]),
        arc: "Problem–Solution",
        reasoning: "Donors know the trail; the talk moves them from the loss to what their gift keeps open.")
}

/// What the person decided of the outline shown: settled, so the slides are written to it; or
/// another arc, by name or the heuristic's where none, to outline again; or, where it did not
/// read, the slides written without one (lift-up REL-3).
public enum OutlineDecision: Sendable, Equatable {
    case settled(StoryOutline)
    case anotherArc(String?)
    case withoutOutline
}

/// How far a deck being made from a prompt has come, as `scaena generate` says it.
public enum GeneratingStep: Equatable, Sendable {
    case fetchingFont(family: String, language: String, megabytes: Double)
    case reading(String)
    case read(name: String, kind: String)
    case grounded(name: String, kind: String, kilobytes: Int, cut: Bool)
    case researching(String)
    case researchingNow(String)
    case researched(sources: Int, cut: Bool)
    /// A research that failed, the deck going on from the sources given (lift-up 10-25b REL-4).
    case unresearched(String)
    case choosing
    case chose(arc: String, fallback: String?)
    /// The outline before the slides (narrative FUNC-1): asked, written with this many beats, and
    /// settled by the person with this many.
    case outlining
    case outlined(beats: Int)
    case settled(beats: Int)
    /// The outline, twice unreadable, passed over (lift-up REL-3).
    case unoutlined
    case writing(slides: Int)
    /// The answer was cut short after `written` slides: the rest is asked for (lift-up REL-2).
    case continuing(written: Int, slides: Int)
    /// The rest did not come back, and why: the deck is made of the slides written before it.
    case unrested(why: String)
    case retrying(seconds: Double, tried: Int)
    case wrote(slides: Int, truncated: Bool)
    case painting(pictures: Int, model: String)
    case painted(pictures: Int, unmade: [String])
    case making
    case looking(slides: Int)
    /// The model's answers read for this many of the look's rounds of all of them (lift-up
    /// 20261110 ATTR-1), so the longest wait says how far it has come.
    case lookedAt(round: Int, of: Int)
    case looked(slides: Int)
    case unlooked(String)
    /// Each slide's speaker notes asked to be written for the talk, then these many taken, or
    /// why some were not (lift-up 10-25 ATTR-2).
    case noting(slides: Int)
    case noted(slides: Int)
    case unnoted(String)
    /// A change the model asked that lint found its slide worse for, let go (lift-up USE-4).
    case refused(slide: Int, what: String, why: String)
    /// A chart that names a sheet the deck keeps and is not drawn from it, and why (W1 dogfood 9).
    case unbound(slide: Int, source: String, why: String)
    /// A slide whose layout, asked by name, could not be taken as asked, and why; and a bullet a
    /// chart's layout sets in no place, its words as written (W1's dogfood 10), as the browser and
    /// the CLI say them.
    case fell(slide: Int, asked: String, why: String)
    case unset(slide: Int, words: String)
    case fitting(texts: Int)
    case fitted(texts: Int)
    case unfitted(String)

    /// `why` as a sentence of its own, its first letter a capital and a full stop at its end, as
    /// the browser's dialog says a change let go (W1 dogfood 9).
    static func sentence(_ why: String) -> String {
        let out = why.prefix(1).uppercased() + why.dropFirst()
        return out.isEmpty || [".", "!", "?"].contains(where: out.hasSuffix) ? out : out + "."
    }

    /// How long a step has run, as the line it is on says it: "12 s", "1 min 20 s", "2 h 5 min"
    /// (lift-up 20261110 ATTR-1).
    public static func elapsed(_ seconds: TimeInterval) -> String {
        let whole = max(0, Int(seconds))
        let (h, m, s) = (whole / 3600, whole / 60 % 60, whole % 60)
        if h > 0 { return m > 0 ? "\(h) h \(m) min" : "\(h) h" }
        if m > 0 { return s > 0 ? "\(m) min \(s) s" : "\(m) min" }
        return "\(s) s"
    }

    /// What it says, in a person's words.
    public var words: String {
        switch self {
        case .fetchingFont(let family, let language, let megabytes):
            "Fetching \(family), the font a deck in \(language) is set in (\(String(format: "%.1f", megabytes)) MB)…"
        case .reading(let name): "Reading \(name)…"
        case .read(let name, let kind): "Read \(name) (\(kind))"
        case .grounded(let name, let kind, 0, _):
            "No room for \(name) (\(kind)): the sources before it took the million bytes they share"
        case .grounded(let name, let kind, let kilobytes, let cut):
            "Grounded in \(name) (\(kind), \(kilobytes) KB\(cut ? ", cut short to fit" : ""))"
        case .researching(let topic): "Researching \(topic)… (minutes)"
        case .researchingNow(let doing): doing
        case .researched(let sources, let cut): "Researched: \(sources) sources\(cut ? ", cut short" : "")"
        case .unresearched(let why):
            "Research stopped: \(why.hasSuffix(".") ? String(why.dropLast()) : why). The deck is grounded in what you gave."
        case .choosing: "Choosing the arc…"
        case .chose(let arc, let fallback):
            fallback.map { "Arc: \(arc), the heuristic's (\($0))" } ?? "Arc: \(arc)"
        case .outlining: "Outlining the story: the big idea, and what each beat says…"
        case .outlined(let beats): "Outline: \(beats) beats. Read it, change what you will, then Write the Slides."
        case .settled(let beats): "Outline settled: \(beats) beats"
        case .unoutlined: "Writing the slides without an outline"
        case .writing(let slides): "Writing the slides, at least \(slides)…"
        case .continuing(let written, let slides):
            "The answer was cut short after \(written) slides: asking for the rest of \(slides)…"
        case .unrested(let why): "The rest of the slides did not come back: \(why)"
        case .retrying(let seconds, let tried):
            "The provider is busy or did not answer: asking again in \(Self.wholeSeconds(seconds)) s (try \(tried + 1) of 6)…"
        case .wrote(let slides, let truncated): "\(slides) slides written\(truncated ? ", the answer cut short" : "")"
        case .painting(let pictures, let model): "Making \(pictures) pictures with \(model)… (a minute or two)"
        case .painted(let pictures, let unmade) where unmade.isEmpty: "\(pictures) pictures made"
        case .painted(let pictures, let unmade): "\(pictures) pictures made; not made: \(unmade.joined(separator: "; "))"
        case .making: "Making the deck in the theme…"
        case .looking(let slides): "Showing the model the \(slides) slides as drawn…"
        case .lookedAt(let round, let of): "The model has looked at round \(round) of \(of)"
        case .looked(let slides) where slides == 0: "The model saw nothing to change"
        case .looked(let slides): "\(slides) \(slides == 1 ? "slide" : "slides") changed by what the model saw"
        case .unlooked(let why): "Not changed by what the model saw: \(why)"
        case .noting(let slides): "Writing the \(slides) slides' notes for the talk…"
        case .noted(let slides): "\(slides) \(slides == 1 ? "slide's" : "slides'") notes written for the talk"
        case .unnoted(let why): "Notes not written for the talk: \(why)"
        case .refused(let slide, let what, let why):
            "Slide \(slide) kept as made: the model asked for \(what). \(Self.sentence(why))"
        case .unbound(let slide, let source, let why): "Slide \(slide)'s chart keeps its own rows, not \(source)'s: \(why)"
        case .fell(let slide, let asked, let why):
            "Slide \(slide) could not be set as \u{201c}\(asked)\u{201d} asks: \(why)"
        case .unset(let slide, let words):
            "Slide \(slide) shows its chart without \u{201c}\(words)\u{201d}: its layout has no place for it"
        case .fitting(let texts): "\(texts) \(texts == 1 ? "text runs" : "texts run") past their place: asking for them shorter…"
        case .fitted(let texts): "\(texts) rewritten to fit"
        case .unfitted(let why): "Not rewritten to fit: \(why)"
        }
    }

    /// Rounded whole seconds for retry status text, clamped non-negative and non-trapping for non-finite or huge waits.
    private static func wholeSeconds(_ seconds: Double) -> Int {
        let rounded = seconds.rounded()
        return rounded.isFinite ? (Int(exactly: max(0, rounded)) ?? Int.max) : 0
    }
}

/// What a deck made from a prompt came to, as `scaena generate --json` says it.
public struct Generated: Decodable, Sendable {
    public struct Created: Decodable, Sendable {
        public let created: Bool
        public let errors: Int
    }

    public let created: Created
    public let arc: String
    public let fallback: String?
    public let layouts: [String]
    public let fitted: [String]?
    public let unfitted: String?
    /// Each settled claim kept in the person's words though longer than its place takes, by its
    /// slide (W1 dogfood 13): the fit never rewrites one.
    public let overlong: String?
    /// How many pictures were made for its slides, and why each other asked for was not.
    public let pictures: Int?
    public let unpictured: [String]?
    /// What the model changed on the deck it saw drawn (PLAN G.13), slide by slide, or why not.
    public let looked: [Looked]?
    public let unlooked: String?
    /// Each address the deck links, with the slide that first shows it (lift-up 20261025 SEC-4).
    public let links: [Linked]?

    /// An address the deck links: the slide that first shows it, and where it goes.
    public struct Linked: Decodable, Sendable {
        public let slide: Int
        public let href: String
    }

    /// Each change the model asked that lint found its slide worse for, let go (lift-up USE-4).
    public let refused: [Refused]?

    /// Each chart that names a sheet and is not drawn from it, and why (W1 dogfood 9).
    public let unbound: [Unbound]?

    /// Each slide whose layout could not be taken as asked, and why (agent dogfood).
    public let fell: [Fell]?
    /// Each bullet a chart's layout sets in no place, its words as written (agent dogfood 2).
    public let unset: [Unset]?

    /// A layout asked and not taken: its slide's number, what it asked, the layout it took, and why.
    public struct Fell: Decodable, Sendable, Equatable {
        public let slide: Int
        public let asked: String
        public let layout: String
        public let why: String
    }

    /// Words a slide does not show: its slide's number, the words, and the layout that left them.
    public struct Unset: Decodable, Sendable, Equatable {
        public let slide: Int
        public let words: String
        public let layout: String
    }

    /// A chart left drawing its own rows: its slide's number, the source it names, and why.
    public struct Unbound: Decodable, Sendable, Equatable {
        public let slide: Int
        public let source: String
        public let why: String
    }

    /// A change let go: its slide's number, what the model asked, and what lint found.
    public struct Refused: Decodable, Sendable, Equatable {
        public let slide: Int
        public let what: String
        public let why: String
    }

    /// A slide the model changed: its number, the layout it gave it, and why.
    public struct Looked: Decodable, Sendable {
        public let slide: Int
        public let layout: String?
        public let why: String
    }

    /// What was made, in a line.
    public var words: String {
        let errors = created.errors == 0 ? "" : ", \(created.errors) \(created.errors == 1 ? "error" : "errors") to look at"
        let made = pictures.map { $0 == 0 ? "" : ", \($0) \($0 == 1 ? "picture" : "pictures")" } ?? ""
        let seen = (looked?.count).map { $0 == 0 ? "" : ", \($0) changed by what the model saw" } ?? ""
        let letGo = (refused?.count).map { $0 == 0 ? "" : ", \($0) of its changes let go" } ?? ""
        let linked = (links ?? []).map { link in
            let shown = link.href.replacingOccurrences(of: "mailto:", with: "")
                .replacingOccurrences(of: "https://", with: "")
            return "\(shown) on slide \(link.slide)"
        }
        let said = linked.isEmpty ? "" : ". Linked: " + linked.joined(separator: "; ")
        return "Made \(layouts.count) slides on the arc \(arc)\(made)\(seen)\(letGo)\(errors)\(said)"
    }
}

/// A request a step asks the client to make, and how much of its answer to read: a GET of a link's
/// plan, or a provider's call.
public struct GeneratorRequest: Decodable, Sendable {
    public let method: String
    public let url: String
    public let headers: [String: String]
    public let body: String?
    public let most: Int?
    /// Whether it may reach only the public internet: a web source's GET (lift-up 10-24b SEC-3),
    /// which ``GeneratorReply/made(_:by:)`` holds to the address each of its transactions
    /// connected to, and never answers from a cache. The client sets it; the engine's requests
    /// come without it.
    public var reachesPublic = false

    enum CodingKeys: String, CodingKey {
        case method, url, headers, body, most
    }

    /// The request as `URLSession` makes it. A model may think for minutes before it answers.
    public func urlRequest() throws -> URLRequest {
        guard let address = URL(string: url) else { throw ScaenaError(message: "\(url) is no address") }
        var request = URLRequest(url: address, timeoutInterval: 900)
        // A cached answer was connected to by no one now: it says nothing of where the host is.
        if reachesPublic { request.cachePolicy = .reloadIgnoringLocalCacheData }
        request.httpMethod = method
        for (name, value) in headers {
            request.setValue(value, forHTTPHeaderField: name)
        }
        request.httpBody = body.map { Data($0.utf8) }
        return request
    }
}

/// An answer to a request: its status, its content type, its body, and its `Retry-After`.
public struct GeneratorReply: Sendable {
    public let status: Int
    public let kind: String
    public let body: Data
    public let after: String?

    public init(status: Int, kind: String = "", body: Data, after: String? = nil) {
        self.status = status
        self.kind = kind
        self.body = body
        self.after = after
    }

    /// `request` made by `URLSession`: status 0 where it never came back, saying why. A redirect is
    /// followed only where ``follows(_:)`` lets it, else answered as it came. One that may reach
    /// only the public internet (``GeneratorRequest/reachesPublic``) is answered with status 0
    /// unless every address it connected to, each redirect's among them, is one the public
    /// internet reaches, whatever its host resolved to when it was checked (lift-up 10-24b SEC-3).
    public static func made(_ request: GeneratorRequest, by session: URLSession = .shared) async -> GeneratorReply {
        let held = Held()
        do {
            let (data, response): (Data, URLResponse)
            if let most = request.most {
                // A source's body read no further than its plan's `most`, as it arrives: a page or a
                // redirect a person names can stream gigabytes, and the app would run out of memory
                // before a check after the whole (the 20261024 plan's SEC-2), as the CLI reads it.
                let (bytes, answered) = try await session.bytes(for: try request.urlRequest(), delegate: held)
                let tooMuch = GeneratorReply(
                    status: 0, kind: "", body: Data("\(request.url) answered with more than \(most >> 20) MB".utf8))
                if answered.expectedContentLength > Int64(most) {
                    bytes.task.cancel()
                    return tooMuch
                }
                var read = Data()
                for try await byte in bytes {
                    read.append(byte)
                    if read.count > most {
                        bytes.task.cancel()
                        return tooMuch
                    }
                }
                (data, response) = (read, answered)
            } else {
                (data, response) = try await session.data(for: try request.urlRequest(), delegate: held)
            }
            // Read from where it connected, not where its name pointed when it was checked: an
            // answer from this machine or its network is let go unread.
            if request.reachesPublic, !(await held.reachedPublic()) {
                return GeneratorReply(
                    status: 0, kind: "",
                    body: Data("\(request.url) was answered from this machine or its network: a web source is a public address".utf8))
            }
            let http = response as? HTTPURLResponse
            return GeneratorReply(
                status: http?.statusCode ?? 0, kind: http?.value(forHTTPHeaderField: "content-type") ?? "", body: data,
                after: http?.value(forHTTPHeaderField: "retry-after"))
        } catch {
            return GeneratorReply(status: 0, kind: "", body: Data(error.localizedDescription.utf8))
        }
    }

    var text: String { String(decoding: body, as: UTF8.self) }

    /// Whether a redirect to `url` is followed: to an `https` address by a name of more than one
    /// label, never an address written as numbers or `localhost`, so a public page a source names
    /// cannot send the app on to this machine or its network (as `scaena_sources::fetch::public`
    /// holds the address a source names itself; lift-up SEC-2).
    public static func follows(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", var host = url.host(percentEncoded: false)?.lowercased() else {
            return false
        }
        if host.hasSuffix(".") { host.removeLast() }
        let last = host.split(separator: ".").last.map(String.init) ?? ""
        let numbers = last.allSatisfy(\.isNumber) || last.hasPrefix("0x") || host.contains(":")
        return host.contains(".") && !numbers && host != "localhost" && !host.hasSuffix(".localhost")
    }

    /// Whether `host` resolves, and only to addresses the public internet reaches, as
    /// `scaena_sources::fetch::reached` holds them (lift-up 10-24b SEC-3): a public name may
    /// resolve to this machine or its network (`127.0.0.1.nip.io`). A host that does not resolve,
    /// or resolves to nothing, is refused too, so a failed look-up never lets a request by. It
    /// blocks while the name is looked up. `URLSession` looks the name up again as it connects, so
    /// a request that may reach only the public internet is held again to the address it
    /// connected to (``made(_:by:)``).
    public static func resolvesPublic(_ host: String) -> Bool {
        var hints = addrinfo()
        hints.ai_socktype = SOCK_STREAM
        var found: UnsafeMutablePointer<addrinfo>?
        let bare = host.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        guard getaddrinfo(bare, nil, &hints, &found) == 0, let first = found else { return false }
        defer { freeaddrinfo(first) }
        var each: UnsafeMutablePointer<addrinfo>? = first
        while let node = each {
            guard let address = node.pointee.ai_addr, reached(address) else { return false }
            each = node.pointee.ai_next
        }
        return true
    }

    /// Whether the public internet reaches `address`, an IPv4 or IPv6 one; no other kind.
    private static func reached(_ address: UnsafeMutablePointer<sockaddr>) -> Bool {
        switch Int32(address.pointee.sa_family) {
        case AF_INET:
            let v4 = address.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { $0.pointee.sin_addr }
            return reached(v4: withUnsafeBytes(of: v4) { Array($0) })
        case AF_INET6:
            let v6 = address.withMemoryRebound(to: sockaddr_in6.self, capacity: 1) { $0.pointee.sin6_addr }
            return reached(v6: withUnsafeBytes(of: v6) { Array($0) })
        default:
            return false
        }
    }

    /// Whether the public internet reaches `address` as `URLSessionTaskTransactionMetrics` writes
    /// the one a request connected to: IPv4 or IPv6, in brackets or not, a zone after it or not.
    /// One that reads as neither is not reached.
    static func reached(address: String) -> Bool {
        var bare = address.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if let zone = bare.firstIndex(of: "%") { bare = String(bare[..<zone]) }
        var v4 = in_addr()
        if inet_pton(AF_INET, bare, &v4) == 1 { return reached(v4: withUnsafeBytes(of: v4) { Array($0) }) }
        var v6 = in6_addr()
        if inet_pton(AF_INET6, bare, &v6) == 1 { return reached(v6: withUnsafeBytes(of: v6) { Array($0) }) }
        return false
    }

    /// Whether the public internet reaches the IPv4 address of bytes `b`, in order: not this
    /// network (`0/8`), a private one, a loopback, link-local, or shared (`100.64/10`) address,
    /// the IETF's own (`192.0.0/24`), a benchmark's (`198.18/15`), documentation's, multicast,
    /// or reserved (`240/4`, the broadcast address among them).
    static func reached(v4 b: [UInt8]) -> Bool {
        guard b.count == 4 else { return false }
        let isPrivate = b[0] == 10 || (b[0] == 172 && (16...31).contains(b[1])) || (b[0] == 192 && b[1] == 168)
        let documentation =
            (b[0] == 192 && b[1] == 0 && b[2] == 2) || (b[0] == 198 && b[1] == 51 && b[2] == 100)
            || (b[0] == 203 && b[1] == 0 && b[2] == 113)
        let shared = b[0] == 100 && (64..<128).contains(b[1])
        let assigned = (b[0] == 192 && b[1] == 0 && b[2] == 0) || (b[0] == 198 && (18...19).contains(b[1]))
        let reserved = b[0] == 0 || b[0] == 127 || (b[0] == 169 && b[1] == 254) || b[0] >= 224
        return !(isPrivate || documentation || shared || assigned || reserved)
    }

    /// Whether the public internet reaches the IPv6 address of bytes `b`, in order. One that
    /// carries an IPv4 address is held as that address: mapped (`::ffff:a.b.c.d`), compatible
    /// (`::a.b.c.d`, the unspecified and loopback addresses among them), behind NAT64's
    /// well-known prefix (`64:ff9b::/96`), or 6to4's (`2002::/16`). The rest of `64:ff9b::/32`,
    /// NAT64's for local use, is not reached, nor a unique local (`fc00::/7`), link-local
    /// (`fe80::/10`), or site-local (`fec0::/10`) address, multicast (`ff00::/8`), or
    /// documentation's (`2001:db8::/32`).
    static func reached(v6 b: [UInt8]) -> Bool {
        guard b.count == 16 else { return false }
        let zeros = { (range: Range<Int>) -> Bool in b[range].allSatisfy { $0 == 0 } }
        let v4 = Array(b[12...])
        if zeros(0..<10) && b[10] == 0xff && b[11] == 0xff { return reached(v4: v4) }
        if zeros(0..<12) { return reached(v4: v4) }
        if b[0..<4] == [0x00, 0x64, 0xff, 0x9b] { return zeros(4..<12) && reached(v4: v4) }
        if b[0] == 0x20 && b[1] == 0x02 { return reached(v4: Array(b[2..<6])) }
        let multicast = b[0] == 0xff
        let local = (b[0] & 0xfe) == 0xfc || (b[0] == 0xfe && (b[1] & 0x80) == 0x80)
        let documentation = b[0..<4] == [0x20, 0x01, 0x0d, 0xb8]
        return !(multicast || local || documentation)
    }
}

/// Holds a request to where it may go (lift-up SEC-2, 10-24b SEC-3): each redirect to
/// ``GeneratorReply/follows(_:)`` and to where its host resolves; and, for a request that may
/// reach only the public internet, the address each of its transactions connected to, as the
/// task's metrics say, each redirect's included. `URLSession` looks a name up again as it
/// connects, so an answer rebound since the check would reach this machine or its network: the
/// address connected to is the one held. A transaction through a proxy connected to the proxy,
/// which looks the host up itself; there the check before the request holds, as the CLI's does.
private final class Held: NSObject, URLSessionTaskDelegate, Sendable {
    /// What the metrics said, once they have: whether every transaction connected to an address
    /// the public internet reaches; and who waits to hear it.
    private struct Told: Sendable {
        var reached: Bool?
        var waiting: [CheckedContinuation<Bool, Never>] = []
    }

    private let told = Mutex(Told())

    func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest
    ) async -> URLRequest? {
        guard let url = request.url, GeneratorReply.follows(url), let host = url.host(percentEncoded: false),
            GeneratorReply.resolvesPublic(host)
        else { return nil }
        return request
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics) {
        let transactions = metrics.transactionMetrics
        settle(
            !transactions.isEmpty
                && transactions.allSatisfy { transaction in
                    transaction.isProxyConnection
                        || transaction.remoteAddress.map { GeneratorReply.reached(address: $0) } == true
                })
    }

    /// Whether every transaction of the task connected to an address the public internet reaches,
    /// once its metrics are collected: not, where they never were, or have not come `seconds`
    /// after it is asked, so nothing unchecked is read.
    func reachedPublic(within seconds: Double = 10) async -> Bool {
        let late = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            if !Task.isCancelled { self?.settle(false) }
        }
        defer { late.cancel() }
        return await withCheckedContinuation { (done: CheckedContinuation<Bool, Never>) in
            let now = told.withLock { told -> Bool? in
                if let reached = told.reached { return reached }
                told.waiting.append(done)
                return nil
            }
            if let now { done.resume(returning: now) }
        }
    }

    /// The first word on where the task connected, told to each who waits for it; any after it
    /// is let go.
    private func settle(_ reached: Bool) {
        let waiting = told.withLock { told -> [CheckedContinuation<Bool, Never>] in
            guard told.reached == nil else { return [] }
            told.reached = reached
            let waiting = told.waiting
            told.waiting = []
            return waiting
        }
        for done in waiting { done.resume(returning: reached) }
    }
}

/// A deck made from a prompt (PLAN G.6, ADR-0026), as `scaena generate` makes one: the engine reads
/// each source, plans each link's GETs, builds each request and reads each answer, and makes the
/// deck a bundle; the client makes each request, the user's key handed in for its headers alone.
/// `send` makes a request: `URLSession` in the app, recorded answers in the tests.
@MainActor
public final class Generator {
    /// How a request is made, and what it answered.
    public typealias Send = @Sendable (GeneratorRequest) async -> GeneratorReply

    private let made = Made()
    private var handle: OpaquePointer { made.pointer }
    let send: Send
    /// Where a script's font is kept once fetched, by its digest (PLAN G.22).
    private let fonts: URL?
    /// The script whose font the engine was given, so that it is not handed over twice.
    private var scripted: String?

    public init(send: @escaping Send = { await GeneratorReply.made($0) }, fonts: URL? = Generator.fontsKept) {
        self.send = send
        self.fonts = fonts
    }

    /// Where this app keeps the scripts' fonts it fetched: Application Support.
    nonisolated public static var fontsKept: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appending(path: "Scaena/Fonts")
    }

    /// The engine's generation, freed with it. Sendable: its steps are made one at a time, each
    /// awaited before the next, on the main actor or, for the slow ones, on a thread of their own.
    private final class Made: @unchecked Sendable {
        let pointer = scaena_generator_new()!

        deinit {
            scaena_generator_free(pointer)
        }
    }

    /// What a brief may ask.
    nonisolated public static func choices() throws -> BriefChoices {
        try ScaenaSession.decode(scaena_generator_choices(), as: BriefChoices.self)
    }

    /// The stack a slow step is made on: 16 MB, twice the Mac main thread's. Building a deck and drawing
    /// its slides recurses deeper than a dispatch queue's 512 KB worker stack allows in a debug
    /// build (the generator's FFI test overflows at 512 KB and passes from 1 MB).
    nonisolated static let stack = 16 << 20

    /// For a test: told each step `stepAway` makes, on the thread it makes it on.
    var away: (@Sendable (String) -> Void)?

    /// `step`, made on a thread of its own, away from the main actor: the steps that build the deck
    /// and draw every slide (`make`, `looked`, `fitted`), which take seconds for a deck of 20 to 45
    /// slides, while the brief's window goes on answering and its steps go on showing (lift-up
    /// narrative PERF-3). One step at a time: each is awaited before the next is made.
    /// With `bytes`, a file handed over, as `step` hands one (`add`).
    func stepAway<T: Decodable & Sendable>(
        _ method: String, _ args: [String: JSONValue] = [:], bytes: Data? = nil
    ) async throws -> T {
        let json = String(decoding: try JSONEncoder().encode(JSONValue.object(args)), as: UTF8.self)
        return try await Self.stepped(on: made, method, json, bytes: bytes, heard: away)
    }

    /// `method` made on `made` on a thread of its own with `stack` bytes of stack, its answer awaited.
    nonisolated private static func stepped<T: Decodable & Sendable>(
        on made: Made, _ method: String, _ json: String, bytes: Data? = nil, heard: (@Sendable (String) -> Void)?
    ) async throws -> T {
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<T, any Error>) in
            let thread = Thread {
                heard?(method)
                done.resume(with: Result {
                    guard let bytes else {
                        return try ScaenaSession.decode(scaena_generator_call(made.pointer, method, json, nil, 0), as: T.self)
                    }
                    return try bytes.withUnsafeBytes { raw in
                        try ScaenaSession.decode(
                            scaena_generator_call(
                                made.pointer, method, json, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count),
                            as: T.self)
                    }
                })
            }
            thread.name = "ScaenaKit.generate"
            thread.stackSize = stack
            thread.qualityOfService = .userInitiated
            thread.start()
        }
    }

    /// What `read` makes of `provider`'s `reply`. Where the reply was a refusal, its error is said
    /// in a person's words, as the pictures' are, "Anthropic didn't accept your key. Check it, or
    /// replace it." in place of "401 Unauthorized: invalid x-api-key" (lift-up USE-3); the
    /// provider's own words go to the log. An answer that came but did not read keeps its own.
    func reading<T>(_ provider: Provider, _ reply: GeneratorReply, _ read: () throws -> T) throws -> T {
        do {
            return try read()
        } catch {
            guard !(200..<300).contains(reply.status) else { throw error }
            generatingLog.notice("\(provider.name, privacy: .public): \(String(describing: error), privacy: .public)")
            throw ScaenaError(message: Why.answered(provider, status: reply.status, body: reply.text))
        }
    }

    /// Why a look or a fit was not taken, said in a person's words where `reply` was a refusal.
    func unanswered(_ why: String, _ provider: Provider, _ reply: GeneratorReply) -> String {
        guard !(200..<300).contains(reply.status) else { return why }
        generatingLog.notice("\(provider.name, privacy: .public): \(why, privacy: .public)")
        return Why.answered(provider, status: reply.status, body: reply.text)
    }

    func step<T: Decodable>(_ method: String, _ args: [String: JSONValue] = [:], bytes: Data? = nil) throws -> T {
        let json = String(decoding: try JSONEncoder().encode(JSONValue.object(args)), as: UTF8.self)
        guard let bytes else {
            return try ScaenaSession.decode(scaena_generator_call(handle, method, json, nil, 0), as: T.self)
        }
        return try bytes.withUnsafeBytes { raw in
            try ScaenaSession.decode(
                scaena_generator_call(handle, method, json, raw.baseAddress?.assumingMemoryBound(to: UInt8.self), raw.count),
                as: T.self)
        }
    }

    private struct Read: Decodable, Sendable {
        let name: String
        let kind: String
    }

    private struct ScriptAsked: Decodable {
        struct Script: Decodable {
            let key: String
            let family: String
            let language: String
            let url: String
            let sha256: String
            let bytes: Int
        }

        let script: Script?
    }

    /// Ready to write a deck in `language` in the theme that ships as `theme`, before a file is
    /// read or any call is paid for (PLAN G.21, G.22): where the theme's fonts do not draw the
    /// language's letters, the script's font kept here, else fetched where the engine says, is
    /// handed to the engine, which holds it to its pinned digest; then the theme is asked whether
    /// its fonts draw the language, and a deck its fonts cannot draw is refused, saying why.
    public func prepare(language: String?, theme: String, hear: (GeneratingStep) -> Void = { _ in }) async throws {
        var args: [String: JSONValue] = ["theme": .string(theme)]
        if let language { args["language"] = .string(language) }
        let asked: ScriptAsked = try step("script", args)
        if let script = asked.script, script.key != scripted {
            try await give(script, hear: hear)
            scripted = script.key
        }
        let _: JSONValue = try step("writable", args)
    }

    /// `script`'s font handed to the engine: the one kept here where it is still the font pinned,
    /// else fetched, then kept.
    private func give(_ script: ScriptAsked.Script, hear: (GeneratingStep) -> Void) async throws {
        let keyed: [String: JSONValue] = ["key": .string(script.key)]
        let kept = fonts?.appending(path: script.sha256)
        if let kept, let data = try? Data(contentsOf: kept) {
            do {
                let _: JSONValue = try step("scriptFont", keyed, bytes: data)
                return
            } catch {
                // Not the font pinned: fetched again below.
            }
        }
        hear(.fetchingFont(family: script.family, language: script.language, megabytes: Double(script.bytes) / 1e6))
        let reply = await send(GeneratorRequest(method: "GET", url: script.url, headers: [:], body: nil, most: nil))
        guard reply.status == 200 else {
            let why = reply.status == 0 ? reply.text : HTTPURLResponse.localizedString(forStatusCode: reply.status)
            throw ScaenaError(
                message: "a deck in \(script.language) is set in \(script.family), which could not be fetched from \(script.url): \(why)")
        }
        let _: JSONValue = try step("scriptFont", keyed, bytes: reply.body)
        if let kept {
            // A font that cannot be kept is fetched again for the next deck.
            try? FileManager.default.createDirectory(at: kept.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? reply.body.write(to: kept, options: .atomic)
        }
    }

    /// The file `name`, whose bytes are `data`, read by its extension: Markdown, text, RTF, HTML,
    /// JSON, CSV, Excel, Word, PowerPoint as words alone, or a PDF, which the model reads as itself.
    /// Parsed away from the main actor, so the brief's window, Cancel among it, goes on answering
    /// while a large workbook or PDF is read (lift-up 20261025b PERF-4).
    @discardableResult
    public func add(name: String, data: Data) async throws -> GeneratingStep {
        let read: Read = try await stepAway("add", ["name": .string(name)], bytes: data)
        return .read(name: read.name, kind: read.kind)
    }

    /// ``add(name:data:)``, the file at `url` read away from the main actor too.
    @discardableResult
    public func add(contentsOf url: URL) async throws -> GeneratingStep {
        let data = try await Task.detached(priority: .userInitiated) { try Data(contentsOf: url) }.value
        return try await add(name: url.lastPathComponent, data: data)
    }

    private struct Fetched: Decodable {
        let get: GeneratorRequest?
        let read: Read?
    }

    /// What `link` names, fetched a GET at a time: `sec:TICKER` with the user's `contact`, a GitHub
    /// repository with their `token` where it is private, a Google file shared by link, or a page.
    @discardableResult
    public func fetch(link: String, contact: String? = nil, token: String? = nil) async throws -> GeneratingStep {
        var args: [String: JSONValue] = ["spec": .string(link)]
        if let contact { args["contact"] = .string(contact) }
        if let token { args["token"] = .string(token) }
        var next: Fetched = try step("fetch", args)
        while let planned = next.get {
            // Where the host resolves, off the main actor: never this machine or its network, and
            // a host that does not resolve is asked nothing. The GET is held again to the address
            // it connected to, which `URLSession` looks up anew (lift-up 10-24b SEC-3).
            var get = planned
            get.reachesPublic = true
            guard let host = URL(string: get.url)?.host(percentEncoded: false),
                await Task.detached(operation: { GeneratorReply.resolvesPublic(host) }).value
            else {
                throw ScaenaError(
                    message:
                        "\(get.url): its host could not be looked up, or resolves to this machine or its network: a web source is a public address"
                )
            }
            let reply = await send(get)
            if reply.status == 0 { throw ScaenaError(message: "\(get.url) could not be reached: \(reply.text)") }
            next = try step("fetched", ["status": .number(Double(reply.status)), "kind": .string(reply.kind)], bytes: reply.body)
        }
        guard let read = next.read else { throw ScaenaError(message: "\(link) read nothing") }
        return .read(name: read.name, kind: read.kind)
    }

    private struct Researching: Decodable {
        struct Done: Decodable {
            let sources: Int
            let cut: Bool
        }

        let send: GeneratorRequest?
        let wait: Int?
        let done: Done?
        let progress: String?
    }

    /// Deep research on the brief's topic (PLAN G.8), its report kept as a source: Gemini's agent
    /// polled, or Anthropic's search resumed, each wait kept here.
    public func research(
        brief: Brief, provider: Provider, model: String, base: String? = nil, key: String,
        hear: (GeneratingStep) -> Void
    ) async throws {
        var args = try asking(brief: brief, provider: provider, model: model, base: base)
        args["key"] = .string(key)
        hear(.researching(brief.topic))
        var next: Researching = try step("research", args)
        var doing: String?
        while let request = next.send {
            if let wait = next.wait { try await Task.sleep(nanoseconds: UInt64(wait) * 1_000_000) }
            let reply = await send(request)
            next = try reading(provider, reply) {
                try step(
                    "researched",
                    [
                        "key": .string(key), "status": .number(Double(reply.status)),
                        "statusText": .string(HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                        "body": .string(reply.text),
                    ])
            }
            if let progress = next.progress, progress != doing {
                doing = progress
                hear(.researchingNow(progress))
            }
        }
        if let done = next.done { hear(.researched(sources: done.sources, cut: done.cut)) }
    }

    private func asking(brief: Brief, provider: Provider, model: String, base: String?) throws -> [String: JSONValue] {
        let briefed = try JSONDecoder().decode(JSONValue.self, from: try JSONEncoder().encode(brief))
        var args: [String: JSONValue] = [
            "brief": briefed, "provider": .string(provider.rawValue), "model": .string(model),
        ]
        if let base { args["base"] = .string(base) }
        return args
    }

    /// What each source gave the deck, as `begin` says it.
    private struct Begun: Decodable {
        struct Given: Decodable {
            let name: String
            let kind: String
            let bytes: Int
            let truncated: Bool
        }
        let given: [Given]
    }

    private struct Standing: Decodable {
        let step: String
        let slides: Int?
        let request: GeneratorRequest?
        let arc: String?
        let reasoning: String?
        let fallback: String?
        let written: Int?
        let truncated: Bool?
        /// The slides written so far, where the answer that wrote them was cut short and the rest
        /// is asked for, and why the rest did not come back, where it did not (lift-up REL-2).
        let partial: Int?
        let unrested: String?
        /// The outline, once the model wrote it or the person settled one (narrative FUNC-1).
        let outline: StoryOutline?
        /// Why the outline did not read, once asked twice (lift-up REL-3).
        let unread: String?
        /// The seconds to wait before the same step is asked again, where its last answer was
        /// for now (narrative REL-1).
        let wait: Double?
        let tried: Int?
    }

    private struct Making: Decodable, Sendable {
        /// The look's every round, which are asked `atOnce` at a time (lift-up 20261025 PERF-2).
        struct Look: Decodable, Sendable {
            let rounds: [GeneratorRequest]
            let slides: Int
            let atOnce: Int
        }

        /// A round of the speaker's notes: its request, and how many slides it writes for (lift-up
        /// 10-25 ATTR-2).
        struct Noted: Decodable, Sendable {
            let request: GeneratorRequest
            let slides: Int
        }

        let look: Look?
        let fit: Fit?
        /// The first round of each slide's speaker notes, written for the talk, where they are
        /// asked once the look is done or none is (lift-up 10-25 ATTR-2).
        let notes: Noted?
        /// Each slide as drawn for the model, a JPEG in base64 (lift-up ATTR-1).
        let drawn: [String]?
    }

    private struct Fit: Decodable, Sendable {
        let request: GeneratorRequest
        let texts: Int
    }

    /// The look's next batch drawn: each slide it drew, by its index, for the window (lift-up
    /// ATTR-1), or why a slide would not draw, where one would not.
    private struct Ahead: Decodable, Sendable {
        let drawn: [Redrawn]?
        let unlooked: String?
    }

    /// The look's rounds answered: the next batch where one is left (lift-up 10-25 PERF-5), else
    /// what it came to, and the fit asked for.
    private struct Looking: Decodable, Sendable {
        /// The rounds a busy provider answered for now, handed back to be asked again.
        let look: Making.Look?
        let looked: Int?
        let unlooked: String?
        let refused: [Generated.Refused]?
        let fit: Fit?
        /// The slides the model's kept changes touched, drawn again, each by its index, a JPEG in
        /// base64; none where nothing changed (lift-up ATTR-1).
        let drawn: [Redrawn]?
        /// Seconds to wait before `look`, the same round, is asked again, and how many times it
        /// was asked so far (lift-up REL-1).
        let wait: Double?
        let tried: Int?
        /// The first round of the speaker notes, where they are asked once the look is done.
        let notes: Making.Noted?
    }

    /// One round of the speaker notes answered (lift-up 10-25 ATTR-2): the next round where one
    /// is left, or the same again after `wait` from a busy provider; else what the notes came to
    /// and the fit asked for.
    private struct Noting: Decodable, Sendable {
        let notes: Making.Noted?
        let noted: Int?
        let unnoted: String?
        let fit: Fit?
        let wait: Double?
        let tried: Int?
    }

    private struct Redrawn: Decodable, Sendable {
        let slide: Int
        let jpeg: String
    }

    /// A rewrite answered: what it came to, and the next round's request where the rewrite left
    /// a text too long (STAB-4).
    private struct Fitting: Decodable, Sendable {
        let fitted: Int?
        let unfitted: String?
        /// The next round's request, where the rewrite left a text too long (STAB-4); or, with
        /// `wait`, the same fit asked again after that many seconds, `tried` times so far (lift-up
        /// REL-1).
        let fit: Fit?
        let wait: Double?
        let tried: Int?
    }

    /// Who makes a deck's pictures (PLAN G.10): an image provider, the user's key for it, where
    /// its API is where not its own, and how they look (`illustration` or `photo`).
    public struct Painter: Sendable {
        public let provider: Provider
        public let key: String
        public let base: String?
        public let look: String
        /// How much care each picture is made with, and what it costs: `low`, `medium`, or `high`
        /// (lift-up FUNC-5).
        public let quality: String

        public init(
            provider: Provider, key: String, base: String? = nil, look: String = "illustration", quality: String = "medium"
        ) {
            self.provider = provider
            self.key = key
            self.base = base
            self.look = look
            self.quality = quality
        }
    }

    private struct Listing: Decodable {
        let request: GeneratorRequest
    }

    private struct Models: Decodable {
        let models: [String]
    }

    private struct Asked: Decodable {
        let pictures: Int
    }

    private struct Round: Decodable {
        let requests: [GeneratorRequest]
    }

    private struct Wait: Decodable {
        let wait: Double
    }

    private struct Finished: Decodable {
        let pictures: Int
        let unmade: [String]
    }

    /// What `painter`'s key lists: its best image model, as the engine orders them, or none,
    /// saying why.
    private enum Listed {
        case model(String)
        case none(why: String)
    }

    /// The best image model `painter`'s key lists, as the engine orders them; none where it
    /// lists none, or where the listing fails, said in a person's words (PLAN 3.18): the deck is
    /// made without pictures, as the browser's and the CLI's are (narrative REL-4), never lost
    /// to its pictures' key.
    private func bestModel(_ painter: Painter) async throws -> Listed {
        var listing: [String: JSONValue] = ["provider": .string(painter.provider.rawValue), "key": .string(painter.key)]
        if let base = painter.base { listing["base"] = .string(base) }
        let list: Listing = try step("imageModels", listing)
        let listed = await send(list.request)
        // A key the provider does not take, no way to it, or an answer that does not read, said in
        // a person's words (PLAN 3.18), not in the provider's own nor in what the answer holds.
        let unlisted = Listed.none(why: Why.answered(painter.provider, status: listed.status, body: listed.text))
        guard (200..<300).contains(listed.status) else { return unlisted }
        let models: Models
        do {
            models = try step(
                "imageModelsRead",
                [
                    "provider": .string(painter.provider.rawValue), "status": .number(Double(listed.status)),
                    "statusText": .string(HTTPURLResponse.localizedString(forStatusCode: listed.status)),
                    "body": .string(listed.text),
                ])
        } catch {
            return unlisted
        }
        guard let model = models.models.first else {
            return .none(why: "your \(painter.provider.name) key lists no image model")
        }
        return .model(model)
    }

    /// `requests` sent `atOnce` at a time, each group's answered before the next is sent, the
    /// replies in the order the requests came.
    /// How many slides the look shows the model a round (`scaena_ops::narrative::LOOK_BATCH`).
    nonisolated static let lookBatch = 12

    nonisolated static func asked(_ requests: [GeneratorRequest], atOnce: Int, send: @escaping Send) async -> [GeneratorReply] {
        var replies = [GeneratorReply?](repeating: nil, count: requests.count)
        let step = max(1, atOnce)
        for start in stride(from: 0, to: requests.count, by: step) {
            let some = Array(requests.enumerated())[start..<min(start + step, requests.count)]
            let got = await withTaskGroup(of: (Int, GeneratorReply).self) { group in
                for (i, request) in some {
                    group.addTask { (i, await send(request)) }
                }
                var got: [(Int, GeneratorReply)] = []
                for await answer in group {
                    got.append(answer)
                }
                return got
            }
            for (i, reply) in got {
                replies[i] = reply
            }
        }
        return replies.map { $0 ?? GeneratorReply(status: 0, body: Data("no answer".utf8)) }
    }

    /// The pictures asked for made by `painter`, every one at once, a busy provider asked again
    /// after the wait the engine says: the last answer the provider gave, which says why where a
    /// picture was not made.
    @discardableResult
    private func rounds(_ painter: Painter) async throws -> GeneratorReply? {
        var last: GeneratorReply?
        while true {
            let round: Round = try step("paint", ["key": .string(painter.key)])
            if round.requests.isEmpty { break }
            let send = self.send
            let replies = await withTaskGroup(of: (Int, GeneratorReply).self) { group in
                for (i, request) in round.requests.enumerated() {
                    group.addTask { (i, await send(request)) }
                }
                var answered = [GeneratorReply?](repeating: nil, count: round.requests.count)
                for await (i, reply) in group {
                    answered[i] = reply
                }
                return answered.map { $0 ?? GeneratorReply(status: 0, body: Data("no answer".utf8)) }
            }
            for reply in replies {
                var args: [String: JSONValue] = [
                    "status": .number(Double(reply.status)),
                    "statusText": .string(
                        reply.status == 0 ? reply.text : HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                ]
                if let after = reply.after { args["after"] = .string(after) }
                let _: JSONValue = try step("painted", args, bytes: reply.status == 0 ? Data() : reply.body)
                last = reply
            }
            let wait: Wait = try step("round")
            if wait.wait > 0 { try await Task.sleep(nanoseconds: UInt64(wait.wait * 1_000_000_000)) }
        }
        return last
    }

    /// The pictures the narrative's slides ask for, made by `painter`'s best image model, every
    /// one at once, a busy provider asked again after the wait the engine says; kept for `make`.
    private func paint(_ painter: Painter, theme: String, hear: (GeneratingStep) -> Void) async throws {
        let model: String
        switch try await bestModel(painter) {
        case .model(let best): model = best
        case .none(let why):
            hear(.painted(pictures: 0, unmade: [why]))
            return
        }
        var asking: [String: JSONValue] = [
            "theme": .string(theme), "look": .string(painter.look), "provider": .string(painter.provider.rawValue),
            "model": .string(model), "quality": .string(painter.quality),
        ]
        if let base = painter.base { asking["base"] = .string(base) }
        let asked: Asked = try step("pictures", asking)
        guard asked.pictures > 0 else { return }
        hear(.painting(pictures: asked.pictures, model: model))
        try await rounds(painter)
        let finished: Finished = try step("finish")
        hear(.painted(pictures: finished.pictures, unmade: finished.unmade))
    }

    private struct Picture: Decodable {
        let bytes: Data
        let ext: String
        let alt: String
    }

    /// One picture a person asks for in an editor (PLAN 2.107): of `subject`, in their words, made
    /// as `painter.look` in the palette of `theme` (the deck's theme, its JSON), for a place `size`
    /// on the slide, which frames it wide, tall, or square, by the best image model `painter`'s key
    /// lists, as a made deck's pictures are. Why none was made, where none was, in a person's words
    /// (PLAN 3.18): the key not accepted, the provider's safety system refusing, the provider busy.
    public func picture(subject: String, theme: String, size: CGSize, painter: Painter) async throws -> MadePicture {
        // One picture is the whole ask here, so a key that lists no image model is the error.
        let model: String
        switch try await bestModel(painter) {
        case .model(let best): model = best
        case .none(let why): throw ScaenaError(message: why)
        }
        var asking: [String: JSONValue] = [
            "theme": .string(theme), "subject": .string(subject), "look": .string(painter.look),
            "width": .number(Double(size.width)), "height": .number(Double(size.height)),
            "provider": .string(painter.provider.rawValue), "model": .string(model),
        ]
        if let base = painter.base { asking["base"] = .string(base) }
        let _: Asked = try step("picture", asking)
        let last = try await rounds(painter)
        let made: Picture
        do {
            made = try step("pictureMade")
        } catch {
            // Why none was made: what the provider answered in its place, said by what it means,
            // never in the provider's words; the engine's reason where no answer came.
            guard let last else { throw error }
            throw ScaenaError(message: Why.answered(painter.provider, status: last.status, body: last.text))
        }
        return MadePicture(bytes: made.bytes, ext: made.ext, alt: made.alt, model: model)
    }

    /// How the person settles the outline shown (narrative FUNC-1): their decision, or none where
    /// they stopped, which stops the deck.
    public typealias Settle = @MainActor (Outlined) async -> OutlineDecision?

    /// The deck `brief` asks for, grounded in the sources read, written by `provider`'s `model`
    /// with `key`, on `arc` where one is named, in the theme that ships as `theme`, its pictures
    /// made by `painter` where one is given, and shown to the model as it is drawn unless `look`
    /// says not (PLAN G.13): the bundle made, opened, and what it came to. `hear` hears how far it
    /// has come. With `outline`, the outline is written first and shown by it, and the slides
    /// follow what the person decided of it (narrative FUNC-1); without, the slides come at once.
    /// `drawn` sees each slide as drawn for the model, by its index, a JPEG, and each the model's
    /// kept changes touched once more, drawn again (lift-up ATTR-1).
    public func generate(
        brief: Brief, arc: String? = nil, provider: Provider, model: String, base: String? = nil, key: String,
        theme: String, painter: Painter? = nil, look: Bool = true, notes: Bool = true, outline: Settle? = nil,
        drawn: (Int, Data) -> Void = { _, _ in },
        hear: (GeneratingStep) -> Void
    ) async throws -> (ScaenaSession, Generated) {
        try await prepare(language: brief.language, theme: theme, hear: hear)
        var args = try asking(brief: brief, provider: provider, model: model, base: base)
        if let arc { args["arc"] = .string(arc) }
        let begun: Begun = try step("begin", args)
        // What each source gave, said before a call is paid for (narrative USE-5).
        for given in begun.given {
            hear(.grounded(name: given.name, kind: given.kind, kilobytes: (given.bytes + 1023) / 1024, cut: given.truncated))
        }
        if arc != nil, outline != nil { let _: Standing = try step("outline") }
        while true {
            let standing: Standing = try step("request", ["key": .string(key)])
            guard let request = standing.request else { break }
            switch standing.step {
            case "arc": hear(.choosing)
            case "outline": hear(.outlining)
            case "rest": hear(.continuing(written: standing.partial ?? 0, slides: standing.slides ?? 0))
            default: hear(.writing(slides: standing.slides ?? 0))
            }
            let reply = await send(request)
            var answered: [String: JSONValue] = [
                "status": .number(Double(reply.status)),
                "statusText": .string(reply.status == 0 ? reply.text : HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                "body": .string(reply.status == 0 ? "" : reply.text),
            ]
            if let after = reply.after { answered["after"] = .string(after) }
            let now: Standing = try reading(provider, reply) { try step("answer", answered) }
            // An answer for now (busy, a server's failure, none): the same step asked again after
            // the wait the engine says, up to six times (narrative REL-1); a cancellation ends the
            // wait.
            if let wait = now.wait {
                hear(.retrying(seconds: wait, tried: now.tried ?? 0))
                try await Task.sleep(for: .seconds(wait))
                continue
            }
            switch standing.step {
            case "arc":
                hear(.chose(arc: now.arc ?? "", fallback: now.fallback))
                // The outline before the slides: the next request is the outline's.
                if outline != nil { let _: Standing = try step("outline") }
            case "outline":
                // Back but unreadable once: the loop asks again at once; twice, the person decides
                // (lift-up REL-3).
                guard let outline, now.outline != nil || now.unread != nil else { break }
                let written = now.outline ?? StoryOutline(bigIdea: "", beats: [])
                if now.outline != nil { hear(.outlined(beats: written.beats.count)) }
                let shown = Outlined(
                    outline: written, arc: now.arc ?? "", reasoning: now.reasoning ?? "", fallback: now.fallback,
                    unread: now.unread)
                guard let decided = await outline(shown) else { throw CancellationError() }
                switch decided {
                case .withoutOutline:
                    let _: Standing = try step("skipOutline")
                    hear(.unoutlined)
                case .settled(let settled):
                    let encoded = try JSONDecoder().decode(JSONValue.self, from: try JSONEncoder().encode(settled))
                    let after: Standing = try step("settle", ["outline": encoded])
                    hear(.settled(beats: after.outline?.beats.count ?? 0))
                case .anotherArc(let name):
                    // Chosen with no call, and outlined again.
                    var choosing: [String: JSONValue] = [:]
                    if let name { choosing["arc"] = .string(name) }
                    let chosen: Standing = try step("chooseArc", choosing)
                    hear(.chose(arc: chosen.arc ?? "", fallback: nil))
                    let _: Standing = try step("outline")
                }
            default:
                // Cut short: the rest is the next request.
                guard now.step != "rest" else { break }
                if let why = now.unrested { hear(.unrested(why: why)) }
                hear(.wrote(slides: now.written ?? 0, truncated: now.truncated ?? false))
            }
        }
        if let painter {
            try await paint(painter, theme: theme, hear: hear)
        }
        hear(.making)
        let making: Making = try await stepAway(
            "make", ["theme": .string(theme), "key": .string(key), "look": .bool(look), "notes": .bool(notes)])
        var fit = making.fit
        var noting = making.notes
        // Each slide as drawn for the model, shown while it looks (lift-up ATTR-1).
        for (slide, jpeg) in (making.drawn ?? []).enumerated() {
            if let data = Data(base64Encoded: jpeg) { drawn(slide, data) }
        }
        // The deck shown to the model as it is drawn (PLAN G.13), each slide's change kept where
        // lint finds the slide no worse; then the fit, asked after it.
        // The look goes a dozen slides a round (narrative PERF-5), the rounds asked a few at a
        // time, as the CLI and the browser ask them (lift-up 20261025 PERF-2), and every answer
        // handed back in the rounds' order. A round a busy provider answered for now is handed
        // back alone, asked again after the wait the engine says (lift-up REL-1).
        var seeing = making.look
        if let first = seeing { hear(.looking(slides: first.slides)) }
        // The rounds answered, out of all of them: a round of `LOOK_BATCH` slides (lift-up
        // 20261110 ATTR-1).
        let allRounds = seeing.map { ($0.slides + Self.lookBatch - 1) / Self.lookBatch } ?? 0
        var roundsRead = 0
        var refused: GeneratorReply?
        while let round = seeing {
            // The batch asked, a few rounds at a time, and the next batch drawn while it is out
            // (lift-up 10-25 PERF-5); a slide that will not draw is said by `looked`.
            let send = self.send
            async let asking = Self.asked(round.rounds, atOnce: round.atOnce, send: send)
            let ahead: Ahead = try await stepAway("drawAhead")
            for next in ahead.drawn ?? [] {
                if let data = Data(base64Encoded: next.jpeg) { drawn(next.slide, data) }
            }
            let replies = await asking
            refused = replies.last { !(200..<300).contains($0.status) } ?? refused
            let answers: [JSONValue] = replies.map { reply -> JSONValue in
                var answered: [String: JSONValue] = [
                    "status": .number(Double(reply.status)),
                    "statusText": .string(reply.status == 0 ? reply.text : HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                    "body": .string(reply.status == 0 ? "" : reply.text),
                ]
                if let after = reply.after { answered["after"] = .string(after) }
                return .object(answered)
            }
            let looking: Looking = try await stepAway("looked", ["replies": .array(answers), "key": .string(key)])
            // A round a busy provider answered for now comes back, and is not counted yet.
            if looking.wait == nil, allRounds > 1 {
                roundsRead = min(allRounds, roundsRead + replies.count)
                hear(.lookedAt(round: roundsRead, of: allRounds))
            }
            if let wait = looking.wait {
                hear(.retrying(seconds: wait, tried: looking.tried ?? 0))
                try await Task.sleep(for: .seconds(wait))
            }
            seeing = looking.look
            // The slides the next batch drew, where none was drawn ahead, or once the look is done,
            // those its kept changes touched, drawn again (lift-up ATTR-1).
            for again in looking.drawn ?? [] {
                if let data = Data(base64Encoded: again.jpeg) { drawn(again.slide, data) }
            }
            if seeing != nil { continue }
            if let why = looking.unlooked {
                hear(.unlooked(unanswered(why, provider, refused ?? replies[0])))
            } else {
                hear(.looked(slides: looking.looked ?? 0))
            }
            // Each change let go, and what lint found (lift-up USE-4).
            for r in looking.refused ?? [] { hear(.refused(slide: r.slide, what: r.what, why: r.why)) }
            fit = looking.fit
            noting = looking.notes
        }
        // Each slide's speaker notes written for the talk (lift-up 10-25 ATTR-2), a dozen slides a
        // round as the look goes; then the fit, asked after them.
        if let first = noting { hear(.noting(slides: first.slides)) }
        while let round = noting {
            let reply = await send(round.request)
            var answered: [String: JSONValue] = [
                "status": .number(Double(reply.status)),
                "statusText": .string(reply.status == 0 ? reply.text : HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                "body": .string(reply.status == 0 ? "" : reply.text),
                "key": .string(key),
            ]
            if let after = reply.after { answered["after"] = .string(after) }
            let noted: Noting = try await stepAway("noted", answered)
            if let wait = noted.wait {
                hear(.retrying(seconds: wait, tried: noted.tried ?? 0))
                try await Task.sleep(for: .seconds(wait))
            }
            noting = noted.notes
            if noting != nil { continue }
            // How many were written, then why the rest were not, as the browser says them (W1's
            // dogfood 6): a slide whose notes the model gave were not taken says why.
            hear(.noted(slides: noted.noted ?? 0))
            if let why = noted.unnoted {
                hear(.unnoted(unanswered(why, provider, reply)))
            }
            fit = noted.fit
        }
        // Each answer may ask once more for what the rewrite left too long (STAB-4), or, from a
        // busy provider, the same fit again after the wait the engine says (lift-up REL-1).
        var retrying = false
        while let asked = fit {
            if !retrying { hear(.fitting(texts: asked.texts)) }
            retrying = false
            let reply = await send(asked.request)
            var answered: [String: JSONValue] = [
                "status": .number(Double(reply.status)),
                "statusText": .string(HTTPURLResponse.localizedString(forStatusCode: reply.status)),
                "body": .string(reply.text),
                "key": .string(key),
            ]
            if let after = reply.after { answered["after"] = .string(after) }
            let fitting: Fitting = try await stepAway("fitted", answered)
            if let wait = fitting.wait, let again = fitting.fit {
                hear(.retrying(seconds: wait, tried: fitting.tried ?? 0))
                try await Task.sleep(for: .seconds(wait))
                fit = again
                retrying = true
                continue
            }
            if let n = fitting.fitted { hear(.fitted(texts: n)) }
            if let why = fitting.unfitted { hear(.unfitted(unanswered(why, provider, reply))) }
            fit = fitting.fit
        }
        let generated: Generated = try step("report")
        // Each chart left drawing its own rows, said as the CLI and the browser say it (W1
        // dogfood 9), so a data edit that leaves it as it was surprises no one.
        for u in generated.unbound ?? [] { hear(.unbound(slide: u.slide, source: u.source, why: u.why)) }
        // Each layout not taken as asked, and each bullet a chart's layout sets nowhere, said as the
        // browser and the CLI say them (W1's dogfood 10), so words the slide does not show are not
        // lost unseen.
        for f in generated.fell ?? [] { hear(.fell(slide: f.slide, asked: f.asked, why: f.why)) }
        for u in generated.unset ?? [] { hear(.unset(slide: u.slide, words: u.words)) }
        // A settled claim kept long, for the person to shorten, never rewritten (W1 dogfood 13).
        if let why = generated.overlong { hear(.unfitted(why)) }
        var error: UnsafeMutablePointer<CChar>?
        guard let session = scaena_generator_open(handle, &error) else { throw ScaenaError.taking(error) }
        return (ScaenaSession(handle: session), generated)
    }
}
