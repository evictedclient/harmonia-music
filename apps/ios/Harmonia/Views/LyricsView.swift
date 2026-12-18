import Foundation
import SwiftUI

struct LyricsCardView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    let track: Track?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            header
            content
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color.shoal.opacity(0.38))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.8)
        )
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 8) {
            Image(systemName: "quote.bubble")
                .font(.system(size: 13, weight: .semibold))
                .foregroundColor(.lantern)
            Text("Lyrics")
                .font(HF.semibold(14))
                .foregroundColor(.shell)
            if let label = modeLabel {
                Text(label)
                    .font(HF.caption(10))
                    .foregroundColor(.tidal)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Capsule(style: .continuous).fill(Color.tidal.opacity(0.12)))
            }
            Text("LRCLIB")
                .font(HF.caption(9.5))
                .foregroundColor(.fog.opacity(0.75))
                .lineLimit(1)
            Spacer(minLength: 4)
            Button {
                model.closeLyrics()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(.fog)
                    .frame(width: 30, height: 30)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Hide lyrics")
        }
    }

    private var modeLabel: String? {
        guard !model.lyrics.isLoading, let result = model.lyrics.result else { return nil }
        switch result.status {
        case .synced:
            return result.syncedLines.isEmpty ? nil : "Synced"
        case .plain:
            return "Plain text"
        case .instrumental, .notFound:
            return nil
        }
    }

    @ViewBuilder
    private var content: some View {
        if let track {
            if model.lyrics.isLoading {
                loadingView(track: track)
            } else if let error = model.lyrics.errorMessage {
                stateView(
                    icon: "exclamationmark.triangle",
                    title: "Lyrics are not available right now.",
                    message: error,
                    showRetry: true
                )
            } else if let result = model.lyrics.result {
                switch result.status {
                case .synced:
                    if result.syncedLines.isEmpty {
                        notFoundView
                    } else {
                        SyncedLyricsList(
                            lines: result.syncedLines,
                            reduceMotion: model.settings.appearance.reduce_motion || systemReduceMotion,
                            onSeek: { timeMs in model.seek(toMs: Double(timeMs)) }
                        )
                    }
                case .plain:
                    if let plain = result.plainLyrics?.trimmingCharacters(in: .whitespacesAndNewlines), !plain.isEmpty {
                        PlainLyricsList(text: plain)
                    } else {
                        notFoundView
                    }
                case .instrumental:
                    stateView(
                        icon: "opticaldisc",
                        title: "This track is instrumental.",
                        message: "There are no words to show for this song.",
                        showRetry: false
                    )
                case .notFound:
                    notFoundView
                }
            } else {
                Color.clear.frame(height: 1)
            }
        } else {
            stateView(
                icon: "quote.bubble",
                title: "Nothing is playing yet.",
                message: "Play a song and its lyrics will appear here.",
                showRetry: false
            )
        }
    }

    private var notFoundView: some View {
        stateView(
            icon: "quote.bubble",
            title: "No lyrics found for this song.",
            message: "LRCLIB may not have this track yet. Try again later.",
            showRetry: true
        )
    }

    private func loadingView(track: Track) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(0..<4, id: \.self) { index in
                    RoundedRectangle(cornerRadius: 5, style: .continuous)
                        .fill(Color.softFill)
                        .frame(maxWidth: .infinity)
                        .frame(height: 14)
                        .padding(.trailing, index == 3 ? 150 : (index == 2 ? 64 : 0))
                }
            }
            HStack(spacing: 8) {
                ProgressView()
                    .progressViewStyle(CircularProgressViewStyle(tint: .lantern))
                    .scaleEffect(0.8)
                Text("Finding lyrics for “\(track.title)”…")
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func stateView(icon: String, title: String, message: String, showRetry: Bool) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: icon)
                .font(.system(size: 18, weight: .semibold))
                .foregroundColor(.lantern.opacity(0.8))
                .frame(width: 24)
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(HF.semibold(14))
                    .foregroundColor(.shell)
                Text(message)
                    .font(HF.body(12))
                    .foregroundColor(.fog)
                    .lineSpacing(2)
                    .fixedSize(horizontal: false, vertical: true)
                if showRetry {
                    Button {
                        model.retryLyrics()
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "arrow.clockwise")
                                .font(.system(size: 11, weight: .semibold))
                            Text("Try again")
                                .font(HF.semibold(12))
                        }
                        .foregroundColor(.shell)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 36)
                        .background(Capsule(style: .continuous).fill(Color.softFill))
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(Color.hairline, lineWidth: 0.8)
                        )
                    }
                    .buttonStyle(.plain)
                    .padding(.top, 4)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct SyncedLyricsList: View {
    @EnvironmentObject private var model: AppModel
    let lines: [LyricsLine]
    let reduceMotion: Bool
    let onSeek: (Int) -> Void

    var body: some View {
        TimelineView(.periodic(from: Date(), by: 0.25)) { _ in
            SyncedLyricsScroller(
                lines: lines,
                activeIndex: activeLyricIndex(lines: lines, positionMs: model.currentPositionMs()),
                reduceMotion: reduceMotion,
                onSeek: onSeek
            )
        }
    }
}

private struct SyncedLyricsScroller: View {
    let lines: [LyricsLine]
    let activeIndex: Int
    let reduceMotion: Bool
    let onSeek: (Int) -> Void

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: true) {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(0..<lines.count, id: \.self) { index in
                        lineButton(index: index)
                            .id(index)
                    }
                }
                .padding(.vertical, 4)
            }
            .frame(height: 220)
            .onAppear {
                guard activeIndex >= 0 else { return }
                let target = activeIndex
                DispatchQueue.main.async {
                    proxy.scrollTo(target, anchor: .center)
                }
            }
            .onChange(of: activeIndex) { _, newValue in
                guard newValue >= 0 else { return }
                if reduceMotion {
                    proxy.scrollTo(newValue, anchor: .center)
                } else {
                    withAnimation(.easeInOut(duration: 0.25)) {
                        proxy.scrollTo(newValue, anchor: .center)
                    }
                }
            }
        }
    }

    private func lineButton(index: Int) -> some View {
        let isActive = index == activeIndex
        return Button {
            onSeek(lines[index].timeMs)
        } label: {
            Text(lines[index].text)
                .font(isActive ? HF.display(15) : HF.medium(14))
                .foregroundColor(isActive ? Color.lantern : (index < activeIndex ? Color.fog : Color.shell.opacity(0.86)))
                .opacity(isActive ? 1.0 : (index < activeIndex ? 0.48 : 0.8))
                .frame(maxWidth: .infinity, alignment: .leading)
                .multilineTextAlignment(.leading)
                .padding(.vertical, 7)
                .padding(.horizontal, 8)
                .background(
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(isActive ? Color.softFill : Color.clear)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(lines[index].text)
        .accessibilityHint("Seeks to this line")
    }
}

private struct PlainLyricsList: View {
    let text: String

    private var lines: [String] {
        text.components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }

    var body: some View {
        ScrollView(.vertical, showsIndicators: true) {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(0..<lines.count, id: \.self) { index in
                    Text(lines[index])
                        .font(HF.body(13.5))
                        .foregroundColor(.shell.opacity(0.9))
                        .lineSpacing(4)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 4)
        }
        .frame(height: 220)
    }
}
