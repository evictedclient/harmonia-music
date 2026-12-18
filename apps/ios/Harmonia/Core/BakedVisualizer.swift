import Foundation

/// One frame of server-baked visualizer data.
struct BakedVisualFrame: Equatable {
    let bands: [Float]
    let waveform: [Float]
    let rms: Float
    let peak: Float
    let energy: Float
    let beat: Bool
}

/// Decoded `HMLV` v1 baked visualizer data (see `docs/API.md`).
///
/// Header (20 bytes, little-endian): magic `HMLV`, version u8, fps u8, bands
/// u8 (64), waveform u8 (128), frame_count u32, duration_ms u32, sample_rate
/// u32. Each frame is 196 bytes: 64 bands u8 (0..255), 128 waveform i8
/// (-127..127), rms u8, peak u8, energy u8, flags u8 (bit 0 = beat).
///
/// The raw payload is kept once and frames are decoded on demand, so a long
/// song does not hold tens of thousands of pre-decoded frame arrays in memory.
struct BakedVisualizerData: Equatable {
    let fps: Int
    let durationMs: Int
    let sampleRate: UInt32
    private let data: Data
    private let frameTotal: Int

    static let headerSize = 20
    static let bandCount = 64
    static let waveCount = 128
    static let stride = bandCount + waveCount + 4

    var frameCount: Int { frameTotal }

    static func parse(_ data: Data) -> BakedVisualizerData? {
        guard data.count >= headerSize else { return nil }
        let start = data.startIndex
        guard data[start] == 0x48, data[start + 1] == 0x4D,
              data[start + 2] == 0x4C, data[start + 3] == 0x56 else { return nil }
        guard data[start + 4] == 1 else { return nil }
        let fps = Int(data[start + 5])
        let bandCount = Int(data[start + 6])
        let waveCount = Int(data[start + 7])
        guard fps > 0, fps <= 60, bandCount == Self.bandCount, waveCount == Self.waveCount else { return nil }
        let frameCount = Int(u32(data, start + 8))
        let durationMs = Int(u32(data, start + 12))
        let sampleRate = u32(data, start + 16)
        guard frameCount > 0, frameCount <= 200_000,
              data.count == headerSize + frameCount * stride else { return nil }
        return BakedVisualizerData(
            fps: fps,
            durationMs: durationMs,
            sampleRate: sampleRate,
            data: data,
            frameTotal: frameCount
        )
    }

    private static func u32(_ data: Data, _ offset: Int) -> UInt32 {
        UInt32(data[offset])
            | (UInt32(data[offset + 1]) << 8)
            | (UInt32(data[offset + 2]) << 16)
            | (UInt32(data[offset + 3]) << 24)
    }

    func frame(atMs positionMs: Double) -> BakedVisualFrame? {
        guard frameTotal > 0 else { return nil }
        let seconds = max(0.0, positionMs) / 1000.0
        var index = Int(seconds * Double(fps))
        if index < 0 { index = 0 }
        if index >= frameTotal { index = frameTotal - 1 }
        let frameStart = data.startIndex + Self.headerSize + index * Self.stride
        var bands = [Float](repeating: 0, count: Self.bandCount)
        for i in 0..<Self.bandCount {
            bands[i] = Float(data[frameStart + i]) / 255.0
        }
        let waveStart = frameStart + Self.bandCount
        var waveform = [Float](repeating: 0, count: Self.waveCount)
        for i in 0..<Self.waveCount {
            waveform[i] = Float(Int8(bitPattern: data[waveStart + i])) / 127.0
        }
        let levelStart = waveStart + Self.waveCount
        return BakedVisualFrame(
            bands: bands,
            waveform: waveform,
            rms: Float(data[levelStart]) / 255.0,
            peak: Float(data[levelStart + 1]) / 255.0,
            energy: Float(data[levelStart + 2]) / 255.0,
            beat: (data[levelStart + 3] & 1) != 0
        )
    }

    func asSpectrumFrame(atMs positionMs: Double) -> SpectrumFrame? {
        guard let frame = frame(atMs: positionMs) else { return nil }
        return SpectrumFrame(
            bands: frame.bands,
            waveform: frame.waveform,
            rms: frame.rms,
            peak: frame.peak,
            energy: frame.energy,
            beat: frame.beat,
            sampleRate: Double(sampleRate),
            serial: 0
        )
    }
}
