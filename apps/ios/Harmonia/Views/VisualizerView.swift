import Foundation
import SwiftUI

// MARK: - Visual state

struct VisualParticle {
    var x: Double
    var y: Double
    var vx: Double
    var vy: Double
    var life: Double
    var size: Double
    var band: Double
}

struct VisualState {
    var bands: [Double]
    var peaks: [Double]
    var waveform: [Double]
    var pulse: Double
    var time: Double
    var rms: Double
    var particles: [VisualParticle]
}

/// Retains smoothing state across `TimelineView` ticks. Reference type stored
/// in `@State`; mutated only from the SwiftUI render pass on the main thread.
final class VisualizerEngine {
    static let bandCount = 64
    static let waveCount = 128
    static let particleCount = 64

    private var bands = [Double](repeating: 0, count: VisualizerEngine.bandCount)
    private var peaks = [Double](repeating: 0, count: VisualizerEngine.bandCount)
    private var waveform = [Double](repeating: 0, count: VisualizerEngine.waveCount)
    private var particles: [VisualParticle] = []
    private var pulse: Double = 0
    private var time: Double = 0
    private var lastDate: Date?
    private var rng: UInt64 = 0x9E37_79B9_7F4A_7C15

    init() {
        for _ in 0..<VisualizerEngine.particleCount {
            particles.append(makeParticle(energy: 0.2, burst: false))
        }
    }

