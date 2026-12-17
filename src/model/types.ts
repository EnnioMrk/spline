// Normalized models. Scenes and UI never read Spotify objects directly.

export interface ArtistRef {
  id: string;
  uri: string;
  name: string;
  avatar?: string;
}

export interface CoverRef {
  url: string;
  large?: string;
}

export interface Track {
  id: string;
  uri: string;
  name: string;
  artists: ArtistRef[];
  album: { id: string; uri: string; name: string; cover: string };
  cover: string;
  durationMs: number;
  explicit: boolean;
  isLocal: boolean;
  isPlayable: boolean;
  addedAt?: number;
  popularity?: number;
  isLiked?: boolean;
}

export interface Artist {
  id: string;
  uri: string;
  name: string;
  avatar: string;
  cover: string;
  followers?: number;
  monthlyListeners?: number;
  bio?: string;
  genres?: string[];
}

export interface Album {
  id: string;
  uri: string;
  name: string;
  artists: ArtistRef[];
  cover: string;
  year: number;
  releaseDate?: string;
  albumType: 'album' | 'single' | 'ep' | 'compilation';
  trackCount: number;
  durationMs?: number;
  isLiked?: boolean;
}

export interface UserRef {
  id: string;
  uri: string;
  name: string;
  avatar: string;
}

export interface Playlist {
  id: string;
  uri: string;
  name: string;
  description?: string;
  owner: UserRef;
  cover: string;
  trackCount: number;
  durationMs?: number;
  isOwned: boolean;
  isPublic?: boolean;
  isExternal?: boolean;
  isLiked?: boolean;
  isLocalFiles?: boolean;
}

export interface User extends UserRef {
  bio?: string;
  followers?: number;
  product?: string;
  topArtists?: Artist[];
  topTracks?: Track[];
}

export interface TrackList {
  tracks: Track[];
  discs?: { title: string; tracks: Track[] }[];
}

export interface PlaylistDetails extends Playlist {
  trackList: Track[];
  editable: boolean;
}

export interface AlbumDetails extends Album {
  trackList: Track[];
  discs?: { title: string; tracks: Track[] }[];
}

export interface ArtistDetails extends Artist {
  popularTracks: Track[];
  albums: Album[];
  singles: Album[];
  latestRelease?: Album;
}

export interface SearchItem {
  id: string;
  uri: string;
  type: 'track' | 'artist' | 'album' | 'playlist' | 'user';
  title: string;
  subtitle: string;
  cover: string;
  round: boolean;
  durationMs?: number;
  explicit?: boolean;
  meta?: string;
  track?: Track;
}

export interface SearchResultSet {
  items: SearchItem[];
  partialWarning?: string;
  source?: string;
}

export interface QueueItem {
  queueId: string;
  track: Track;
}

export interface PlaybackState {
  track: Track | null;
  paused: boolean;
  loading: boolean;
  buffering: boolean;
  progressMs: number;
  durationMs: number;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: 'off' | 'context' | 'track';
  context: { uri: string; name: string; type: string } | null;
}

export interface QueueState {
  current: QueueItem | null;
  previous: QueueItem[];
  next: QueueItem[];
  contextName: string;
  contextUri: string;
  loading: boolean;
  canReorder: boolean;
  canUndoRemove: boolean;
}

export interface LibraryData {
  liked: Playlist;
  playlists: Playlist[];
  albums: Album[];
  artists: Artist[];
  localFiles: Track[] | null;
}

export interface LyricWord {
  startMs: number;
  endMs: number;
  text: string;
}

export interface LyricLine {
  startMs: number;
  endMs: number;
  text: string;
  words?: LyricWord[];
}

export interface LyricsProviderOption {
  id: string;
  label: string;
}

export interface Lyrics {
  type: 'line' | 'word' | 'plain' | 'none' | 'instrumental' | 'error';
  lines: LyricLine[];
  provider?: string;
  message?: string;
  availableProviders?: LyricsProviderOption[];
}

export interface Shelf {
  id: string;
  title: string;
  items: SearchItem[];
}

export interface HomeData {
  mixes: Playlist[];
  shelves: Shelf[];
  sourceChoices: { id: string; label: string }[];
  blendTitle?: string;
  blendSubtitle?: string;
  hintSeen?: boolean;
}

export interface BlendSourceResult {
  started: boolean;
  message?: string;
}

export type RepeatMode = PlaybackState['repeat'];

export type Route =
  | { name: 'home' }
  | { name: 'library'; tab?: string }
  | { name: 'liked' }
  | { name: 'playlist'; id: string }
  | { name: 'album'; id: string }
  | { name: 'artist'; id: string }
  | { name: 'local' };

export interface DialogState {
  uid?: number;
  type:
    | 'create-playlist'
    | 'edit-playlist'
    | 'add-to-playlist'
    | 'remove-from-playlist'
    | 'remove-from-library'
    | 'share'
    | 'artist-about'
    | 'blend-settings'
    | 'report-lyrics'
    | 'stats-nerds'
    | 'settings'
    | 'profile'
    | 'import-playlist'
    | 'confirm';
  payload?: any;
}

export interface Toast {
  id: string;
  title: string;
  description?: string;
  tone?: 'neutral' | 'success' | 'error' | 'warning';
  actionLabel?: string;
  onAction?: () => void;
  duration?: number;
}

export interface ContextMenuState {
  x: number;
  y: number;
  items: MenuItem[];
}

export interface MenuItem {
  id: string;
  label: string;
  icon?: string;
  danger?: boolean;
  disabled?: boolean;
  disabledReason?: string;
  separatorBefore?: boolean;
  submenu?: MenuItem[];
  onSelect?: () => void;
}

export interface PlatformInfo {
  name: string;
  spotifyVersion: string;
  spicetifyVersion: string;
  capabilities: Record<string, boolean>;
  native: boolean;
}
