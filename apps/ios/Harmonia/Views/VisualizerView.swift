import Combine
import Foundation
import SwiftUI

// MARK: - Remote visualizer feed

/// Holds spectrum frames relayed from the PC. Kept separate from AppModel so
/// 30 fps updates only invalidate the visualizer stage, not every screen.
@MainActor
final class RemoteVisualizerFeed: ObservableObject {
    @Published private(set) var frame: SpectrumFrame? = nil
    @Published private(set) var live: Bool = false

    private var staleTask: Task<Void, Never>?
    private var generation: UInt64 = 0
    private var frameSerial: UInt64 = 0

    func push(_ incoming: VisualizerFrame) {
        pushSpectrum(incoming.asSpectrumFrame())
    }

    /// Push a ready spectrum frame (for example a baked library frame).
    func pushSpectrum(_ incoming: SpectrumFrame) {
        var converted = incoming
        frameSerial &+= 1
        converted.serial = frameSerial
        frame = converted
        live = true
        generation &+= 1
        let token = generation
        staleTask?.cancel()
        staleTask = Task { [weak self] in
            do {
                try await Task.sleep(nanoseconds: 1_100_000_000)
            } catch {
                return
            }
            guard let self, !Task.isCancelled, self.generation == token else { return }
            self.live = false
        }
    }

    func clear() {
        staleTask?.cancel()
        staleTask = nil
        generation &+= 1
        frame = nil
        live = false
    }
}

// MARK: - Shared helpers

struct RGBColor {
    var r: Double
    var g: Double
    var b: Double

    init(r: Double, g: Double, b: Double) {
        self.r = r
        self.g = g
        self.b = b
    }

    init(hex: UInt32) {
        self.r = Double((hex >> 16) & 0xFF)
        self.g = Double((hex >> 8) & 0xFF)
        self.b = Double(hex & 0xFF)
    }

    func color(_ alpha: Double = 1) -> Color {
        Color(
            .sRGB,
            red: r / 255.0,
            green: g / 255.0,
            blue: b / 255.0,
            opacity: VisualMath.clamp01(alpha)
        )
    }
}

private enum VisualMath {
    static func clamp01(_ value: Double) -> Double {
        guard value.isFinite else { return 0 }
        return min(1, max(0, value))
    }

    static func clamp(_ value: Double, _ lower: Double, _ upper: Double) -> Double {
        guard value.isFinite else { return lower }
        return min(upper, max(lower, value))
    }

    static func rgba(_ color: RGBColor, _ alpha: Double) -> Color {
        color.color(alpha)
    }

    static func mix(_ a: RGBColor, _ b: RGBColor, _ t: Double) -> RGBColor {
        let amount = t.isFinite ? t : 0
        return RGBColor(
            r: min(255, max(0, (a.r + (b.r - a.r) * amount).rounded())),
            g: min(255, max(0, (a.g + (b.g - a.g) * amount).rounded())),
            b: min(255, max(0, (a.b + (b.b - a.b) * amount).rounded()))
        )
    }

    /// JavaScript `Math.round` for non-negative values (round half up).
    static func jsRound(_ value: Double) -> Double {
        floor(value + 0.5)
    }
}

struct VisualPalette {
    let a: RGBColor
    let b: RGBColor
    let c: RGBColor

    init(_ palette: VisualizerPalette) {
        switch palette {
        case .lantern:
            a = RGBColor(hex: 0xF3C969)
            b = RGBColor(hex: 0xFF9B6B)
            c = RGBColor(hex: 0xF4EDDF)
        case .tidal:
            a = RGBColor(hex: 0x62E0CF)
            b = RGBColor(hex: 0x4AA8C9)
            c = RGBColor(hex: 0xDCFFF8)
        case .orchid:
            a = RGBColor(hex: 0xB8A1FF)
            b = RGBColor(hex: 0xF09AE0)
            c = RGBColor(hex: 0xFFE8FA)
        case .coral:
            a = RGBColor(hex: 0xFF7E6B)
            b = RGBColor(hex: 0xFFB56B)
            c = RGBColor(hex: 0xFFE7D6)
        case .mono:
            a = RGBColor(hex: 0xF4EDDF)
            b = RGBColor(hex: 0xA9B9BE)
            c = RGBColor(hex: 0x6D7F85)
        }
    }
}

private func point(_ x: Double, _ y: Double) -> CGPoint {
    CGPoint(x: x, y: y)
}

private func rect(_ x: Double, _ y: Double, _ width: Double, _ height: Double) -> CGRect {
    CGRect(x: x, y: y, width: width, height: height)
}

// MARK: - Visual state

struct VisualParticle {
    var x: Double
    var y: Double
    var vx: Double
    var vy: Double
    var size: Double
    var seed: Double
    var alpha: Double
}