    func step(
        frame: SpectrumFrame?,
        date: Date,
        isPlaying: Bool,
        sensitivity: Double,
        smoothing: Double,
        reduceMotion: Bool
    ) -> VisualState {
        let now = date.timeIntervalSinceReferenceDate
        var dt = lastDate.map { now - $0.timeIntervalSinceReferenceDate } ?? (1.0 / 30.0)
        lastDate = date
        dt = min(max(dt, 0.001), 0.1)
        if reduceMotion { dt *= 0.35 }
        time += dt

        let clampedSensitivity = min(2.0, max(0.5, sensitivity.isFinite ? sensitivity : 1.0))
        let clampedSmoothing = min(0.95, max(0.0, smoothing.isFinite ? smoothing : 0.72))
        let baseFollow = 1.0 - clampedSmoothing * 0.92
        let frameScale = min(2.0, max(0.2, dt * 30.0))

        var targetBands = [Double](repeating: 0, count: VisualizerEngine.bandCount)
        var targetWave = [Double](repeating: 0, count: VisualizerEngine.waveCount)
        var targetPulse = 0.0
        var targetEnergy = 0.0

        if let frame {
            let bandTotal = min(VisualizerEngine.bandCount, frame.bands.count)
            if bandTotal > 0 {
                for i in 0..<VisualizerEngine.bandCount {
                    let sourceIndex = min(bandTotal - 1, i * bandTotal / VisualizerEngine.bandCount)
                    let value = Double(frame.bands[sourceIndex]) * clampedSensitivity
                    targetBands[i] = max(0.0, min(1.5, value))
                }
            }
            let waveTotal = min(VisualizerEngine.waveCount, frame.waveform.count)
            if waveTotal > 0 {
                for i in 0..<VisualizerEngine.waveCount {
                    let sourceIndex = min(waveTotal - 1, i * waveTotal / VisualizerEngine.waveCount)
                    let value = Double(frame.waveform[sourceIndex]) * (0.7 + 0.3 * clampedSensitivity)
                    targetWave[i] = max(-1.0, min(1.0, value))
                }
            }
            targetPulse = frame.beat ? 1.0 : 0.0
            targetEnergy = max(0.0, min(1.0, Double(frame.energy)))
        } else {
            // Ambient idle motion. Clearly not audio-reactive: low amplitude,
            // slow phase, scaled further by Reduce Motion.
            let amp = reduceMotion ? 0.22 : (isPlaying ? 0.55 : 0.34)
            for i in 0..<VisualizerEngine.bandCount {
                let u = Double(i) / Double(VisualizerEngine.bandCount - 1)
                let envelope = sin(u * .pi)
                let slow = 0.5 + 0.5 * sin(time * 0.85 + u * 6.2)
                let drift = 0.5 + 0.5 * sin(time * 0.55 - u * 9.5 + 1.4)
                targetBands[i] = envelope * (slow * 0.62 + drift * 0.38) * amp
            }
            for i in 0..<VisualizerEngine.waveCount {
                let u = Double(i) / Double(VisualizerEngine.waveCount - 1)
                targetWave[i] = sin(u * .pi * 2.0 + time * 0.9) * amp * 0.55 * sin(u * .pi)
            }
            targetEnergy = 0.12 * amp
        }

        for i in 0..<VisualizerEngine.bandCount {
            let current = bands[i]
            let target = max(0.0, min(1.0, targetBands[i]))
            let attack = max(0.22, min(0.92, baseFollow * 1.3))
            let release = max(0.03, baseFollow * 0.55)
            let rate = min(1.0, (target > current ? attack : release) * frameScale)
            let next = current + (target - current) * rate
            bands[i] = max(0.0, min(1.0, next))
            let decayed = peaks[i] - dt * (reduceMotion ? 0.14 : 0.42)
            peaks[i] = max(bands[i], max(target, decayed))
        }
        let waveRate = min(1.0, (0.45 + baseFollow * 0.35) * frameScale)
        for i in 0..<VisualizerEngine.waveCount {
            waveform[i] += (targetWave[i] - waveform[i]) * waveRate
        }
        pulse = max(targetPulse, pulse - dt * 2.6)
        pulse = max(0.0, min(1.0, pulse))

        // Drift particles: gentle rise, beat bursts, respawn at the bottom.
        let energy = targetEnergy * (frame == nil ? 0.6 : 1.0)
        let motion = reduceMotion ? 0.3 : 1.0
        for index in particles.indices {
            particles[index].life -= dt * (0.30 + energy * 0.42)
            let sway = sin(time * 0.9 + particles[index].band * 9.0) * 0.018
            particles[index].x += (particles[index].vx + sway) * dt * motion
            particles[index].y += particles[index].vy * dt * (0.65 + energy * 1.15) * motion
            let p = particles[index]
            if p.life <= 0 || p.y < -0.08 || p.x < -0.08 || p.x > 1.08 {
                particles[index] = makeParticle(energy: energy, burst: false)
            }
        }
        if pulse > 0.86 && !reduceMotion {
            for index in 0..<min(10, particles.count) {
                particles[index] = makeParticle(energy: 1.0, burst: true)
            }
        }

        let rms: Double
        if let frame {
            rms = Double(frame.rms)
        } else {
            rms = bands.reduce(0, +) / Double(VisualizerEngine.bandCount) * 0.4
        }

        return VisualState(
            bands: bands,
            peaks: peaks,
            waveform: waveform,
            pulse: pulse,
            time: time,
            rms: rms,
            particles: particles
        )
    }

    private func random() -> Double {
        rng ^= rng << 13
        rng ^= rng >> 7
        rng ^= rng << 17
        return Double(rng % 10_000) / 10_000.0
    }

