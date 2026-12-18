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
struct BakedVisualizerData: Equatable {
    let fps: Int
    let durationMs: Int
    let sampleRate: UInt32
    private let frames: [BakedVisualFrame]

    var frameCount: Int { frames.count }

    static func parse(_ data: Data) -> BakedVisualizerData? {
        let headerSize = 20
        guard data.count >= headerSize else { return nil }
        let bytes = [UInt8](data)
        guard bytes[0] == 0x48, bytes[1] == 0x4D, bytes[2] == 0x4C, bytes[3] == 0x56 else { return nil }
        guard bytes[4] == 1 else { return nil }
        let fps = Int(bytes[5])
        let bandCount = Int(bytes[6])
        let waveCount = Int(bytes[7])
        guard fps > 0, fps <= 60, bandCount == 64, waveCount == 128 else { return nil }
        let frameCount = Int(u32(bytes, 8))
        let durationMs = Int(u32(bytes, 12))
        let sampleRate = u32(bytes, 16)
        let stride = bandCount + waveCount + 4
        guard frameCount > 0, frameCount <= 200_000,
              data.count == headerSize + frameCount * stride else { return nil }
        let raw = [UInt8](data.subdata(in: headerSize..<data.count))
        var decoded: [BakedVisualFrame] = []
        decoded.reserveCapacity(frameCount)
        var offset = 0
        for _ in 0..<frameCount {
            var bands = [Float](repeating: 0, count: bandCount)
            for i in 0..<bandCount {
                bands[i] = Float(raw[offset + i]) / 255.0
            }
            let waveStart = offset + bandCount
            var waveform = [Float](repeating: 0, count: waveCount)
            for i in 0..<waveCount {
                waveform[i] = Float(Int8(bitPattern: raw[waveStart + i])) / 127.0
            }
            let levelStart = waveStart + waveCount
            let rms = Float(raw[levelStart]) / 255.0
            let peak = Float(raw[levelStart + 1]) / 255.0
            let energy = Float(raw[levelStart + 2]) / 255.0
            let beat = (raw[levelStart + 3] & 1) != 0
            decoded.append(BakedVisualFrame(
                bands: bands,
                waveform: waveform,
                rms: rms,
                peak: peak,
                energy: energy,
                beat: beat
            ))
            offset += stride
        }
        return BakedVisualizerData(fps: fps, durationMs: durationMs, sampleRate: sampleRate, frames: decoded)
    }

    private static func u32(_ bytes: [UInt8], _ offset: Int) -> UInt32 {
        UInt32(bytes[offset])
            | (UInt32(bytes[offset + 1]) << 8)
            | (UInt32(bytes[offset + 2]) << 16)
            | (UInt32(bytes[offset + 3]) << 24)
    }

    func frame(atMs positionMs: Double) -> BakedVisualFrame? {
        guard !frames.isEmpty else { return nil }
        let seconds = max(0.0, positionMs) / 1000.0
        var index = Int(seconds * Double(fps))
        if index < 0 { index = 0 }
        if index >= frames.count { index = frames.count - 1 }
        return frames[index]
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
