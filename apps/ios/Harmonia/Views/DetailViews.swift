import SwiftUI

// MARK: - Shared detail chrome

private struct DetailBackground<Content: View>: View {
    let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        ZStack {
            AbyssBackground()
            content
        }
        .toolbarBackground(Color.abyss, for: .navigationBar)
        .toolbarBackground(.visible, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct DetailActionButtons: View {
    let playTitle: String
    let onPlay: () -> Void
    let onShuffle: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Button(action: onPlay) {
                Label(playTitle, systemImage: "play.fill")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(PrimaryButtonStyle(fullWidth: true))

            Button(action: onShuffle) {
                Label("Shuffle", systemImage: "shuffle")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
        }
    }
}

// MARK: - Playlist

struct PlaylistDetailView: View {
    @EnvironmentObject private var model: AppModel
    let playlistId: String

    @State private var detail: PlaylistDetail? = nil
    @State private var tracks: [Track] = []
    @State private var nextOffset: UInt32? = nil
    @State private var itemsAvailable = true
    @State private var isLoading = true
    @State private var isLoadingMore = false
    @State private var errorText: String? = nil
    @State private var actionError: String? = nil
    @State private var busy = false

    var body: some View {
        DetailBackground {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    if isLoading && detail == nil {
                        LoadingBlock(label: "Loading playlist…")
                    } else if let errorText, detail == nil {
                        ErrorBanner(message: errorText, onRetry: {
                            Task { await load(reset: true) }
                        })
                        Button("Try again") { Task { await load(reset: true) } }
                            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                    } else if let detail {
                        header(detail.playlist)
                        if let actionError {
                            ErrorBanner(message: actionError, onDismiss: { self.actionError = nil })
                        }
                        if !itemsAvailable {
                            unavailableItemsNote(detail.playlist)
                        } else if tracks.isEmpty {
                            EmptyStateView(
                                title: "This playlist is empty.",
                                message: "Add tracks from Search or from another playlist's menu."
                            )
                        } else {
                            trackList(detail.playlist)
                            if nextOffset != nil {
                                Button {
                                    Task { await load(reset: false) }
                                } label: {
                                    HStack(spacing: 8) {
                                        if isLoadingMore {
                                            ProgressView()
                                                .progressViewStyle(CircularProgressViewStyle(tint: .shell))
                                                .scaleEffect(0.85)
                                        }
                                        Text(isLoadingMore ? "Loading…" : "Load more tracks")
                                    }
                                    .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                                .disabled(isLoadingMore)
                            }
                        }
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 32)
            }
            .refreshable {
                await load(reset: true)
            }
        }
        .task {
            if detail == nil {
                await load(reset: true)
            }
        }
    }

    private func header(_ playlist: PlaylistSummary) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            CoverImage(urlString: playlist.cover_url, size: 178, cornerRadius: 8, title: playlist.name)
            VStack(alignment: .leading, spacing: 5) {
                Text(playlist.name)
                    .font(HF.display(28))
                    .foregroundColor(.shell)
                    .fixedSize(horizontal: false, vertical: true)
                Text("By \(playlist.owner_name)")
                    .font(HF.medium(14))
                    .foregroundColor(.fog)
                HStack(spacing: 8) {
                    Text("\(playlist.track_count) tracks")
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                    Text(playlist.is_public ? "Public" : "Private")
                        .font(HF.caption(11))
                        .foregroundColor(.fog)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(Color.softFill))
                }
                if let description = playlist.description, !description.isEmpty {
                    Text(description)
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                        .lineSpacing(2.5)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                }
            }
            DetailActionButtons(
                playTitle: "Play",
                onPlay: { model.playContext(uri: playlist.uri) },
                onShuffle: { model.playContext(uri: playlist.uri, shuffle: true) }
            )
            Hairline()
        }
    }

    private func unavailableItemsNote(_ playlist: PlaylistSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Track list unavailable")
                .font(HF.semibold(15))
                .foregroundColor(.shell)
            Text("Spotify only shares the items of playlists you own or collaborate on. You can still play or shuffle this playlist on your active player.")
                .font(HF.body(13))
                .foregroundColor(.fog)
                .lineSpacing(2.5)
                .fixedSize(horizontal: false, vertical: true)
            Button {
                model.playContext(uri: playlist.uri)
            } label: {
                Label("Play playlist", systemImage: "play.fill")
            }
            .buttonStyle(SecondaryButtonStyle())
            .padding(.top, 4)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color.shoal.opacity(0.45))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.8)
        )
    }

    private func trackList(_ playlist: PlaylistSummary) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                TrackRow(
                    track: track,
                    index: index + 1,
                    showAlbum: true,
                    isCurrent: model.currentTrack?.uri == track.uri,
                    onTap: { model.play(track: track) },
                    onRemove: playlist.owned ? { removeTrack(track) } : nil,
                    removeTitle: "Remove from playlist",
                    onMoveUp: (playlist.owned && index > 0) ? { reorderTrack(from: index, insertBefore: index - 1) } : nil,
                    onMoveDown: (playlist.owned && index < tracks.count - 1) ? { reorderTrack(from: index, insertBefore: index + 2) } : nil
                )
                if index < tracks.count - 1 {
                    Hairline()
                }
            }
        }
    }

    private func removeTrack(_ track: Track) {
        guard !busy else { return }
        busy = true
        actionError = nil
        Task {
            do {
                _ = try await model.api.removePlaylistItems(playlistId: playlistId, uris: [track.uri], snapshotId: nil)
                await load(reset: true)
            } catch {
                actionError = error.localizedDescription
            }
            busy = false
        }
    }

    private func reorderTrack(from index: Int, insertBefore: Int) {
        guard !busy else { return }
        busy = true
        actionError = nil
        Task {
            do {
                _ = try await model.api.reorderPlaylistItems(
                    playlistId: playlistId,
                    rangeStart: index,
                    insertBefore: insertBefore,
                    rangeLength: 1,
                    snapshotId: nil
                )
                await load(reset: true)
            } catch {
                actionError = error.localizedDescription
            }
            busy = false
        }
    }

    private func load(reset: Bool) async {
        if reset {
            if detail == nil { isLoading = true }
            errorText = nil
        } else {
            isLoadingMore = true
        }
        do {
            let offset = reset ? 0 : Int(nextOffset ?? 0)
            let fetched = try await model.fetchPlaylist(id: playlistId, offset: offset)
            if Task.isCancelled { return }
            if reset {
                detail = fetched
                tracks = fetched.tracks
            } else {
                tracks.append(contentsOf: fetched.tracks)
            }
            itemsAvailable = fetched.items_available
            nextOffset = fetched.next_offset
        } catch {
            if !Task.isCancelled {
                if reset && detail == nil {
                    errorText = error.localizedDescription
                } else {
                    actionError = error.localizedDescription
                }
            }
        }
        isLoading = false
        isLoadingMore = false
    }
}