    private func makeParticle(energy: Double, burst: Bool) -> VisualParticle {
        let band = random()
        let x: Double
        let y: Double
        if burst {
            x = 0.5 + (random() - 0.5) * 0.34
            y = 0.62 + random() * 0.08
        } else {
            x = random()
            y = 0.96 + random() * 0.06
        }
        let vx = (random() - 0.5) * 0.08
        let vy = -(0.035 + random() * 0.085) * (0.55 + energy)
        let life = 0.55 + random() * 0.85
        let size = 0.9 + random() * 2.1
        return VisualParticle(x: x, y: y, vx: vx, vy: vy, life: life, size: size, band: band)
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
    var isPlaying: Bool = false
    var reduceMotion: Bool = false

    @State private var engine = VisualizerEngine()

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30.0)) { timeline in
            Canvas { context, size in
                let state = engine.step(
                    frame: frame,
                    date: timeline.date,
                    isPlaying: isPlaying,
                    sensitivity: sensitivity,
                    smoothing: smoothing,
                    reduceMotion: reduceMotion
                )
                VisualizerPainter.draw(
                    mode: mode,
                    palette: palette,
                    state: state,
                    mirror: mirror,
                    context: &context,
                    size: size
                )
            }
        }
        .background(Color.abyss)
        .clipped()
        .accessibilityHidden(true)
    }
}

// MARK: - Painter

enum VisualizerPainter {
    static func draw(
        mode: VisualizerMode,
        palette: VisualizerPalette,
        state: VisualState,
        mirror: Bool,
        context: inout GraphicsContext,
        size: CGSize
    ) {
        guard size.width > 1, size.height > 1 else { return }
        let rect = CGRect(origin: .zero, size: size)
        let stops = palette.stops
        context.fill(
            Path(rect),
            with: .linearGradient(
                Gradient(colors: [Color(hex: 0x0C2530), Color(hex: 0x081B25), Color.abyss]),
                startPoint: CGPoint(x: 0, y: 0),
                endPoint: CGPoint(x: 0, y: size.height)
            )
        )
        let glowRadius = max(size.width, size.height) * 0.72
        context.fill(
            Path(rect),
            with: .radialGradient(
                Gradient(colors: [stops.a.opacity(0.10 + 0.16 * state.pulse), Color.clear]),
                center: CGPoint(x: size.width / 2, y: size.height * 0.55),
                startRadius: 0,
                endRadius: glowRadius
            )
        )
        switch mode {
        case .spectrum:
            drawSpectrum(stops: stops, state: state, mirror: mirror, context: &context, size: size)
        case .bloom:
            drawBloom(stops: stops, state: state, mirror: mirror, context: &context, size: size)
        case .ribbon:
            drawRibbon(stops: stops, state: state, mirror: mirror, context: &context, size: size)
        case .drift:
            drawDrift(stops: stops, state: state, mirror: mirror, context: &context, size: size)
        case .horizon:
            drawHorizon(stops: stops, state: state, mirror: mirror, context: &context, size: size)
        }
    }

    private static func clamp01(_ value: Double) -> Double {
        max(0.0, min(1.0, value.isFinite ? value : 0.0))
    }

    private static func barHeight(_ value: Double, maxHeight: CGFloat) -> CGFloat {
        let normalized = clamp01(value)
        return CGFloat(0.04 + pow(normalized, 1.25) * 0.96) * maxHeight
    }

    private static func rectPath(_ rect: CGRect) -> Path {
        Path(roundedRect: rect, cornerRadius: min(rect.width, rect.height) / 2)
    }

    private static func smoothPath(_ points: [CGPoint]) -> Path {
        var path = Path()
        guard let first = points.first else { return path }
        path.move(to: first)
        guard points.count > 2 else {
            for point in points.dropFirst() { path.addLine(to: point) }
            return path
        }
        for index in 1..<points.count {
            let previous = points[index - 1]
            let current = points[index]
            let midpoint = CGPoint(x: (previous.x + current.x) / 2, y: (previous.y + current.y) / 2)
            path.addQuadCurve(to: midpoint, control: previous)
        }
        if let last = points.last {
            path.addLine(to: last)
        }
        return path
    }

    // MARK: Spectrum