struct VisualRenderState {
    let mode: VisualizerMode
    let bands: [Double]
    let peaks: [Double]
    let waveform: [Double]
    let particles: [VisualParticle]
    let t: Double
    let dt: Double
    let live: Bool
    let motion: Double
    let beat: Double
    let energy: Double
    let palette: VisualPalette
    let mirror: Bool
    let reduce: Bool
    let rotation: Double
}

// MARK: - Engine (port of apps/desktop/src/visualizer.ts)

/// Retains smoothing state across `TimelineView` ticks. Reference type stored
/// in `@State`; mutated only from the SwiftUI render pass on the main thread.
final class VisualizerEngine {
    static let bandCount = 64
    static let waveCount = 128

    private var bands = [Double](repeating: 0, count: VisualizerEngine.bandCount)
    private var peaks = [Double](repeating: 0, count: VisualizerEngine.bandCount)
    private var wave = [Double](repeating: 0, count: VisualizerEngine.waveCount)
    private var particles: [VisualParticle] = []
    private var particlesInitialized = false
    private var started: TimeInterval?
    private var last: TimeInterval = 0
    private var frameAt: TimeInterval = 0
    private var lastFrame: SpectrumFrame?
    private var rotation: Double = 0
    private var beatPulse: Double = 0
    private var energy: Double = 0

    func step(
        frame: SpectrumFrame?,
        date: Date,
        sensitivity: Double,
        smoothing: Double,
        mirror: Bool,
        mode: VisualizerMode,
        palette: VisualizerPalette,
        reduceMotion: Bool,
        size: CGSize
    ) -> VisualRenderState {
        let now = date.timeIntervalSinceReferenceDate
        if started == nil {
            started = now
            last = now
        }
        let t = now - (started ?? now)
        let dt = min(0.05, max(0, now - last))
        last = now

        let w = Double(size.width)
        let h = Double(size.height)
        if !particlesInitialized && w > 1 && h > 1 {
            particles = Self.makeParticles(count: 72, w: w, h: h)
            particlesInitialized = true
        }

        // The shared sensitivity control is boosted 3x so small bands stay visible.
        let sens = (sensitivity.isFinite ? sensitivity : 1.0) * 3.0
        let smooth = VisualMath.clamp(smoothing.isFinite ? smoothing : 0.72, 0, 0.95)
        let motion = reduceMotion ? 0.25 : 1.0

        var liveNow = false
        if let frame {
            let isNewFrame: Bool
            if let previous = lastFrame {
                isNewFrame = previous != frame
            } else {
                isNewFrame = true
            }
            if isNewFrame {
                lastFrame = frame
                frameAt = now
                if frame.beat { beatPulse = 1 }
                energy += (Double(frame.energy) - energy) * 0.25
            }
            liveNow = now - frameAt <= 0.9
        } else {
            lastFrame = nil
        }

        beatPulse *= exp(-dt * (reduceMotion ? 3 : 5.6))
        rotation += dt * 0.055 * motion
        if !liveNow {
            energy += (0.06 - energy) * min(1, dt * 1.5)
        }

        var targetBands = [Double](repeating: 0, count: Self.bandCount)
        if liveNow, let frame {
            for i in 0..<Self.bandCount {
                let raw = i < frame.bands.count ? Double(frame.bands[i]) : 0
                targetBands[i] = VisualMath.clamp01(raw * sens)
            }
        } else {
            for i in 0..<Self.bandCount {
                let u = Double(i) / Double(Self.bandCount - 1)
                let base = (1 - u) * 0.11 + 0.025
                let swell = 0.07 * sin(t * 0.55 + u * 5.2) + 0.035 * sin(t * 0.31 - Double(i) * 0.42)
                targetBands[i] = VisualMath.clamp01(base + swell + 0.018 * sin(t * 1.2 + Double(i)))
            }
        }

        let tau = 0.035 + smooth * 0.34
        let k = 1 - exp(-dt / tau)
        let reset = bands.allSatisfy { $0 == 0 } && wave.allSatisfy { $0 == 0 }
        let kk = reset ? 1.0 : k

        for i in 0..<Self.bandCount {
            let goal = targetBands[i]
            bands[i] += (goal - bands[i]) * kk
            let decay = dt * (reduceMotion ? 0.12 : 0.28)
            peaks[i] = max(bands[i], peaks[i] - decay)
        }

        for i in 0..<Self.waveCount {
            var goal = 0.0
            if liveNow, let frame {
                let raw = i < frame.waveform.count ? Double(frame.waveform[i]) : 0
                goal = raw * sens
            } else {
                let x = Double(i) / Double(Self.waveCount - 1)
                goal = 0.12 * sin(x * 9 + t * 0.7) + 0.06 * sin(x * 21 - t * 0.45)
            }
            goal = VisualMath.clamp(goal, -1, 1)
            wave[i] += (goal - wave[i]) * kk
        }

        let beat = min(1.0, beatPulse * (0.55 + 0.45 * motion))
        let energyValue = min(1.0, energy * (0.4 + 0.6 * motion))
        let paletteRGB = VisualPalette(palette)

        if mode == .drift && w > 1 && h > 1 {
            updateDriftParticles(
                w: w,
                h: h,
                t: t,
                dt: dt,
                energy: energyValue,
                motion: motion,
                reduce: reduceMotion
            )
        }

        return VisualRenderState(
            mode: mode,
            bands: bands,
            peaks: peaks,
            waveform: wave,
            particles: particles,
            t: t,
            dt: dt,
            live: liveNow,
            motion: motion,
            beat: beat,
            energy: energyValue,
            palette: paletteRGB,
            mirror: mirror,
            reduce: reduceMotion,
            rotation: rotation
        )
    }

