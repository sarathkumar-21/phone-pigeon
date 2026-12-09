import CryptoKit
import Foundation

/// One paired phone's saved state. Mirrors the spec §7.2 tables, per device.
nonisolated struct PhoneSnapshot: Codable {
    var pairing: PairedDevice
    var sims: [SimCard] = []
    var contacts: [Contact] = []
    var threads: [ChatThread] = []
    var calls: [CallLogEntry] = []
    var battery: DeviceStatusEvent?
    var outgoingSequence: UInt64 = 0
    var incomingSequence: UInt64 = 0
    var callSeenAt: Date?
    var scheduled: [ScheduledItem] = []
    /// App icons of the phone's notifications (PNG, by package name), so they survive a restart of the Mac app.
    var appIcons: [String: Data] = [:]

    init(pairing: PairedDevice) { self.pairing = pairing }

    /// Field-by-field decode so a schema change in one table never wipes the pairing or message history.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        pairing = try c.decode(PairedDevice.self, forKey: .pairing)
        sims = (try? c.decode([SimCard].self, forKey: .sims)) ?? []
        contacts = (try? c.decode([Contact].self, forKey: .contacts)) ?? []
        threads = (try? c.decode([ChatThread].self, forKey: .threads)) ?? []
        calls = (try? c.decode([CallLogEntry].self, forKey: .calls)) ?? []
        battery = try? c.decodeIfPresent(DeviceStatusEvent.self, forKey: .battery)
        outgoingSequence = (try? c.decode(UInt64.self, forKey: .outgoingSequence)) ?? 0
        incomingSequence = (try? c.decode(UInt64.self, forKey: .incomingSequence)) ?? 0
        callSeenAt = try? c.decodeIfPresent(Date.self, forKey: .callSeenAt)
        scheduled = (try? c.decode([ScheduledItem].self, forKey: .scheduled)) ?? []
        appIcons = (try? c.decode([String: Data].self, forKey: .appIcons)) ?? [:]
    }
}

