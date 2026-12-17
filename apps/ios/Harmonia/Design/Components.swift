import SwiftUI
import UIKit

// MARK: - Background & brand

struct AbyssBackground: View {
    var body: some View {
        LinearGradient(
            colors: [Color.abyss, Color(hex: 0x081A23), Color.abyss],
            startPoint: .top,
            endPoint: .bottom
        )
        .ignoresSafeArea()
    }
}

struct BrandMarkView: View {
    var size: CGFloat = 40

    var body: some View {
        Canvas { context, canvasSize in
            let w = canvasSize.width
            let h = canvasSize.height
            let bounds = CGRect(origin: .zero, size: canvasSize)
            context.fill(
                Path(roundedRect: bounds, cornerRadius: w * 0.24),
                with: .linearGradient(
                    Gradient(colors: [Color(hex: 0x18414D), Color(hex: 0x081A23)]),
                    startPoint: .zero,
                    endPoint: CGPoint(x: w, y: h)
                )
            )
            let ringRect = bounds.insetBy(dx: w * 0.2, dy: h * 0.2)
            context.stroke(Path(ellipseIn: ringRect), with: .color(.lantern), lineWidth: max(1.5, w * 0.055))
            let colors: [Color] = [.tidal, .shell, .coral]
            for (index, color) in colors.enumerated() {
                var path = Path()
                let baseY = h * (0.41 + CGFloat(index) * 0.09)
                let x0 = w * 0.26
                let x1 = w * 0.74
                let steps = 18
                for step in 0...steps {
                    let t = CGFloat(step) / CGFloat(steps)
                    let x = x0 + (x1 - x0) * t
                    let phase = Double(t) * .pi * 2.0 + Double(index) * 1.3
                    let y = baseY + CGFloat(sin(phase)) * h * 0.032
                    if step == 0 {
                        path.move(to: CGPoint(x: x, y: y))
                    } else {
                        path.addLine(to: CGPoint(x: x, y: y))
                    }
                }
                context.stroke(
                    path,
                    with: .color(color),
                    style: StrokeStyle(lineWidth: max(1.4, w * 0.045), lineCap: .round, lineJoin: .round)
                )
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: size * 0.24, style: .continuous))
        .accessibilityHidden(true)
    }
}

// MARK: - Cover art

struct CoverFallback: View {
    let title: String

    var body: some View {
        GeometryReader { geo in
            let side = min(geo.size.width, geo.size.height)
            let seed = title.unicodeScalars.reduce(0) { partial, scalar in
                (partial &* 31 &+ Int(scalar.value)) & 0xFFFF
            }
            let palettes: [[Color]] = [
                [.lantern, .coral],
                [.tidal, Color(hex: 0x2E6F95)],
                [.violet, Color(hex: 0xF09AE0)],
                [.coral, Color(hex: 0xFFB56B)],
                [.lantern, .tidal]
            ]
            let colors = palettes[seed % palettes.count]
            ZStack {
                LinearGradient(colors: [Color.harbour, Color.abyss], startPoint: .topLeading, endPoint: .bottomTrailing)
                Circle()
                    .fill(colors[0].opacity(0.55))
                    .frame(width: side * 0.72, height: side * 0.72)
                    .offset(x: side * 0.16, y: side * 0.18)
                    .blur(radius: side * 0.14)
                Circle()
                    .fill(colors[1].opacity(0.35))
                    .frame(width: side * 0.52, height: side * 0.52)
                    .offset(x: -side * 0.2, y: -side * 0.2)
                    .blur(radius: side * 0.12)
                Rectangle()
                    .fill(Color.abyss.opacity(0.18))
                    .frame(width: side * 0.4, height: side * 0.02)
                    .rotationEffect(.degrees(-24))
            }
        }
    }
}

struct CoverImage: View {
    let urlString: String?
    var size: CGFloat
    var cornerRadius: CGFloat = 6
    var title: String = ""
    var artworkData: Data? = nil

    var body: some View {
        Group {
            if let artworkData, let image = UIImage(data: artworkData) {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
            } else if let urlString, !urlString.isEmpty, let url = URL(string: urlString) {
                AsyncImage(url: url, transaction: Transaction(animation: .easeOut(duration: 0.2))) { phase in
                    switch phase {
                    case .success(let image):
                        image.resizable().scaledToFill()
                    default:
                        CoverFallback(title: title)
                    }
                }
            } else {
                CoverFallback(title: title)
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .strokeBorder(Color.shell.opacity(0.08), lineWidth: 0.8)
        )
    }
}

/// Square cover art that fills the width proposed by its parent. Use inside
/// grids and horizontal shelves where the cover size is not fixed.
struct FlexibleCoverImage: View {
    let urlString: String?
    let title: String
    var cornerRadius: CGFloat = 6
    var artworkData: Data? = nil

    var body: some View {
        Color.clear
            .aspectRatio(1, contentMode: .fit)
            .overlay(
                Group {
                    if let artworkData, let image = UIImage(data: artworkData) {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFill()
                    } else if let urlString, !urlString.isEmpty, let url = URL(string: urlString) {
                        AsyncImage(url: url, transaction: Transaction(animation: .easeOut(duration: 0.2))) { phase in
                            switch phase {
                            case .success(let image):
                                image.resizable().scaledToFill()
                            default:
                                CoverFallback(title: title)
                            }
                        }
                    } else {
                        CoverFallback(title: title)
                    }
                }
            )
            .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .strokeBorder(Color.shell.opacity(0.08), lineWidth: 0.8)
            )
    }
}