    private static func drawSpectrum(stops: PaletteStops, state: VisualState, mirror: Bool, context: inout GraphicsContext, size: CGSize) {
        let padding = size.width * 0.06
        let baseline = size.height * 0.84
        let maxHeight = size.height * 0.60
        var bars = Path()
        var peaks = Path()
        let count = 64

        if mirror {
            let half = 32
            let usable = size.width - padding * 2
            let step = usable / CGFloat(half)
            let gap = max(1.5, step * 0.24)
            let barW = max(1.0, step - gap)
            for i in 0..<half {
                let value = clamp01((state.bands[i * 2] + state.bands[i * 2 + 1]) * 0.5)
                let peakValue = clamp01((state.peaks[i * 2] + state.peaks[i * 2 + 1]) * 0.5)
                let height = barHeight(value, maxHeight: maxHeight)
                let peakHeight = barHeight(peakValue, maxHeight: maxHeight)
                let xLeft = padding + CGFloat(i) * step
                let xRight = size.width - padding - barW - CGFloat(i) * step
                bars.addRoundedRect(in: CGRect(x: xLeft, y: baseline - height, width: barW, height: height), cornerSize: CGSize(width: min(barW / 2, 3), height: min(barW / 2, 3)))
                bars.addRoundedRect(in: CGRect(x: xRight, y: baseline - height, width: barW, height: height), cornerSize: CGSize(width: min(barW / 2, 3), height: min(barW / 2, 3)))
                let capW = min(barW, 7)
                peaks.addRoundedRect(in: CGRect(x: xLeft, y: baseline - peakHeight - 5, width: capW, height: 2), cornerSize: CGSize(width: 1, height: 1))
                peaks.addRoundedRect(in: CGRect(x: xRight, y: baseline - peakHeight - 5, width: capW, height: 2), cornerSize: CGSize(width: 1, height: 1))
            }
        } else {
            let usable = size.width - padding * 2
            let step = usable / CGFloat(count)
            let gap = max(1.5, step * 0.24)
            let barW = max(1.0, step - gap)
            for i in 0..<count {
                let height = barHeight(state.bands[i], maxHeight: maxHeight)
                let peakHeight = barHeight(state.peaks[i], maxHeight: maxHeight)
                let x = padding + CGFloat(i) * step
                bars.addRoundedRect(in: CGRect(x: x, y: baseline - height, width: barW, height: height), cornerSize: CGSize(width: min(barW / 2, 3), height: min(barW / 2, 3)))
                peaks.addRoundedRect(in: CGRect(x: x, y: baseline - peakHeight - 5, width: min(barW, 7), height: 2), cornerSize: CGSize(width: 1, height: 1))
            }
        }

        context.fill(
            bars,
            with: .linearGradient(
                Gradient(colors: [stops.c, stops.a, stops.a.opacity(0.78)]),
                startPoint: CGPoint(x: 0, y: baseline - maxHeight),
                endPoint: CGPoint(x: 0, y: baseline)
            )
        )
        context.fill(peaks, with: .color(stops.c.opacity(0.85)))

        var baselinePath = Path()
        baselinePath.move(to: CGPoint(x: padding, y: baseline + 2))
        baselinePath.addLine(to: CGPoint(x: size.width - padding, y: baseline + 2))
        context.stroke(baselinePath, with: .color(stops.a.opacity(0.28)), lineWidth: 1)
    }

    // MARK: Bloom

