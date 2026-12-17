import SwiftUI

enum SearchFilter: String, CaseIterable, Identifiable {
    case all, songs, albums, artists, playlists

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return "All"
        case .songs: return "Songs"
        case .albums: return "Albums"
        case .artists: return "Artists"
        case .playlists: return "Playlists"
        }
    }
}

struct SearchView: View {
    @EnvironmentObject private var model: AppModel
    @State private var query = ""
    @State private var results: SearchResults? = nil
    @State private var isLoading = false
    @State private var isLoadingMore = false
    @State private var errorText: String? = nil
    @State private var filter: SearchFilter = .all
    @State private var generation = 0
    @State private var path = NavigationPath()
    @FocusState private var searchFocused: Bool

    private var trimmedQuery: String {
        query.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        NavigationStack(path: $path) {
            ScrollView(showsIndicators: false) {
                VStack(alignment: .leading, spacing: 18) {
                    header
                    searchField
                    if results != nil || isLoading {
                        filterRow
                    }
                    content
                }
                .padding(.horizontal, ThemeMetrics.screenPadding)
                .padding(.top, 12)
                .padding(.bottom, 28)
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationDestination(for: HarmoniaRoute.self) { route in
                RouteDestination(route: route)
            }
            .toolbar(.hidden, for: .navigationBar)
        }
        .task(id: query) {
            let text = trimmedQuery
            guard !text.isEmpty else {
                results = nil
                errorText = nil
                isLoading = false
                return
            }
            do {
                try await Task.sleep(nanoseconds: 320_000_000)
            } catch {
                return
            }
            guard !Task.isCancelled else { return }
            await runSearch(text, offset: 0, append: false)
        }
    }

    private var header: some View {
        HStack(alignment: .center, spacing: 12) {
            Text("Search")
                .font(HF.displayHeavy(34))
                .foregroundColor(.shell)
            Spacer()
            BadgeChip(
                text: model.wsConnected ? "Synced" : "Offline",
                color: model.wsConnected ? .tidal : .lantern
            )
        }
    }

    private var searchField: some View {
        HStack(spacing: 9) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 15, weight: .semibold))
                .foregroundColor(.fog)
            TextField("Songs, albums, artists, playlists", text: $query)
                .focused($searchFocused)
                .submitLabel(.search)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)
                .font(HF.body(15))
                .foregroundColor(.shell)
            if !query.isEmpty {
                Button {
                    query = ""
                    searchFocused = true
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundColor(.fog)
                        .frame(width: 30, height: 40)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 50)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Color.shoal.opacity(0.62))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(searchFocused ? Color.lantern.opacity(0.55) : Color.hairline, lineWidth: 1)
        )
    }

    private var filterRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(SearchFilter.allCases) { item in
                    FilterChip(title: item.title, selected: filter == item) {
                        filter = item
                    }
                }
            }
            .padding(.vertical, 1)
        }
    }

    @ViewBuilder
    private var content: some View {
        if trimmedQuery.isEmpty {
            EmptyStateView(
                title: "Search your Spotify library.",
                message: "Find songs, albums, artists and playlists from the full catalogue. Type a name to begin."
            )
        } else if isLoading && results == nil {
            LoadingBlock(label: "Searching Spotify…")
        } else if let errorText, results == nil {
            ErrorBanner(message: errorText, onRetry: {
                let text = trimmedQuery
                Task { await runSearch(text, offset: 0, append: false) }
            })
        } else if let results {
            if isEmpty(results) {
                EmptyStateView(
                    title: "No matches for “\(trimmedQuery)”.",
                    message: "Try a shorter name, check the spelling, or search for an artist instead."
                )
            } else {
                resultsSections(results)
                if results.next_offset != nil {
                    loadMoreButton
                }
                UnavailableNote(items: results.unavailable)
            }
        }
    }

    private func isEmpty(_ results: SearchResults) -> Bool {
        results.tracks.isEmpty && results.albums.isEmpty && results.artists.isEmpty && results.playlists.isEmpty
    }

    @ViewBuilder
    private func resultsSections(_ results: SearchResults) -> some View {
        VStack(alignment: .leading, spacing: ThemeMetrics.sectionGap) {
            if (filter == .all || filter == .songs) && !results.tracks.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    if filter == .all {
                        SectionHeader(title: "Songs", actionTitle: "See all") { filter = .songs }
                    } else {
                        SectionHeader(title: "Songs")
                    }
                    VStack(spacing: 0) {
                        ForEach(Array(results.tracks.enumerated()), id: \.offset) { index, track in
                            TrackRow(
                                track: track,
                                isCurrent: model.currentTrack?.uri == track.uri,
                                onTap: { model.play(track: track) }
                            )
                            if index < results.tracks.count - 1 {
                                Hairline()
                            }
                        }
                    }
                }
            }
            if (filter == .all || filter == .albums) && !results.albums.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    if filter == .all {
                        SectionHeader(title: "Albums", actionTitle: "See all") { filter = .albums }
                    } else {
                        SectionHeader(title: "Albums")
                    }
                    albumGrid(results.albums)
                }
            }
            if (filter == .all || filter == .artists) && !results.artists.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    if filter == .all {
                        SectionHeader(title: "Artists", actionTitle: "See all") { filter = .artists }
                    } else {
                        SectionHeader(title: "Artists")
                    }
                    artistGrid(results.artists)
                }
            }
            if (filter == .all || filter == .playlists) && !results.playlists.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    if filter == .all {
                        SectionHeader(title: "Playlists", actionTitle: "See all") { filter = .playlists }
                    } else {
                        SectionHeader(title: "Playlists")
                    }
                    VStack(spacing: 10) {
                        ForEach(results.playlists) { playlist in
                            playlistRow(playlist)
                        }
                    }
                }
            }
            if filter == .songs && results.tracks.isEmpty {
                noMatchesInFilter
            }
            if filter == .albums && results.albums.isEmpty {
                noMatchesInFilter
            }
            if filter == .artists && results.artists.isEmpty {
                noMatchesInFilter
            }
            if filter == .playlists && results.playlists.isEmpty {
                noMatchesInFilter
            }
        }
    }

    private var noMatchesInFilter: some View {
        EmptyStateView(
            title: "Nothing in this category.",
            message: "Try another category or a different search."
        )
    }

    private func albumGrid(_ albums: [AlbumSummary]) -> some View {
        LazyVGrid(
            columns: [GridItem(.flexible(), spacing: 14, alignment: .top), GridItem(.flexible(), spacing: 14, alignment: .top)],
            spacing: 20
        ) {
            ForEach(albums) { album in
                ShelfCard(
                    title: album.name,
                    subtitle: album.artistLine,
                    coverURL: album.cover_url,
                    onTap: { path.append(HarmoniaRoute.album(album.id)) },
                    onPlay: { model.playContext(uri: album.uri) }
                )
            }
        }
    }

    private func artistGrid(_ artists: [Artist]) -> some View {
        LazyVGrid(
            columns: [GridItem(.flexible(), spacing: 14, alignment: .top), GridItem(.flexible(), spacing: 14, alignment: .top)],
            spacing: 20
        ) {
            ForEach(artists) { artist in
                ShelfCard(
                    title: artist.name,
                    subtitle: artist.genres.first ?? "Artist",
                    coverURL: artist.image_url,
                    circular: true,
                    onTap: { path.append(HarmoniaRoute.artist(artist.id)) }
                )
            }
        }
    }

    private func playlistRow(_ playlist: PlaylistSummary) -> some View {
        HStack(spacing: 12) {
            Button {
                path.append(HarmoniaRoute.playlist(playlist.id))
            } label: {
                HStack(spacing: 12) {
                    CoverImage(urlString: playlist.cover_url, size: 58, cornerRadius: 6, title: playlist.name)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(playlist.name)
                            .font(HF.semibold(15))
                            .foregroundColor(.shell)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                        Text("By \(playlist.owner_name)")
                            .font(HF.body(13))
                            .foregroundColor(.fog)
                            .lineLimit(1)
                        Text("\(playlist.track_count) tracks")
                            .font(HF.body(12))
                            .foregroundColor(.fog.opacity(0.85))
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableRowStyle())
            .accessibilityLabel("\(playlist.name), by \(playlist.owner_name)")

            Button {
                model.playContext(uri: playlist.uri)
            } label: {
                Image(systemName: "play.fill")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundColor(.abyss)
                    .frame(width: 38, height: 38)
                    .background(Circle().fill(Color.lantern))
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Play \(playlist.name)")
        }
        .frame(minHeight: 60)
    }

    private var loadMoreButton: some View {
        Button {
            guard let next = results?.next_offset else { return }
            let text = trimmedQuery
            Task { await runSearch(text, offset: Int(next), append: true) }
        } label: {
            HStack(spacing: 8) {
                if isLoadingMore {
                    ProgressView()
                        .progressViewStyle(CircularProgressViewStyle(tint: .shell))
                        .scaleEffect(0.85)
                }
                Text(isLoadingMore ? "Loading…" : "Load more")
            }
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(SecondaryButtonStyle(fullWidth: true))
        .disabled(isLoadingMore)
        .padding(.top, 4)
    }

    private func runSearch(_ text: String, offset: Int, append: Bool) async {
        generation += 1
        let currentGeneration = generation
        if append {
            isLoadingMore = true
        } else {
            isLoading = true
            errorText = nil
        }
        do {
            let fetched = try await model.search(query: text, offset: offset)
            guard currentGeneration == generation, !Task.isCancelled else { return }
            if append, var existing = results {
                existing.tracks.append(contentsOf: fetched.tracks)
                existing.albums.append(contentsOf: fetched.albums)
                existing.artists.append(contentsOf: fetched.artists)
                existing.playlists.append(contentsOf: fetched.playlists)
                existing.next_offset = fetched.next_offset
                existing.unavailable = fetched.unavailable
                results = existing
            } else {
                results = fetched
            }
        } catch {
            if currentGeneration == generation, !Task.isCancelled {
                errorText = error.localizedDescription
            }
        }
        if currentGeneration == generation {
            isLoading = false
            isLoadingMore = false
        }
    }
}