    private func updateDriftParticles(
        w: Double,
        h: Double,
        t: Double,
        dt: Double,
        energy: Double,
        motion: Double,
        reduce: Bool
    ) {
        let baseY = h * 0.88
        let rawCount = (w * h) / 7200.0
        let maxParticles = Int(min(84.0, max(34.0, VisualMath.jsRound(rawCount))))
        while particles.count < maxParticles {
            let idx = particles.count
            let modBase = max(1.0, floor(baseY))
            particles.append(VisualParticle(
                x: (sin(Double(idx) * 99.7) * 0.5 + 0.5) * w,
                y: baseY - Double(idx * 37).truncatingRemainder(dividingBy: modBase),
                vx: sin(Double(idx) * 4.2) * 8,
                vy: -(8 + Double(idx % 9) * 2),
                size: 1 + Double(idx % 5) * 0.5,
                seed: Double(idx) * 13.37,
                alpha: 0.3 + Double(idx % 4) * 0.14
            ))
        }

        let activeCount = min(maxParticles, particles.count)
        let speedScale = motion * (0.55 + energy * 1.7) + 0.1
        for i in 0..<activeCount {
            let bandPosition = VisualMath.clamp01(particles[i].x / w)
            let bandIndex = min(Self.bandCount - 1, max(0, Int(floor(bandPosition * Double(Self.bandCount - 1)))))
            let band = bands[bandIndex]
            if !reduce {
                particles[i].x += (particles[i].vx * 0.35 + sin(t * 0.7 + particles[i].seed) * 9 + (band - 0.2) * 16) * dt * motion
                particles[i].y += (particles[i].vy * speedScale) * dt
            }
            if particles[i].y < h * 0.08 {
                particles[i].y = baseY - 4
                particles[i].x = (particles[i].x + w * 0.37 + particles[i].seed).truncatingRemainder(dividingBy: w)
            }
            if particles[i].x < -8 { particles[i].x = w + 6 }
            if particles[i].x > w + 8 { particles[i].x = -6 }
        }
    }

    private static func makeParticles(count: Int, w: Double, h: Double) -> [VisualParticle] {
        var out: [VisualParticle] = []
        out.reserveCapacity(count)
        var seed: UInt32 = 1234567
        func rnd() -> Double {
            seed = seed &* 1664525 &+ 1013904223
            return Double(seed) / 4294967296.0
        }
        for _ in 0..<count {
            let x = rnd() * w
            let y = rnd() * h
            let vx = (rnd() - 0.5) * 8
            let vy = -(6 + rnd() * 18)
            let size = 0.8 + rnd() * 2.2
            let particleSeed = rnd() * 100
            let alpha = 0.25 + rnd() * 0.6
            out.append(VisualParticle(x: x, y: y, vx: vx, vy: vy, size: size, seed: particleSeed, alpha: alpha))
        }
        return out
    }
}

// MARK: - View

struct VisualizerView: View {
    let mode: VisualizerMode
    let palette: VisualizerPalette
    var sensitivity: Double = 1.0
    var smoothing: Double = 0.72
    var mirror: Bool = false
    let frame: SpectrumFrame?
    var reduceMotion: Bool = false

    @State private var engine = VisualizerEngine()

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { timeline in
            Canvas { context, size in
                let state = engine.step(
                    frame: frame,
                    date: timeline.date,
                    sensitivity: sensitivity,
                    smoothing: smoothing,
                    mirror: mirror,
                    mode: mode,
                    palette: palette,
                    reduceMotion: reduceMotion,
                    size: size
                )
                VisualizerPainter.draw(state: state, context: &context, size: size)
            }
        }
        .background(Color.abyss)
        .clipped()
        .accessibilityHidden(true)
    }
}

// MARK: - Painter (port of apps/desktop/src/visualizer.ts)

