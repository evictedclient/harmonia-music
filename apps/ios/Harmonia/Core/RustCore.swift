import Foundation

/// Swift-facing error for the shared Rust core.
struct RustCoreError: Error, LocalizedError, Equatable {
    let message: String
    var errorDescription: String? { message }
}

/// Decoded pairing link returned by `harmonia_pairing_parse`.
struct PairingLink: Equatable {
    let url: String
    let token: String
    let wsURL: String
}

/// One analyser frame shared by the local player and the visualiser.
struct SpectrumFrame: Equatable, Sendable {
    var bands: [Float]
    var waveform: [Float]
    var rms: Float
    var peak: Float
    var energy: Float
    var beat: Bool
    var sampleRate: Double
    /// Monotonic arrival counter so identical consecutive frames still count
    /// as fresh data for the visualizer's live/stale check.
    var serial: UInt64 = 0
}

/// Thin, safe wrappers over the C ABI in HarmoniaCore.h.
enum RustCore {
    static let bandCount = 64
    static let waveformCount = 128

    static func protocolVersion() -> UInt32 {
        harmonia_protocol_version()
    }

    static func coreVersion() -> String {
        guard let raw = harmonia_core_version() else { return "unknown" }
        defer { harmonia_string_free(raw) }
        return String(cString: raw)
    }

    static func pairingParse(_ uri: String) -> Result<PairingLink, RustCoreError> {
        guard let raw = uri.withCString({ harmonia_pairing_parse($0) }) else {
            return .failure(RustCoreError(message: "Invalid pairing link."))
        }
        defer { harmonia_string_free(raw) }
        let text = String(cString: raw)
        guard let data = text.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failure(RustCoreError(message: "Invalid pairing link."))
        }
        if (object["ok"] as? Bool) == true,
           let url = object["url"] as? String,
           let token = object["token"] as? String,
           let ws = object["ws_url"] as? String {
            return .success(PairingLink(url: url, token: token, wsURL: ws))
        }
        let error = (object["error"] as? String) ?? "Invalid pairing link."
        return .failure(RustCoreError(message: error))
    }

    static func estimatePositionMs(positionMs: Int64, timestampMs: Int64, speed: Double, nowMs: Int64, durationMs: Int64 = 0) -> Int64 {
        harmonia_estimate_position_ms(positionMs, timestampMs, speed, nowMs, durationMs)
    }
}

/// Owns the Rust FFT analyser handle. Call `process` from one thread at a time.
final class HarmoniaAnalyzer {
    private var handle: UnsafeMutableRawPointer?
    private var frameSerial: UInt64 = 0
    let bandCount: Int

    init?(bands: Int = RustCore.bandCount, waveformPoints: Int = RustCore.waveformCount) {
        guard let created = harmonia_analyzer_new(UInt32(bands), UInt32(waveformPoints)) else { return nil }
        handle = created
        bandCount = bands
    }

    deinit {
        if let handle {
            harmonia_analyzer_free(handle)
        }
    }

    func process(samples: [Float], sampleRate: Double) -> SpectrumFrame? {
        guard let handle, !samples.isEmpty, sampleRate > 0 else { return nil }
        var bands = [Float](repeating: 0, count: RustCore.bandCount)
        var waveform = [Float](repeating: 0, count: RustCore.waveformCount)
        var levels = [Float](repeating: 0, count: 4)
        let ok: UInt32 = samples.withUnsafeBufferPointer { samplePtr in
            bands.withUnsafeMutableBufferPointer { bandsPtr in
                waveform.withUnsafeMutableBufferPointer { wavePtr in
                    levels.withUnsafeMutableBufferPointer { levelsPtr in
                        harmonia_analyzer_process(
                            handle,
                            samplePtr.baseAddress,
                            UInt32(samples.count),
                            UInt32(max(8000, min(192000, sampleRate.rounded()))),
                            bandsPtr.baseAddress,
                            wavePtr.baseAddress,
                            levelsPtr.baseAddress
                        )
                    }
                }
            }
        }
        guard ok == 1 else { return nil }
        frameSerial &+= 1
        return SpectrumFrame(
            bands: bands,
            waveform: waveform,
            rms: levels[0],
            peak: levels[1],
            energy: levels[2],
            beat: levels[3] > 0.5,
            sampleRate: sampleRate,
            serial: frameSerial
        )
    }
}

/// Owns the Rust queue handle for the local-file player.
final class HarmoniaQueue {
    private var handle: UnsafeMutableRawPointer?

    init?() {
        guard let created = harmonia_queue_new() else { return nil }
        handle = created
    }

    deinit {
        if let handle {
            harmonia_queue_free(handle)
        }
    }

    func replace(items: [String], startAt: Int?, shuffle: Bool, repeatMode: RepeatMode, seed: UInt64) {
        guard let handle else { return }
        let json = (try? JSONSerialization.data(withJSONObject: items, options: []))
            .flatMap { String(data: $0, encoding: .utf8) } ?? "[]"
        json.withCString { itemsPtr in
            repeatMode.rawValue.withCString { repeatPtr in
                harmonia_queue_replace(
                    handle,
                    itemsPtr,
                    Int32(startAt ?? -1),
                    shuffle ? 1 : 0,
                    repeatPtr,
                    seed
                )
            }
        }
    }

    func next(manual: Bool) -> Int? {
        guard let handle else { return nil }
        let value = harmonia_queue_next(handle, manual ? 1 : 0)
        return value >= 0 ? Int(value) : nil
    }

    func previous() -> Int? {
        guard let handle else { return nil }
        let value = harmonia_queue_previous(handle)
        return value >= 0 ? Int(value) : nil
    }

    var current: Int? {
        guard let handle else { return nil }
        let value = harmonia_queue_current(handle)
        return value >= 0 ? Int(value) : nil
    }

    @discardableResult
    func setShuffle(_ enabled: Bool, seed: UInt64) -> Int? {
        guard let handle else { return nil }
        let value = harmonia_queue_set_shuffle(handle, enabled ? 1 : 0, seed)
        return value >= 0 ? Int(value) : nil
    }

    @discardableResult
    func setRepeat(_ mode: RepeatMode) -> Bool {
        guard let handle else { return false }
        let result = mode.rawValue.withCString { harmonia_queue_set_repeat(handle, $0) }
        return result == 0
    }

    func jump(to index: Int) -> Int? {
        guard let handle else { return nil }
        let value = harmonia_queue_jump(handle, Int32(index))
        return value >= 0 ? Int(value) : nil
    }

    /// Item indices queued after the current item, in play order.
    var upcoming: [Int] {
        guard let handle else { return [] }
        let count = Int(harmonia_queue_upcoming_count(handle))
        guard count > 0 else { return [] }
        return (0..<count).compactMap { position in
            let value = harmonia_queue_upcoming_at(handle, Int32(position))
            return value >= 0 ? Int(value) : nil
        }
    }

    /// Item indices already played in this pass, most recent first.
    var played: [Int] {
        guard let handle else { return [] }
        let count = Int(harmonia_queue_played_count(handle))
        guard count > 0 else { return [] }
        return (0..<count).compactMap { position in
            let value = harmonia_queue_played_at(handle, Int32(position))
            return value >= 0 ? Int(value) : nil
        }
    }
}
