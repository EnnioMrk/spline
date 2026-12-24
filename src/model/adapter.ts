import type {
  Album,
  AlbumDetails,
  Artist,
  ArtistDetails,
  HomeData,
  LibraryData,
  Lyrics,
  PlaybackState,
  PlatformInfo,
  Playlist,
  PlaylistDetails,
  QueueState,
  SearchItem,
  SearchResultSet,
  Track,
  User,
  BlendSourceResult
} from './types';

export type Unsubscribe = () => void;

export interface PlayerAdapter {
  getState(): PlaybackState;
  subscribe(listener: (state: PlaybackState) => void): Unsubscribe;
  onTick?(listener: (progressMs: number, durationMs: number) => void): Unsubscribe;
  play(): void;
  pause(): void;
  togglePlay(): void;
  next(): void;
  back(): void;
  seek(ms: number): void;
  setVolume(v: number): void;
  toggleMute(): void;
  setShuffle(on: boolean): void;
  setRepeat(mode: PlaybackState['repeat']): void;
  setLiked(uri: string, liked: boolean): void;
  playUri(uri: string, context?: string): void;
  getProgressMs(): number;
  getDurationMs(): number;
  getLiked(uri: string): boolean;
}

export interface QueueAdapter {
  getState(): QueueState;
  subscribe(listener: (state: QueueState) => void): Unsubscribe;
  add(track: Track, position: 'next' | 'end'): void;
  remove(queueId: string): void;
  reorder(from: number, to: number): boolean;
  undoRemove?(item: { queueId: string; track: Track; index: number }): boolean;
}

export interface LibraryAdapter {
  getState(): LibraryData;
  subscribe(listener: (state: LibraryData) => void): Unsubscribe;
  saveTrack(track: Track): Promise<void>;
  removeTrack(track: Track): Promise<void>;
  saveAlbum(album: Album): Promise<void>;
  removeAlbum(album: Album): Promise<void>;
  followArtist(artist: Artist): Promise<void>;
  unfollowArtist(artist: Artist): Promise<void>;
  isSaved(uri: string): boolean;
}

export interface PlaylistsAdapter {
  getPlaylist(id: string): Promise<PlaylistDetails>;
  create(name: string, description?: string): Promise<Playlist>;
  updateDetails(id: string, patch: { name?: string; description?: string }): Promise<void>;
  addTracks(id: string, tracks: Track[]): Promise<void>;
  removeTracks(id: string, indices: number[]): Promise<void>;
  reorder(id: string, from: number, to: number): Promise<void>;
  save(id: string): Promise<void>;
  unsave(id: string): Promise<void>;
  getLiked(): Promise<PlaylistDetails>;
  getLocal(): Promise<Track[]>;
}

export interface CatalogAdapter {
  getAlbum(id: string): Promise<AlbumDetails>;
  getArtist(id: string): Promise<ArtistDetails>;
  getTrack(id: string): Promise<Track | null>;
}

export interface HomeAdapter {
  getHome(): Promise<HomeData>;
  startBlend(sourceId: string): Promise<BlendSourceResult>;
}

export interface SearchAdapter {
  search(query: string, filter: string, signal?: AbortSignal): Promise<SearchResultSet>;
  getHistory(): { recentQueries: string[]; recentItems: SearchItem[] };
  addHistory(query: string, item?: SearchItem): void;
  clearHistory(): void;
}

export interface LyricsAdapter {
  getLyrics(track: Track, provider?: string): Promise<Lyrics>;
  getProviders(): { id: string; label: string }[];
  reportLyrics?(payload: { trackUri: string; provider?: string; issue: string; description: string }): Promise<void>;
}

export interface UserAdapter {
  getProfile(): Promise<User>;
}

export interface PlatformAdapter {
  getInfo(): PlatformInfo;
  openExternal(url: string): void;
  copyText(text: string): Promise<void>;
  getStorage<T>(key: string, fallback: T): T;
  setStorage<T>(key: string, value: T): void;
  onAuthChange?(listener: (signedIn: boolean) => void): Unsubscribe;
}

export interface WindowState {
  isMaximized: boolean;
  isFullScreen: boolean;
}

export interface WindowAdapter {
  minimize(): void;
  toggleMaximize(): void;
  close(): void;
  isMaximized(): boolean;
  isFullScreen(): boolean;
  subscribe(listener: (state: WindowState) => void): Unsubscribe;
  setNativeButtonsVisible(visible: boolean): void;
}

export interface SplineAdapters {
  player: PlayerAdapter;
  queue: QueueAdapter;
  library: LibraryAdapter;
  playlists: PlaylistsAdapter;
  catalog: CatalogAdapter;
  home: HomeAdapter;
  search: SearchAdapter;
  lyrics: LyricsAdapter;
  user: UserAdapter;
  platform: PlatformAdapter;
  window: WindowAdapter;
}

export type LocalSearchFilter = 'all' | 'songs' | 'artists' | 'albums' | 'playlists' | 'users';

export type SearchItemResult = SearchItem;
export type { SearchItem as NormalizedSearchItem };