enum VisualizerPainter {
    static func draw(state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        guard size.width > 1, size.height > 1 else { return }
        switch state.mode {
        case .spectrum:
            drawSpectrum(state, context: &context, size: size)
        case .bloom:
            drawBloom(state, context: &context, size: size)
        case .ribbon:
            drawRibbon(state, context: &context, size: size)
        case .drift:
            drawDrift(state, context: &context, size: size)
        case .horizon:
            drawHorizon(state, context: &context, size: size)
        }
    }

    // MARK: Shading helpers

    private static func linearShading(_ stops: [(Color, Double)], from: CGPoint, to: CGPoint) -> GraphicsContext.Shading {
        let gradient = Gradient(stops: stops.map { Gradient.Stop(color: $0.0, location: CGFloat($0.1)) })
        return .linearGradient(gradient, startPoint: from, endPoint: to)
    }

    private static func radialShading(_ stops: [(Color, Double)], center: CGPoint, startRadius: Double, endRadius: Double) -> GraphicsContext.Shading {
        let gradient = Gradient(stops: stops.map { Gradient.Stop(color: $0.0, location: CGFloat($0.1)) })
        return .radialGradient(gradient, center: center, startRadius: CGFloat(startRadius), endRadius: CGFloat(endRadius))
    }

    private static func circlePath(cx: Double, cy: Double, radius: Double) -> Path {
        Path(ellipseIn: rect(cx - radius, cy - radius, radius * 2, radius * 2))
    }

    private static func ellipsePath(cx: Double, cy: Double, rx: Double, ry: Double) -> Path {
        Path(ellipseIn: rect(cx - rx, cy - ry, rx * 2, ry * 2))
    }

    private static func barPath(
        x: Double,
        y: Double,
        width: Double,
        height: Double,
        topRadius: Double,
        bottomRadius: Double
    ) -> Path {
        let w = max(0, width)
        let h = max(0, height)
        let tr = min(max(0, topRadius), min(w / 2, h / 2))
        let br = min(max(0, bottomRadius), min(w / 2, h / 2))
        var path = Path()
        path.move(to: point(x, y + h - br))
        path.addLine(to: point(x, y + tr))
        path.addQuadCurve(to: point(x + tr, y), control: point(x, y))
        path.addLine(to: point(x + w - tr, y))
        path.addQuadCurve(to: point(x + w, y + tr), control: point(x + w, y))
        path.addLine(to: point(x + w, y + h - br))
        path.addQuadCurve(to: point(x + w - br, y + h), control: point(x + w, y + h))
        path.addLine(to: point(x + br, y + h))
        path.addQuadCurve(to: point(x, y + h - br), control: point(x, y + h))
        path.closeSubpath()
        return path
    }

    // MARK: Spectrum

    private static func drawSpectrum(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let beat = state.beat
        let mirror = state.mirror
        let padX = max(20.0, w * 0.075)
        let count = 64
        let step = (w - padX * 2) / Double(count)
        let barW = max(2.0, step * 0.64)
        let baseY = h * 0.84
        let maxH = h * 0.5
        let x0 = padX + (step - barW) / 2

        // Low glow pooling at the baseline.
        context.fill(
            Path(rect(0, baseY - maxH * 0.75, w, maxH + 60)),
            with: radialShading(
                [
                    (VisualMath.rgba(palette.a, 0.16 + beat * 0.06), 0),
                    (VisualMath.rgba(palette.b, 0.05), 0.55),
                    (VisualMath.rgba(palette.b, 0), 1),
                ],
                center: point(w / 2, baseY),
                startRadius: 0,
                endRadius: w * 0.55
            )
        )

        let grad = linearShading(
            [
                (VisualMath.rgba(palette.a, 0.92), 0),
                (VisualMath.rgba(palette.b, 0.95), 0.55),
                (VisualMath.rgba(palette.c, 0.98), 1),
            ],
            from: point(0, baseY),
            to: point(0, baseY - maxH)
        )

        var bars = Path()
        var peaks = Path()
        for i in 0..<count {
            let value = state.bands[i]
            let height = max(3, value * maxH)
            let x = x0 + Double(i) * step
            bars.addPath(barPath(
                x: x,
                y: baseY - height,
                width: barW,
                height: height,
                topRadius: min(barW / 2, 5),
                bottomRadius: 1.5
            ))
            let peak = max(value, state.peaks[i])
            let peakY = baseY - 6 - peak * maxH
            peaks.addPath(Path(rect(x, max(baseY - maxH - 4, peakY), barW, 1.6)))
        }
        context.fill(bars, with: grad)
        context.fill(peaks, with: .color(VisualMath.rgba(palette.c, 0.72)))

        // Reflected bars below the baseline.
        let reflectionAlpha = mirror ? 0.28 : 0.14
        let reflectionGrad = linearShading(
            [
                (VisualMath.rgba(palette.a, 0.85 * reflectionAlpha), 0),
                (VisualMath.rgba(palette.b, 0), 1),
            ],
            from: point(0, baseY),
            to: point(0, baseY + maxH * 0.6)
        )
        var reflection = Path()
        for i in 0..<count {
            let height = max(2, state.bands[i] * maxH * 0.55)
            reflection.addPath(Path(rect(x0 + Double(i) * step, baseY, barW, height)))
        }
        context.fill(reflection, with: reflectionGrad)

        // Hairline baseline.
        context.fill(Path(rect(padX, baseY + 1, w - padX * 2, 1)), with: .color(VisualMath.rgba(palette.c, 0.14)))

        if mirror {
            var mirrored = Path()
            for i in stride(from: 0, to: count, by: 2) {
                let height = max(2, state.bands[i] * maxH * 0.85)
                let x = x0 + Double(i) * step
                let xm = w - x - barW
                mirrored.addPath(barPath(
                    x: xm,
                    y: baseY - height,
                    width: barW,
                    height: height,
                    topRadius: barW / 2,
                    bottomRadius: 1.5
                ))
            }
            context.drawLayer { layer in
                layer.opacity = 0.22
                layer.fill(mirrored, with: grad)
            }
        }
    }

