import SwiftUI

struct HomeView: View {
    @EnvironmentObject private var model: AppModel
    let openSearch: () -> Void
    let openLibrary: () -> Void

    @State private var feed: HomeFeed? = nil
    @State private var isLoading = false
    @State private var errorText: String? = nil
    @State private var path = NavigationPath()

    private var greeting: String {
        let hour = Calendar.current.component(.hour, from: Date())
        if hour >= 5 && hour < 12 { return "Good morning." }
        if hour >= 12 && hour < 18 { return "Good afternoon." }
        return "Good evening."
    }

    private var hasAnyContent: Bool {
        guard let feed else { return false }
        return !feed.recently_played.isEmpty || !feed.playlists.isEmpty || !feed.top_tracks.isEmpty || !feed.saved_albums.isEmpty || !feed.top_artists.isEmpty
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: ThemeMetrics.sectionGap) {
                    header
                    if model.spotifyProfile == nil {
                        ErrorBanner(message: "Spotify is not linked to this account yet. Sign in with Spotify on the desktop to load your library.")
                    }
                    content
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 12)
                .padding(.bottom, 28)
            }
            .refreshable {
                await load()
            }
            .navigationDestination(for: HarmoniaRoute.self) { route in
                RouteDestination(route: route)
            }
            .toolbar(.hidden, for: .navigationBar)
        }
        .task {
            if feed == nil {
                await load()
            }
        }
    }

    private var header: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 5) {
                Text(greeting)
                    .font(HF.displayHeavy(34))
                    .foregroundColor(.shell)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                Text("Pick up where you left off.")
                    .font(HF.body(14))
                    .foregroundColor(.fog)
            }
            Spacer(minLength: 8)
            HStack(spacing: 8) {
                BadgeChip(
                    text: model.wsConnected ? "Synced" : "Offline",
                    color: model.wsConnected ? .tidal : .lantern
                )
                HeaderIconButton(systemName: "slider.horizontal.3", label: "Settings") {
                    path.append(HarmoniaRoute.settings)
                }
            }
            .padding(.top, 4)
        }
    }

    @ViewBuilder
    private var content: some View {
        if isLoading && feed == nil {
            VStack(alignment: .leading, spacing: 24) {
                SkeletonShelf()
                SkeletonShelf()
            }
        } else if let errorText, feed == nil {
            VStack(alignment: .leading, spacing: 16) {
                ErrorBanner(message: errorText, onRetry: {
                    Task { await load() }
                })
                EmptyStateView(
                    title: "The home feed did not load.",
                    message: "Check that the Harmonia backend is running and your Spotify account is linked, then try again.",
                    actionTitle: "Try again",
                    action: { Task { await load() } }
                )
            }
        } else if let feed {
            if !hasAnyContent {
                EmptyStateView(
                    title: "Nothing here yet.",
                    message: "Save music to your Spotify library, or find something in Search. Your playlists and recent tracks will appear here.",
                    actionTitle: "Search Spotify",
                    action: openSearch
                )
                Button("Open library", action: openLibrary)
                    .buttonStyle(SecondaryButtonStyle())
            } else {
                if !feed.recently_played.isEmpty {
                    recentSection(Array(feed.recently_played.prefix(10)))
                }
                if !feed.playlists.isEmpty {
                    playlistsSection(Array(feed.playlists.prefix(12)))
                }
                if !feed.top_tracks.isEmpty {
                    topTracksSection(Array(feed.top_tracks.prefix(5)))
                }
                if !feed.saved_albums.isEmpty {
                    albumsSection(Array(feed.saved_albums.prefix(12)))
                }
                if !feed.top_artists.isEmpty {
                    artistsSection(Array(feed.top_artists.prefix(10)))
                }
                UnavailableNote(items: feed.unavailable)
            }
        }
    }

    private func recentSection(_ tracks: [Track]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "On deck", subtitle: "Pick up where you left off.")
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(tracks) { track in
                        TrackSleeveCard(track: track) {
                            model.play(track: track)
                        }
                        .frame(width: 142)
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.vertical, 2)
            }
            .padding(.horizontal, -ThemeMetrics.screenPadding)
        }
    }

    private func playlistsSection(_ playlists: [PlaylistSummary]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Your playlists")
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(playlists) { playlist in
                        ShelfCard(
                            title: playlist.name,
                            subtitle: "\(playlist.track_count) tracks",
                            coverURL: playlist.cover_url,
                            onTap: { path.append(HarmoniaRoute.playlist(playlist.id)) },
                            onPlay: { model.playContext(uri: playlist.uri) }
                        )
                        .frame(width: 142)
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.vertical, 2)
            }
            .padding(.horizontal, -ThemeMetrics.screenPadding)
        }
    }

    private func topTracksSection(_ tracks: [Track]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeader(title: "Top tracks")
            VStack(spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                    TrackRow(
                        track: track,
                        index: index + 1,
                        isCurrent: model.currentTrack?.uri == track.uri,
                        onTap: { model.play(track: track) }
                    )
                    if index < tracks.count - 1 {
                        Hairline()
                    }
                }
            }
        }
    }

    private func albumsSection(_ albums: [AlbumSummary]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Saved albums")
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 14) {
                    ForEach(albums) { album in
                        ShelfCard(
                            title: album.name,
                            subtitle: album.artistLine,
                            coverURL: album.cover_url,
                            onTap: { path.append(HarmoniaRoute.album(album.id)) },
                            onPlay: { model.playContext(uri: album.uri) }
                        )
                        .frame(width: 142)
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.vertical, 2)
            }
            .padding(.horizontal, -ThemeMetrics.screenPadding)
        }
    }

    private func artistsSection(_ artists: [Artist]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionHeader(title: "Artists you follow")
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 16) {
                    ForEach(artists) { artist in
                        ShelfCard(
                            title: artist.name,
                            subtitle: artist.genres.first ?? "Artist",
                            coverURL: artist.image_url,
                            circular: true,
                            onTap: { path.append(HarmoniaRoute.artist(artist.id)) }
                        )
                        .frame(width: 124)
                    }
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.vertical, 2)
            }
            .padding(.horizontal, -ThemeMetrics.screenPadding)
        }
    }

    private func load() async {
        if feed == nil {
            isLoading = true
        }
        errorText = nil
        do {
            let result = try await model.fetchHome()
            if Task.isCancelled { return }
            feed = result
        } catch {
            if !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        isLoading = false
    }
}

/// Resolves a `HarmoniaRoute` to its destination view.
struct RouteDestination: View {
    let route: HarmoniaRoute

    var body: some View {
        switch route {
        case .playlist(let id):
            PlaylistDetailView(playlistId: id)
        case .album(let id):
            AlbumDetailView(albumId: id)
        case .artist(let id):
            ArtistDetailView(artistId: id)
        case .liked:
            LikedSongsView()
        case .localFiles:
            LocalLibraryView()
        case .serverLibrary:
            ServerLibraryView()
        case .settings:
            SettingsView()
        }
    }
}