// MARK: - Controls & styles

struct PrimaryButtonStyle: ButtonStyle {
    var fullWidth: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(HF.bold(15))
            .foregroundColor(.abyss)
            .padding(.horizontal, 22)
            .frame(maxWidth: fullWidth ? .infinity : nil, minHeight: 50)
            .background(
                Capsule(style: .continuous)
                    .fill(Color.lantern.opacity(configuration.isPressed ? 0.78 : 1.0))
            )
            .contentShape(Capsule())
            .opacity(configuration.isPressed ? 0.92 : 1.0)
    }
}

struct SecondaryButtonStyle: ButtonStyle {
    var fullWidth: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(HF.semibold(15))
            .foregroundColor(.shell)
            .padding(.horizontal, 20)
            .frame(maxWidth: fullWidth ? .infinity : nil, minHeight: 50)
            .background(
                Capsule(style: .continuous)
                    .fill(Color.shoal.opacity(configuration.isPressed ? 0.95 : 0.72))
            )
            .overlay(
                Capsule(style: .continuous)
                    .strokeBorder(Color.hairline, lineWidth: 0.8)
            )
            .contentShape(Capsule())
    }
}

struct PressableRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(configuration.isPressed ? Color.softFill : Color.clear)
            .contentShape(Rectangle())
    }
}

struct IconButton: View {
    let systemName: String
    let label: String
    var tint: Color = .shell
    var size: CGFloat = 44
    var active: Bool = false
    var iconSize: CGFloat? = nil
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: iconSize ?? size * 0.4, weight: .semibold))
                .foregroundColor(active ? .lantern : tint)
                .frame(width: size, height: size)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(active ? AccessibilityTraits.isSelected : AccessibilityTraits())
    }
}

struct Hairline: View {
    var body: some View {
        Rectangle()
            .fill(Color.hairline)
            .frame(height: 0.8)
    }
}

struct SectionHeader: View {
    let title: String
    var subtitle: String? = nil
    var actionTitle: String? = nil
    var action: (() -> Void)? = nil

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(HF.display(22))
                    .foregroundColor(.shell)
                if let subtitle {
                    Text(subtitle)
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                }
            }
            Spacer(minLength: 12)
            if let actionTitle, let action {
                Button(actionTitle, action: action)
                    .font(HF.semibold(13))
                    .foregroundColor(.lantern)
                    .frame(minHeight: 44)
            }
        }
    }
}

struct FilterChip: View {
    let title: String
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(HF.semibold(13))
                .foregroundColor(selected ? .abyss : .fog)
                .padding(.horizontal, 14)
                .frame(minHeight: 36)
                .background(
                    Capsule(style: .continuous)
                        .fill(selected ? Color.lantern : Color.softFill)
                )
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? AccessibilityTraits.isSelected : AccessibilityTraits())
    }
}

// MARK: - Empty & error states

struct ErrorBanner: View {
    let message: String
    var onRetry: (() -> Void)? = nil
    var onDismiss: (() -> Void)? = nil

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 14, weight: .semibold))
                .foregroundColor(.coral)
                .padding(.top, 2)
            Text(message)
                .font(HF.medium(13))
                .foregroundColor(.shell)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            if let onRetry {
                Button("Retry", action: onRetry)
                    .font(HF.bold(13))
                    .foregroundColor(.lantern)
            }
            if let onDismiss {
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundColor(.fog)
                        .frame(width: 28, height: 28)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss")
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.coral.opacity(0.10))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(Color.coral.opacity(0.28), lineWidth: 0.8)
        )
    }
}

struct EmptyStateView: View {
    let title: String
    let message: String
    var actionTitle: String? = nil
    var action: (() -> Void)? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(title)
                .font(HF.display(24))
                .foregroundColor(.shell)
            Text(message)
                .font(HF.body(14))
                .foregroundColor(.fog)
                .fixedSize(horizontal: false, vertical: true)
            if let actionTitle, let action {
                Button(actionTitle, action: action)
                    .buttonStyle(SecondaryButtonStyle())
                    .padding(.top, 6)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 18)
    }
}

struct SkeletonShelf: View {
    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 14) {
                ForEach(0..<4, id: \.self) { _ in
                    VStack(alignment: .leading, spacing: 8) {
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(Color.shoal.opacity(0.65))
                            .frame(width: 132, height: 132)
                        RoundedRectangle(cornerRadius: 3, style: .continuous)
                            .fill(Color.shoal.opacity(0.55))
                            .frame(width: 92, height: 10)
                        RoundedRectangle(cornerRadius: 3, style: .continuous)
                            .fill(Color.shoal.opacity(0.4))
                            .frame(width: 64, height: 9)
                    }
                }
            }
        }
        .accessibilityHidden(true)
    }
}

struct BadgeChip: View {
    let text: String
    var color: Color = .tidal

    var body: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 6, height: 6)
            Text(text)
                .font(HF.caption(11))
                .foregroundColor(.shell.opacity(0.92))
                .lineLimit(1)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 5)
        .background(
            Capsule(style: .continuous).fill(Color.abyss.opacity(0.55))
        )
        .overlay(
            Capsule(style: .continuous).strokeBorder(Color.hairline, lineWidth: 0.7)
        )
    }
}