    // MARK: Bloom

    private static func drawBloom(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let beat = state.beat
        let energy = state.energy
        let mirror = state.mirror
        let cx = w / 2
        let cy = h * 0.43
        let minDim = min(w, h)
        let inner = minDim * (0.118 + beat * 0.012)
        let maxLen = minDim * 0.33
        let spokes = mirror ? 96 : 72

        // Halo.
        context.fill(
            circlePath(cx: cx, cy: cy, radius: inner * 3.4),
            with: radialShading(
                [
                    (VisualMath.rgba(palette.a, 0.18 + beat * 0.08), 0),
                    (VisualMath.rgba(palette.b, 0.07 + energy * 0.06), 0.5),
                    (VisualMath.rgba(palette.b, 0), 1),
                ],
                center: point(cx, cy),
                startRadius: inner * 0.2,
                endRadius: inner * 3.4
            )
        )

        for k in 0..<spokes {
            let half = k < spokes / 2 ? k : spokes - 1 - k
            let bandIndex = min(
                VisualizerEngine.bandCount - 1,
                Int(VisualMath.jsRound((Double(half) / Double(spokes / 2 - 1)) * 54.0)) + (mirror ? 2 : 0)
            )
            let value = state.bands[bandIndex]
            let angle = (Double(k) / Double(spokes)) * Double.pi * 2
                + state.rotation * (mirror ? -1 : 1) * 1.8
            let length = 5 + value * maxLen * (0.8 + 0.55 * value) + beat * 5
            let r0 = inner + 3
            let r1 = inner + length
            let cosA = cos(angle)
            let sinA = sin(angle)
            let colour = VisualMath.mix(
                VisualMath.mix(palette.a, palette.b, min(1, value * 1.35)),
                palette.c,
                max(0, value - 0.55) * 1.4
            )
            var spoke = Path()
            spoke.move(to: point(cx + cosA * r0, cy + sinA * r0))
            spoke.addLine(to: point(cx + cosA * r1, cy + sinA * r1))
            context.stroke(
                spoke,
                with: .color(VisualMath.rgba(colour, 0.45 + value * 0.5)),
                style: StrokeStyle(lineWidth: CGFloat(1.6 + value * 3.4), lineCap: .round)
            )
            if value > 0.5 {
                context.fill(
                    circlePath(cx: cx + cosA * (r1 + 3), cy: cy + sinA * (r1 + 3), radius: 1.2 + value * 1.4),
                    with: .color(VisualMath.rgba(palette.c, (value - 0.5) * 1.3))
                )
            }
        }

        // Inner tuner ring and centre dial.
        context.stroke(
            circlePath(cx: cx, cy: cy, radius: inner),
            with: .color(VisualMath.rgba(palette.c, 0.34)),
            lineWidth: 1.2
        )
        context.stroke(
            circlePath(cx: cx, cy: cy, radius: inner * 0.72),
            with: .color(VisualMath.rgba(palette.a, 0.3)),
            lineWidth: 1
        )
        context.fill(
            circlePath(cx: cx, cy: cy, radius: 2.2 + beat * 1.8),
            with: .color(VisualMath.rgba(palette.a, 0.85))
        )

        // Orbiting lantern bead.
        let orbAngle = state.rotation * 3.4 * state.motion
        let orbRadius = inner * 1.22
        context.fill(
            circlePath(cx: cx + cos(orbAngle) * orbRadius, cy: cy + sin(orbAngle) * orbRadius, radius: 2.4),
            with: .color(VisualMath.rgba(palette.c, 0.9))
        )
        if mirror {
            context.fill(
                circlePath(cx: cx - cos(orbAngle) * orbRadius, cy: cy - sin(orbAngle) * orbRadius, radius: 1.8),
                with: .color(VisualMath.rgba(palette.a, 0.65))
            )
        }
    }