    private static func drawBloom(stops: PaletteStops, state: VisualState, mirror: Bool, context: inout GraphicsContext, size: CGSize) {
        let center = CGPoint(x: size.width / 2, y: size.height * 0.52)
        let minSide = min(size.width, size.height)
        let baseRadius = minSide * 0.10
        let maxLength = minSide * 0.37
        let spokes = 64
        let inner = baseRadius * (0.78 + 0.12 * CGFloat(state.pulse))
        let colors = [stops.a, stops.b, stops.c]

        for i in 0..<spokes {
            let bandIndex: Int
            if mirror && i >= spokes / 2 {
                bandIndex = min(63, (spokes - 1 - i) * 2 % 64)
            } else {
                bandIndex = min(63, i * 64 / spokes)
            }
            let value = clamp01(state.bands[bandIndex])
            let angle = Double(i) / Double(spokes) * 2.0 * .pi + state.time * (mirror ? 0.045 : 0.09)
            let length = baseRadius + CGFloat(pow(value, 1.15)) * maxLength
            let dir = CGPoint(x: CGFloat(cos(angle)), y: CGFloat(sin(angle)))
            let start = CGPoint(x: center.x + dir.x * inner, y: center.y + dir.y * inner)
            let end = CGPoint(x: center.x + dir.x * length, y: center.y + dir.y * length)
            var line = Path()
            line.move(to: start)
            line.addLine(to: end)
            let color = colors[i % colors.count]
            context.stroke(
                line,
                with: .color(color.opacity(0.18)),
                style: StrokeStyle(lineWidth: max(5, minSide * 0.032), lineCap: .round)
            )
            context.stroke(
                line,
                with: .color(color.opacity(0.82)),
                style: StrokeStyle(lineWidth: max(1.5, minSide * 0.011), lineCap: .round)
            )
            if value > 0.5 {
                let dotRadius = max(1.5, minSide * 0.008) * CGFloat(0.7 + value)
                let dotRect = CGRect(x: end.x - dotRadius, y: end.y - dotRadius, width: dotRadius * 2, height: dotRadius * 2)
                context.fill(Path(ellipseIn: dotRect), with: .color(stops.c.opacity(0.9)))
            }
        }

        let ringRadius = inner * 0.94
        let ringRect = CGRect(x: center.x - ringRadius, y: center.y - ringRadius, width: ringRadius * 2, height: ringRadius * 2)
        context.stroke(Path(ellipseIn: ringRect), with: .color(stops.c.opacity(0.32)), lineWidth: 1.2)

        let coreRadius = inner * (0.5 + 0.14 * CGFloat(state.pulse))
        let coreRect = CGRect(x: center.x - coreRadius, y: center.y - coreRadius, width: coreRadius * 2, height: coreRadius * 2)
        context.fill(
            Path(ellipseIn: coreRect),
            with: .radialGradient(
                Gradient(colors: [stops.c.opacity(0.88), stops.a.opacity(0.5), stops.a.opacity(0.0)]),
                center: center,
                startRadius: 0,
                endRadius: coreRadius
            )
        )
    }

    // MARK: Ribbon