// MARK: - Album

struct AlbumDetailView: View {
    @EnvironmentObject private var model: AppModel
    let albumId: String

    @State private var detail: AlbumDetail? = nil
    @State private var isLoading = true
    @State private var errorText: String? = nil
    @State private var actionError: String? = nil
    @State private var isSaved = false
    @State private var isSaving = false

    var body: some View {
        DetailBackground {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    if isLoading && detail == nil {
                        LoadingBlock(label: "Loading album…")
                    } else if let errorText, detail == nil {
                        ErrorBanner(message: errorText, onRetry: {
                            Task { await load() }
                        })
                        Button("Try again") { Task { await load() } }
                            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                    } else if let detail {
                        albumHeader(detail.album)
                        if let actionError {
                            ErrorBanner(message: actionError, onDismiss: { self.actionError = nil })
                        }
                        VStack(spacing: 0) {
                            ForEach(Array(detail.tracks.enumerated()), id: \.offset) { index, track in
                                TrackRow(
                                    track: track,
                                    index: index + 1,
                                    isCurrent: model.currentTrack?.uri == track.uri,
                                    onTap: { model.play(track: track) }
                                )
                                if index < detail.tracks.count - 1 {
                                    Hairline()
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 32)
            }
            .refreshable {
                await load()
            }
        }
        .task {
            if detail == nil {
                await load()
            }
        }
    }

    private func albumHeader(_ album: AlbumSummary) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            CoverImage(urlString: album.cover_url, size: 188, cornerRadius: 8, title: album.name)
            VStack(alignment: .leading, spacing: 4) {
                Text(album.name)
                    .font(HF.display(28))
                    .foregroundColor(.shell)
                    .fixedSize(horizontal: false, vertical: true)
                Text(album.artistLine)
                    .font(HF.medium(15))
                    .foregroundColor(.shell.opacity(0.85))
                HStack(spacing: 10) {
                    if !album.year.isEmpty {
                        Text(album.year)
                    }
                    Text("\(album.total_tracks) tracks")
                }
                .font(HF.body(13))
                .foregroundColor(.fog)
            }
            HStack(spacing: 10) {
                Button {
                    model.playContext(uri: album.uri)
                } label: {
                    Label("Play", systemImage: "play.fill")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryButtonStyle(fullWidth: true))

                Button {
                    toggleSaved(album)
                } label: {
                    Label(isSaved ? "Saved" : "Save", systemImage: isSaved ? "heart.fill" : "heart")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                .disabled(isSaving)

                Button {
                    model.playContext(uri: album.uri, shuffle: true)
                } label: {
                    Image(systemName: "shuffle")
                        .frame(width: 22)
                }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityLabel("Shuffle album")
            }
            Hairline()
        }
    }

    private func toggleSaved(_ album: AlbumSummary) {
        guard !isSaving else { return }
        isSaving = true
        actionError = nil
        let target = !isSaved
        isSaved = target
        Task {
            do {
                try await model.api.setSaved(uri: album.uri, saved: target)
            } catch {
                isSaved = !target
                actionError = error.localizedDescription
            }
            isSaving = false
        }
    }

    private func load() async {
        if detail == nil { isLoading = true }
        errorText = nil
        do {
            let fetched = try await model.fetchAlbum(id: albumId)
            if Task.isCancelled { return }
            detail = fetched
            if let saved = try? await model.api.libraryContains(uris: [fetched.album.uri]) {
                isSaved = saved.saved.first ?? false
            }
        } catch {
            if !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        isLoading = false
    }
}

// MARK: - Artist

struct ArtistDetailView: View {
    @EnvironmentObject private var model: AppModel
    let artistId: String

    @State private var detail: ArtistDetail? = nil
    @State private var isLoading = true
    @State private var errorText: String? = nil

    var body: some View {
        DetailBackground {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 20) {
                    if isLoading && detail == nil {
                        LoadingBlock(label: "Loading artist…")
                    } else if let errorText, detail == nil {
                        ErrorBanner(message: errorText, onRetry: {
                            Task { await load() }
                        })
                        Button("Try again") { Task { await load() } }
                            .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                    } else if let detail {
                        artistHeader(detail.artist)
                        DetailActionButtons(
                            playTitle: "Play",
                            onPlay: { model.playContext(uri: detail.artist.uri) },
                            onShuffle: { model.playContext(uri: detail.artist.uri, shuffle: true) }
                        )
                        VStack(alignment: .leading, spacing: 12) {
                            SectionHeader(title: "Albums")
                            if detail.albums.isEmpty {
                                Text("Spotify did not list any albums for this artist.")
                                    .font(HF.body(13))
                                    .foregroundColor(.fog)
                            } else {
                                VStack(spacing: 0) {
                                    ForEach(Array(detail.albums.enumerated()), id: \.element.id) { index, album in
                                        NavigationLink(value: HarmoniaRoute.album(album.id)) {
                                            albumRow(album)
                                        }
                                        .buttonStyle(PressableRowStyle())
                                        if index < detail.albums.count - 1 {
                                            Hairline()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 32)
            }
            .refreshable {
                await load()
            }
        }
        .task {
            if detail == nil {
                await load()
            }
        }
    }

    private func artistHeader(_ artist: Artist) -> some View {
        ZStack(alignment: .bottomLeading) {
            Group {
                if let urlString = artist.image_url, let url = URL(string: urlString) {
                    AsyncImage(url: url) { phase in
                        switch phase {
                        case .success(let image):
                            image.resizable().scaledToFill()
                        default:
                            artistPlaceholder
                        }
                    }
                } else {
                    artistPlaceholder
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 220)
            .clipped()
            LinearGradient(
                colors: [Color.clear, Color.abyss.opacity(0.25), Color.abyss.opacity(0.96)],
                startPoint: .top,
                endPoint: .bottom
            )
            .frame(height: 220)
            VStack(alignment: .leading, spacing: 4) {
                Text(artist.name)
                    .font(HF.displayHeavy(32))
                    .foregroundColor(.shell)
                    .fixedSize(horizontal: false, vertical: true)
                if !artist.genres.isEmpty {
                    Text(artist.genres.joined(separator: ", "))
                        .font(HF.body(13))
                        .foregroundColor(.fog)
                        .lineLimit(2)
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 14)
        }
        .frame(height: 220)
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(Color.hairline, lineWidth: 0.8)
        )
    }

    private var artistPlaceholder: some View {
        ZStack {
            LinearGradient(colors: [Color.shoal, Color.harbour, Color.abyss], startPoint: .topLeading, endPoint: .bottomTrailing)
            Image(systemName: "music.mic")
                .font(.system(size: 44, weight: .light))
                .foregroundColor(.fog.opacity(0.4))
        }
    }

    private func albumRow(_ album: AlbumSummary) -> some View {
        HStack(spacing: 12) {
            CoverImage(urlString: album.cover_url, size: 56, cornerRadius: 6, title: album.name)
            VStack(alignment: .leading, spacing: 3) {
                Text(album.name)
                    .font(HF.semibold(15))
                    .foregroundColor(.shell)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                HStack(spacing: 8) {
                    if !album.year.isEmpty {
                        Text(album.year)
                    }
                    Text("\(album.total_tracks) tracks")
                }
                .font(HF.body(12))
                .foregroundColor(.fog)
            }
            Spacer(minLength: 0)
            Image(systemName: "chevron.right")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(.fog)
        }
        .frame(minHeight: 64)
        .contentShape(Rectangle())
        .accessibilityLabel("\(album.name), \(album.artistLine)")
    }

    private func load() async {
        if detail == nil { isLoading = true }
        errorText = nil
        do {
            let fetched = try await model.fetchArtist(id: artistId)
            if Task.isCancelled { return }
            detail = fetched
        } catch {
            if !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        isLoading = false
    }
}

// MARK: - Liked songs

struct LikedSongsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var tracks: [Track] = []
    @State private var isLoading = true
    @State private var errorText: String? = nil
    @State private var didLoad = false

    private var visibleTracks: [Track] {
        tracks.filter { model.likedURIs.contains($0.uri) }
    }

    var body: some View {
        DetailBackground {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    header
                    if isLoading && !didLoad {
                        LoadingBlock(label: "Loading liked songs…")
                    } else if let errorText {
                        ErrorBanner(message: errorText, onRetry: {
                            Task { await load() }
                        })
                    } else if visibleTracks.isEmpty {
                        EmptyStateView(
                            title: "No liked songs yet.",
                            message: "Tap the heart beside a track and it will appear here."
                        )
                    } else {
                        VStack(spacing: 0) {
                            ForEach(Array(visibleTracks.enumerated()), id: \.offset) { index, track in
                                TrackRow(
                                    track: track,
                                    index: index + 1,
                                    showAlbum: true,
                                    isCurrent: model.currentTrack?.uri == track.uri,
                                    onTap: { model.play(track: track) }
                                )
                                if index < visibleTracks.count - 1 {
                                    Hairline()
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 8)
                .padding(.bottom, 32)
            }
            .refreshable {
                await load()
            }
        }
        .task {
            if !didLoad {
                await load()
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 14) {
            ZStack(alignment: .bottomLeading) {
                LinearGradient(
                    colors: [Color(hex: 0x7A2E3B), Color(hex: 0x2A1D35), Color.harbour],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                Circle()
                    .fill(Color.coral.opacity(0.45))
                    .frame(width: 170, height: 170)
                    .blur(radius: 40)
                    .offset(x: 170, y: -60)
                Image(systemName: "heart.fill")
                    .font(.system(size: 56, weight: .bold))
                    .foregroundColor(.shell.opacity(0.94))
                    .padding(20)
            }
            .frame(maxWidth: .infinity)
            .frame(height: 158)
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .strokeBorder(Color.hairline, lineWidth: 0.8)
            )

            VStack(alignment: .leading, spacing: 4) {
                Text("Liked songs")
                    .font(HF.display(28))
                    .foregroundColor(.shell)
                Text("\(visibleTracks.count) tracks saved to your library")
                    .font(HF.body(13))
                    .foregroundColor(.fog)
            }

            HStack(spacing: 10) {
                Button {
                    model.playTracks(visibleTracks)
                } label: {
                    Label("Play all", systemImage: "play.fill")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryButtonStyle(fullWidth: true))
                .disabled(visibleTracks.isEmpty)

                Button {
                    model.playTracks(visibleTracks, shuffle: true)
                } label: {
                    Label("Shuffle", systemImage: "shuffle")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(SecondaryButtonStyle(fullWidth: true))
                .disabled(visibleTracks.isEmpty)
            }
            Hairline()
        }
    }

    private func load() async {
        if !didLoad { isLoading = true }
        errorText = nil
        do {
            let library = try await model.fetchLibrary()
            if Task.isCancelled { return }
            tracks = library.liked_tracks
            didLoad = true
        } catch {
            if !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        isLoading = false
    }
}