    // MARK: Ribbon

    private static func drawRibbon(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let beat = state.beat
        let cy = h * 0.47
        let maxAmp = h * (state.live ? 0.2 : 0.12) * (1 + beat * 0.16)
        let xStart = 14.0
        let xEnd = w - 14

        let glow = radialShading(
            [
                (VisualMath.rgba(palette.b, 0.1 + beat * 0.04), 0),
                (VisualMath.rgba(palette.b, 0), 1),
            ],
            center: point(w / 2, cy),
            startRadius: 0,
            endRadius: w * 0.48
        )

        func wavePath(amplitude: Double, phase: Double, mirrorScale: Double) -> Path {
            var path = Path()
            let count = 80
            for i in 0...count {
                let u = Double(i) / Double(count)
                let source = (u + phase).truncatingRemainder(dividingBy: 1.0)
                let index = max(0, min(VisualizerEngine.waveCount - 1, Int(VisualMath.jsRound(source * Double(VisualizerEngine.waveCount - 1)))))
                let envelope = 0.55 + 0.45 * sin(u * Double.pi)
                let y = cy + state.waveform[index] * amplitude * envelope * mirrorScale
                let x = xStart + u * (xEnd - xStart)
                if i == 0 {
                    path.move(to: point(x, y))
                } else {
                    let prevU = (Double(i) - 0.5) / Double(count)
                    let midSource = (prevU + phase).truncatingRemainder(dividingBy: 1.0)
                    let midIndex = max(0, min(VisualizerEngine.waveCount - 1, Int(VisualMath.jsRound(midSource * Double(VisualizerEngine.waveCount - 1)))))
                    let midY = cy + state.waveform[midIndex] * amplitude * (0.55 + 0.45 * sin(prevU * Double.pi)) * mirrorScale
                    let midX = xStart + prevU * (xEnd - xStart)
                    path.addQuadCurve(to: point(x, y), control: point(midX, midY))
                }
            }
            return path
        }

        func strokeWave(_ ctx: inout GraphicsContext, amplitude: Double, phase: Double, mirrorScale: Double, width: Double, alpha: Double, shift: Int) {
            let colour: RGBColor
            switch shift {
            case 1: colour = palette.c
            case -1: colour = palette.a
            default: colour = palette.b
            }
            let path = wavePath(amplitude: amplitude, phase: phase, mirrorScale: mirrorScale)
            ctx.stroke(
                path,
                with: .color(VisualMath.rgba(colour, alpha)),
                style: StrokeStyle(lineWidth: CGFloat(width), lineCap: .round, lineJoin: .round)
            )
        }

        // Background glow and additive glow passes (wide low-alpha strokes).
        context.drawLayer { layer in
            layer.fill(Path(rect(0, 0, w, h)), with: glow)
            layer.blendMode = .plusLighter
            let path1 = wavePath(amplitude: maxAmp, phase: 0, mirrorScale: 1)
            layer.stroke(
                path1,
                with: .color(VisualMath.rgba(palette.b, 0.06)),
                style: StrokeStyle(lineWidth: 9, lineCap: .round, lineJoin: .round)
            )
            let path2 = wavePath(amplitude: maxAmp * 0.82, phase: 0.08, mirrorScale: -1)
            layer.stroke(
                path2,
                with: .color(VisualMath.rgba(palette.c, 0.05)),
                style: StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round)
            )
        }
        strokeWave(&context, amplitude: maxAmp * 0.72, phase: 0.16, mirrorScale: 1, width: 1.3, alpha: 0.45, shift: -1)
        strokeWave(&context, amplitude: maxAmp * 0.88, phase: 0.07, mirrorScale: state.mirror ? -1 : 1, width: 1.6, alpha: 0.55, shift: 1)
        strokeWave(&context, amplitude: maxAmp, phase: 0, mirrorScale: 1, width: 2.6, alpha: 0.96, shift: 0)