    private static func drawRibbon(stops: PaletteStops, state: VisualState, mirror: Bool, context: inout GraphicsContext, size: CGSize) {
        let midY = size.height * 0.52
        let amplitude = size.height * (0.24 + 0.05 * CGFloat(state.pulse))
        let count = state.waveform.count
        guard count > 1 else { return }

        var mainPoints: [CGPoint] = []
        mainPoints.reserveCapacity(count)
        var ghostPoints: [CGPoint] = []
        ghostPoints.reserveCapacity(count)

        for i in 0..<count {
            let u = CGFloat(i) / CGFloat(count - 1)
            let x = size.width * u
            let value = CGFloat(max(-1.0, min(1.0, state.waveform[i])))
            mainPoints.append(CGPoint(x: x, y: midY - value * amplitude))
            let ghost = state.waveform[(i + 24) % count]
            let ghostValue = CGFloat(max(-1.0, min(1.0, ghost * 0.55)))
            ghostPoints.append(CGPoint(x: x, y: midY - ghostValue * amplitude))
        }

        let ghostPath = smoothPath(ghostPoints)
        context.stroke(
            ghostPath,
            with: .color(stops.c.opacity(0.22)),
            style: StrokeStyle(lineWidth: 1.4, lineCap: .round, lineJoin: .round)
        )

        let mainPath = smoothPath(mainPoints)
        context.stroke(
            mainPath,
            with: .color(stops.b.opacity(0.16)),
            style: StrokeStyle(lineWidth: 14, lineCap: .round, lineJoin: .round)
        )
        context.stroke(
            mainPath,
            with: .color(stops.a.opacity(0.92)),
            style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
        )

        if mirror {
            let mirroredPoints = mainPoints.map { CGPoint(x: $0.x, y: midY + (midY - $0.y)) }
            let mirroredPath = smoothPath(mirroredPoints)
            context.stroke(
                mirroredPath,
                with: .color(stops.b.opacity(0.16)),
                style: StrokeStyle(lineWidth: 14, lineCap: .round, lineJoin: .round)
            )
            context.stroke(
                mirroredPath,
                with: .color(stops.b.opacity(0.9)),
                style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round)
            )
            var axis = Path()
            axis.move(to: CGPoint(x: size.width * 0.08, y: midY))
            axis.addLine(to: CGPoint(x: size.width * 0.92, y: midY))
            context.stroke(axis, with: .color(stops.c.opacity(0.2)), lineWidth: 1)
        }
    }

    // MARK: Drift

    private static func drawDrift(stops: PaletteStops, state: VisualState, mirror: Bool, context: inout GraphicsContext, size: CGSize) {
        let scale = min(size.width, size.height) / 300.0
        let particles = state.particles
        let count = particles.count
        guard count > 0 else { return }

        // Quiet constellation links between nearby particles.
        var links = Path()
        for i in 0..<count {
            let a = particles[i]
            for offset in [7, 13, 21] {
                let j = (i + offset) % count
                let b = particles[j]
                let dx = a.x - b.x
                let dy = a.y - b.y
                let distance = (dx * dx + dy * dy).squareRoot()
                if distance < 0.17 {
                    let p1 = CGPoint(x: CGFloat(a.x) * size.width, y: CGFloat(a.y) * size.height)
                    let p2 = CGPoint(x: CGFloat(b.x) * size.width, y: CGFloat(b.y) * size.height)
                    links.move(to: p1)
                    links.addLine(to: p2)
                    if mirror {
                        links.move(to: CGPoint(x: size.width - p1.x, y: p1.y))
                        links.addLine(to: CGPoint(x: size.width - p2.x, y: p2.y))
                    }
                }
            }
        }
        context.stroke(links, with: .color(stops.b.opacity(0.16)), lineWidth: 0.8)

        for particle in particles {
            let x = CGFloat(particle.x) * size.width
            let y = CGFloat(particle.y) * size.height
            let bandIndex = min(63, max(0, Int(particle.band * 63.0)))
            let energy = clamp01(state.bands[bandIndex])
            let life = clamp01(particle.life)
            let color: Color
            if particle.band < 0.34 {
                color = stops.a
            } else if particle.band < 0.67 {
                color = stops.b
            } else {
                color = stops.c
            }
            let radius = max(0.8, CGFloat(particle.size) * (1.0 + CGFloat(energy) * 0.9) * CGFloat(scale))
            let alpha = 0.22 + 0.68 * life

            var tail = Path()
            tail.move(to: CGPoint(x: x, y: y))
            tail.addLine(to: CGPoint(x: x - CGFloat(particle.vx) * size.width * 1.1, y: y - CGFloat(particle.vy) * size.height * 1.7))
            context.stroke(tail, with: .color(color.opacity(alpha * 0.3)), style: StrokeStyle(lineWidth: max(0.8, radius * 0.6), lineCap: .round))

            let rect = CGRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2)
            context.fill(Path(ellipseIn: rect), with: .color(color.opacity(alpha)))

            if mirror {
                let mx = size.width - x
                let mirroredRect = CGRect(x: mx - radius, y: y - radius, width: radius * 2, height: radius * 2)
                context.fill(Path(ellipseIn: mirroredRect), with: .color(color.opacity(alpha * 0.72)))
            }
        }
    }

    // MARK: Horizon

    private static func drawHorizon(stops: PaletteStops, state: VisualState, mirror: Bool, context: inout GraphicsContext, size: CGSize) {
        let center = CGPoint(x: size.width / 2, y: size.height * 0.37)
        let pulse = CGFloat(state.pulse)
        let sunRadius = min(size.width, size.height) * (0.105 + 0.012 * pulse)
        let halo = sunRadius * 2.1
        let haloRect = CGRect(x: center.x - halo, y: center.y - halo, width: halo * 2, height: halo * 2)
        context.fill(
            Path(ellipseIn: haloRect),
            with: .radialGradient(
                Gradient(colors: [stops.a.opacity(0.42), stops.b.opacity(0.16), Color.clear]),
                center: center,
                startRadius: 0,
                endRadius: halo
            )
        )
        let sunRect = CGRect(x: center.x - sunRadius, y: center.y - sunRadius, width: sunRadius * 2, height: sunRadius * 2)
        context.fill(
            Path(ellipseIn: sunRect),
            with: .linearGradient(
                Gradient(colors: [stops.c, stops.a.opacity(0.92), stops.b.opacity(0.7)]),
                startPoint: CGPoint(x: center.x, y: center.y - sunRadius),
                endPoint: CGPoint(x: center.x, y: center.y + sunRadius)
            )
        )

        let layers = 4
        let samples = 28
        for pass in 0..<(mirror ? 2 : 1) {
            let inverted = pass == 1
            for layer in 0..<layers {
                let baseY = size.height * (0.56 + CGFloat(layer) * 0.085)
                let amplitude = size.height * (0.055 + 0.028 * CGFloat(layer))
                var ridge = Path()
                var linePath = Path()
                var points: [CGPoint] = []
                for sample in 0...samples {
                    let u = Double(sample) / Double(samples)
                    let bandIndex = min(63, (sample * 64 / samples + layer * 7) % 64)
                    let energy = clamp01(state.bands[bandIndex])
                    let swell = sin(u * .pi * 2.0 + state.time * (0.55 + Double(layer) * 0.18) + Double(layer) * 1.7)
                    let shape = (energy * 0.82 + 0.12) * (0.72 + 0.28 * swell)
                    let yNormal = baseY - CGFloat(shape) * amplitude
                    let y = inverted ? size.height - yNormal : yNormal
                    points.append(CGPoint(x: size.width * CGFloat(u), y: y))
                }
                guard let first = points.first else { continue }
                ridge.move(to: CGPoint(x: 0, y: inverted ? 0 : size.height))
                ridge.addLine(to: first)
                for point in points.dropFirst() { ridge.addLine(to: point) }
                ridge.addLine(to: CGPoint(x: size.width, y: inverted ? 0 : size.height))
                ridge.closeSubpath()

                let layerColor: Color
                switch layer {
                case 0: layerColor = stops.b.opacity(0.30)
                case 1: layerColor = stops.a.opacity(0.38)
                case 2: layerColor = stops.b.opacity(0.48)
                default: layerColor = Color(hex: 0x0A1D27).opacity(0.96)
                }
                context.fill(
                    ridge,
                    with: .linearGradient(
                        Gradient(colors: [layerColor, Color.abyss.opacity(layer == layers - 1 ? 0.96 : 0.72)]),
                        startPoint: CGPoint(x: 0, y: inverted ? 0 : size.height * 0.5),
                        endPoint: CGPoint(x: 0, y: inverted ? size.height : size.height)
                    )
                )
                linePath.move(to: first)
                for point in points.dropFirst() { linePath.addLine(to: point) }
                context.stroke(
                    linePath,
                    with: .color((layer == layers - 1 ? stops.c : stops.a).opacity(layer == layers - 1 ? 0.5 : 0.25)),
                    style: StrokeStyle(lineWidth: layer == layers - 1 ? 1.4 : 0.9, lineCap: .round, lineJoin: .round)
                )
            }
        }
    }
}