/// Everything the Mac persists locally: any number of paired phones.
nonisolated struct AppSnapshot: Codable {
    var phones: [PhoneSnapshot] = []
    var selectedPhoneId: String?

    init(phones: [PhoneSnapshot] = [], selectedPhoneId: String? = nil) {
        self.phones = phones; self.selectedPhoneId = selectedPhoneId
    }

    private enum CodingKeys: String, CodingKey {
        case phones, selectedPhoneId
        // Version 1 stored exactly one phone at the top level; still read so an upgrade keeps its pairing and history.
        case pairing, sims, contacts, threads, calls, battery, outgoingSequence, incomingSequence
    }

    /// Decodes an array one element at a time so a single damaged phone never hides the others.
    private struct Lossy<T: Decodable>: Decodable {
        let value: T?
        init(from decoder: Decoder) throws { value = try? T(from: decoder) }
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        selectedPhoneId = try? c.decodeIfPresent(String.self, forKey: .selectedPhoneId)
        phones = ((try? c.decode([Lossy<PhoneSnapshot>].self, forKey: .phones)) ?? []).compactMap(\.value)
        if phones.isEmpty, let legacy = try? c.decodeIfPresent(PairedDevice.self, forKey: .pairing) {
            var p = PhoneSnapshot(pairing: legacy)
            p.sims = (try? c.decode([SimCard].self, forKey: .sims)) ?? []
            p.contacts = (try? c.decode([Contact].self, forKey: .contacts)) ?? []
            p.threads = (try? c.decode([ChatThread].self, forKey: .threads)) ?? []
            p.calls = (try? c.decode([CallLogEntry].self, forKey: .calls)) ?? []
            p.battery = try? c.decodeIfPresent(DeviceStatusEvent.self, forKey: .battery)
            p.outgoingSequence = (try? c.decode(UInt64.self, forKey: .outgoingSequence)) ?? 0
            p.incomingSequence = (try? c.decode(UInt64.self, forKey: .incomingSequence)) ?? 0
            phones = [p]
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(phones, forKey: .phones)
        try c.encodeIfPresent(selectedPhoneId, forKey: .selectedPhoneId)
    }
}

/// Local-first encrypted store.
///
/// Improvisation: the spec calls for GRDB + SQLCipher. To keep the project free of
/// third-party packages, the snapshot is sealed with ChaCha20-Poly1305 using a
/// 256-bit key held in the macOS Keychain. Writes are debounced and atomic.
final class EncryptedStore {
    private let url: URL
    private let key: SymmetricKey
    /// False when the keychain refused the key: nothing is written then, so the readable store stays as it is.
    let canSave: Bool
    private var pending: AppSnapshot?
    private var due: ContinuousClock.Instant?
    private var timer: Task<Void, Never>?
    /// One writer at a time and in order, so an older snapshot can never land on top of a newer one.
    private let writer = DispatchQueue(label: "phonepigeon.store", qos: .utility)

    init() {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("PhonePigeon", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        url = dir.appendingPathComponent("store.sealed")
        (key, canSave) = Keychain.storageKey()
    }

    func load() -> AppSnapshot {
        guard let data = try? Data(contentsOf: url) else { return AppSnapshot() }
        guard let box = try? ChaChaPoly.SealedBox(combined: data),
              let plain = try? ChaChaPoly.open(box, using: key),
              let snap = try? PayloadCodec.decode(AppSnapshot.self, from: plain)
        else {
            guard canSave else { return AppSnapshot() } // the file is fine, only its key is out of reach
            // Unreadable (key lost, corruption, schema change): keep the file so the next save cannot destroy it.
            try? FileManager.default.removeItem(at: backup)
            try? FileManager.default.copyItem(at: url, to: backup)
            NSLog("PhonePigeon: local store could not be read; kept a copy at %@", backup.path)
            return AppSnapshot()
        }
        return snap
    }

    private var backup: URL { url.appendingPathExtension("bak") }

    /// Saves soon. A later call never postpones a write that is already planned earlier, so steady traffic cannot put it off forever.
    func save(_ snapshot: AppSnapshot, within delay: Duration = .milliseconds(400)) {
        guard canSave else { return }
        pending = snapshot
        let when = ContinuousClock.now + delay
        if let due, due <= when { return }
        due = when
        timer?.cancel()
        timer = Task { [weak self] in
            try? await Task.sleep(until: when, clock: .continuous)
            guard !Task.isCancelled else { return }
            self?.writePending()
        }
    }

    private func writePending() {
        timer?.cancel(); timer = nil; due = nil
        guard let snapshot = pending else { return }
        pending = nil
        // JSON-encoding every thread and contact photo is real work: keep it (and the disk write) off the main thread.
        writer.async { [url, key] in Self.write(snapshot, to: url, key: key) }
    }

    /// Writes what is waiting and returns when it is on disk (the app is about to quit).
    func flush() {
        writePending()
        writer.sync {}
    }

    nonisolated private static func write(_ snapshot: AppSnapshot, to url: URL, key: SymmetricKey) {
        guard let plain = try? PayloadCodec.encode(snapshot),
              let sealed = try? ChaChaPoly.seal(plain, using: key).combined else { return }
        do { try sealed.write(to: url, options: [.atomic, .completeFileProtection]) }
        catch {
            // Not every volume supports file protection; the contents are encrypted either way.
            do { try sealed.write(to: url, options: .atomic) }
            catch { NSLog("PhonePigeon: could not save the local store: %@", error.localizedDescription) }
        }
    }

    func wipe() {
        pending = nil; timer?.cancel(); timer = nil; due = nil
        writer.sync {}
        try? FileManager.default.removeItem(at: url)
        try? FileManager.default.removeItem(at: backup) // an old copy holds the same messages
    }
}