        // Fine axis ticks.
        var ticks = Path()
        var x = xStart
        while x < xEnd {
            ticks.addPath(Path(rect(x, cy - 0.5, 1, 1)))
            x += 28
        }
        context.fill(ticks, with: .color(VisualMath.rgba(palette.c, 0.11)))
        context.fill(Path(rect(xStart, cy, xEnd - xStart, 1)), with: .color(VisualMath.rgba(palette.c, 0.14)))
    }

    // MARK: Drift

    private static func drawDrift(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let beat = state.beat
        let bands = state.bands
        let particles = state.particles
        let rawCount = (w * h) / 7200.0
        let maxParticles = Int(min(84.0, max(34.0, VisualMath.jsRound(rawCount))))
        let activeCount = min(maxParticles, particles.count)

        // Baseline spectrum as a low "waterline" glow.
        let baseY = h * 0.88
        let bandWidth = w / Double(VisualizerEngine.bandCount)
        for i in 0..<VisualizerEngine.bandCount {
            let value = bands[i]
            let bandHeight = value * h * 0.16
            context.fill(
                Path(rect(Double(i) * bandWidth, baseY - bandHeight, bandWidth + 1, bandHeight)),
                with: .color(VisualMath.rgba(VisualMath.mix(palette.b, palette.c, value), 0.07 + value * 0.08))
            )
        }
        let waterGlow = linearShading(
            [
                (VisualMath.rgba(palette.a, 0), 0),
                (VisualMath.rgba(palette.a, 0.1 + beat * 0.05), 0.7),
                (VisualMath.rgba(palette.a, 0), 1),
            ],
            from: point(0, baseY - 40),
            to: point(0, baseY + 20)
        )
        context.fill(Path(rect(0, baseY - 40, w, 70)), with: waterGlow)

        // Beat ring rising from the lower centre.
        if beat > 0.02 {
            let ringRadius = min(w, h) * (0.16 + (1 - beat) * 0.24)
            context.stroke(
                ellipsePath(cx: w / 2, cy: baseY - 4, rx: ringRadius, ry: ringRadius * 0.28),
                with: .color(VisualMath.rgba(palette.c, beat * 0.25)),
                lineWidth: 1.2
            )
        }

        guard activeCount > 0 else {
            drawDriftMirror(state, context: &context, size: size)
            return
        }

        // Constellation lines.
        for i in 0..<activeCount {
            let a = particles[i]
            for j in (i + 1)..<activeCount {
                let b = particles[j]
                let dx = a.x - b.x
                let dy = a.y - b.y
                let d2 = dx * dx + dy * dy
                if d2 < 5600 {
                    let alpha = (1 - d2 / 5600) * 0.16
                    var line = Path()
                    line.move(to: point(a.x, a.y))
                    line.addLine(to: point(b.x, b.y))
                    context.stroke(line, with: .color(VisualMath.rgba(palette.b, alpha)), lineWidth: 0.8)
                }
            }
        }

        // Particle dots tinted by the local band.
        for i in 0..<activeCount {
            let particle = particles[i]
            let u = VisualMath.clamp01(particle.x / w)
            let bandIndex = min(VisualizerEngine.bandCount - 1, max(0, Int(floor(u * Double(VisualizerEngine.bandCount - 1)))))
            let band = bands[bandIndex]
            let colour = VisualMath.mix(palette.a, palette.c, min(1, band * 1.2 + Double(i % 3) * 0.08))
            let radius = particle.size * (0.75 + band * 1.7)
            context.fill(
                circlePath(cx: particle.x, cy: particle.y, radius: radius),
                with: .color(VisualMath.rgba(colour, particle.alpha * (0.55 + band * 0.7)))
            )
        }

        drawDriftMirror(state, context: &context, size: size)
    }

    private static func drawDriftMirror(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        guard state.mirror else { return }
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let shade = linearShading(
            [
                (VisualMath.rgba(palette.a, 0), 0),
                (VisualMath.rgba(palette.c, 0.06), 0.5),
                (VisualMath.rgba(palette.a, 0), 1),
            ],
            from: point(w, 0),
            to: point(0, 0)
        )
        context.fill(Path(rect(0, h * 0.2, w, h * 0.6)), with: shade)
    }

    // MARK: Horizon

    private static func drawHorizon(_ state: VisualRenderState, context: inout GraphicsContext, size: CGSize) {
        let w = Double(size.width)
        let h = Double(size.height)
        let palette = state.palette
        let beat = state.beat
        let mirror = state.mirror
        let horizon = h * 0.56
        let sunX = w * 0.5
        let sunY = h * 0.33
        let sunR = min(w, h) * (0.105 + beat * 0.012)

        let haloShading = radialShading(
            [
                (VisualMath.rgba(palette.a, 0.34 + beat * 0.1), 0),
                (VisualMath.rgba(palette.b, 0.12), 0.45),
                (VisualMath.rgba(palette.b, 0), 1),
            ],
            center: point(sunX, sunY),
            startRadius: sunR * 0.2,
            endRadius: sunR * 3.2
        )
        let sunShading = linearShading(
            [
                (VisualMath.rgba(palette.c, 0.95), 0),
                (VisualMath.rgba(palette.a, 0.95), 0.5),
                (VisualMath.rgba(palette.b, 0.9), 1),
            ],
            from: point(sunX, sunY - sunR),
            to: point(sunX, sunY + sunR)
        )

        // Sun halo, disc and the horizon cut lines. destinationOut carves
        // transparent stripes just like the Canvas2D renderer.
        context.drawLayer { layer in
            layer.fill(circlePath(cx: sunX, cy: sunY, radius: sunR * 3.2), with: haloShading)
            layer.fill(circlePath(cx: sunX, cy: sunY, radius: sunR), with: sunShading)
            layer.blendMode = .destinationOut
            for i in 0..<4 {
                let gy = sunY + sunR * 0.25 + Double(i) * sunR * 0.2 + sin(state.t * 0.6 + Double(i)) * 1.5
                let cutHeight = max(1.2, sunR * 0.045 + Double(i) * 0.5)
                layer.fill(Path(rect(sunX - sunR * 1.2, gy, sunR * 2.4, cutHeight)), with: .color(.black))
            }
        }

        // Four spectral ridges from far to near.
        let layers = 4
        let step = max(3.0, floor(w / 110.0))
        let ink = RGBColor(hex: 0x06141B)
        for layer in 0..<layers {
            let baseY = horizon + Double(layer) * h * 0.075
            let amp = h * (0.055 + Double(layer) * 0.032)
            var fillPath = Path()
            var linePath = Path()
            var first = true
            fillPath.move(to: point(0, h))
            var x = 0.0
            while x <= w + 0.0001 {
                let u = x / w
                let bandIndex = min(VisualizerEngine.bandCount - 1, Int(floor(u * Double(VisualizerEngine.bandCount - 1))))
                let mirrorIndex = min(VisualizerEngine.bandCount - 1, Int(floor((1 - u) * Double(VisualizerEngine.bandCount - 1))))
                let forward = state.bands[bandIndex]
                let mirrored = state.bands[mirrorIndex]
                let shaped = (forward * 0.7 + mirrored * 0.3) * (1 + Double(layer) * 0.1)
                let slow = 0.1 * sin(u * 8 + state.t * 0.35 + Double(layer) * 1.7)
                    + 0.05 * sin(u * 21 - state.t * 0.25 + Double(layer))
                let y = baseY - amp * (shaped * 0.85 + slow) - (state.live ? 0 : amp * 0.15)
                fillPath.addLine(to: point(x, y))
                if first {
                    linePath.move(to: point(x, y))
                    first = false
                } else {
                    linePath.addLine(to: point(x, y))
                }
                x += step
            }
            fillPath.addLine(to: point(w, h))
            fillPath.closeSubpath()

            let stops: [(Color, Double)]
            if layer == 0 {
                stops = [
                    (VisualMath.rgba(palette.c, 0.62), 0),
                    (VisualMath.rgba(palette.b, 0.3), 0.5),
                    (VisualMath.rgba(palette.b, 0.02), 1),
                ]
            } else if layer == 1 {
                stops = [
                    (VisualMath.rgba(palette.b, 0.58), 0),
                    (VisualMath.rgba(palette.b, 0.24), 0.6),
                    (VisualMath.rgba(ink, 0), 1),
                ]
            } else {
                stops = [
                    (VisualMath.rgba(VisualMath.mix(palette.b, palette.a, Double(layer) * 0.12), 0.52 - Double(layer) * 0.08), 0),
                    (VisualMath.rgba(palette.a, 0.02), 1),
                ]
            }
            context.fill(
                fillPath,
                with: linearShading(stops, from: point(0, baseY - amp), to: point(0, h))
            )
            context.stroke(
                linePath,
                with: .color(VisualMath.rgba(palette.c, layer == 0 ? 0.42 : 0.18)),
                style: StrokeStyle(lineWidth: CGFloat(layer == 0 ? 1.3 : 0.9), lineCap: .round, lineJoin: .round)
            )
        }

        // Water reflection shimmer below the horizon.
        let shimmer = VisualMath.rgba(palette.c, 0.06 + beat * 0.03)
        for i in 0..<7 {
            let y = horizon + 18 + Double(i) * (h * 0.045)
            let width = w * (0.12 + 0.05 * sin(state.t * 0.8 + Double(i) * 1.9)) * (1 + Double(i) * 0.16)
            context.fill(Path(rect(sunX - width / 2, y, width, 1.2)), with: .color(shimmer))
        }

        if mirror {
            // Reflection of the sun as a soft arc in the lower half.
            let center = point(sunX, h * 0.86)
            let radius = min(w, h) * 0.18
            let startAngle = Double.pi * 1.12
            let endAngle = Double.pi * 1.88
            var arc = Path()
            let segments = 32
            for stepIndex in 0...segments {
                let angle = startAngle + (endAngle - startAngle) * Double(stepIndex) / Double(segments)
                let pt = point(Double(center.x) + cos(angle) * radius, Double(center.y) + sin(angle) * radius)
                if stepIndex == 0 { arc.move(to: pt) } else { arc.addLine(to: pt) }
            }
            context.stroke(
                arc,
                with: .color(VisualMath.rgba(palette.a, 0.24)),
                style: StrokeStyle(lineWidth: 1.4, lineCap: .round)
            )
        }
    }
}
