import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { assertNoSpotifyError, cosmosGet, spotifyErrorInfo } from '../src/spicetify/fetch';
import { createHomeAdapter } from '../src/spicetify/home';
import { createPlaylistsAdapter } from '../src/spicetify/playlists';
import { createPlayerAdapter } from '../src/spicetify/player';
import { createQueueAdapter } from '../src/spicetify/queue';
import { createSearchAdapter } from '../src/spicetify/search';
import { createUserAdapter } from '../src/spicetify/user';
import { createCatalogAdapter } from '../src/spicetify/catalog';
import { createWindowAdapter } from '../src/spicetify/window';
import { windowControlLabel, windowControlShowsRestore } from '../src/app/windowControlState';
import { playUri as hostPlayUri } from '../src/spicetify/compat';
import { isEditableTarget } from '../src/app/GlobalKeys';
import { normalizeUser, UNKNOWN_COVER, isPlaceholderCover, pickBackdropCover } from '../src/model/normalize';
import { DEFAULT_SETTINGS, migrateSettings } from '../src/stores/app';
import searchFixture from './fixtures/search.json';

function sourceFile(relative: string): string {
  return readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');
}

const g = globalThis as any;
let prevWindow: any;
let prevDocument: any;

function installWindow(Spicetify: any) {
  g.window = {
    Spicetify,
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
    setInterval: globalThis.setInterval.bind(globalThis),
    clearInterval: globalThis.clearInterval.bind(globalThis),
    localStorage: { getItem: () => null, setItem: () => {}, removeItem: () => {} }
  };
}

beforeEach(() => {
  prevWindow = g.window;
  prevDocument = g.document;
});

afterEach(() => {
  if (prevWindow === undefined) delete g.window;
  else g.window = prevWindow;
  if (prevDocument === undefined) delete g.document;
  else g.document = prevDocument;
});

describe('Spotify API error objects resolve as errors', () => {
  it('detects CosmosAsync and Web API error shapes', () => {
    expect(spotifyErrorInfo({ code: 429, error: 'http_error', message: 'Too Many Requests' })?.status).toBe(429);
    expect(spotifyErrorInfo({ error: { status: 404, message: 'Not found' } })?.status).toBe(404);
    expect(spotifyErrorInfo({ items: [] })).toBeNull();
    expect(() => assertNoSpotifyError({ error: { status: 400, message: 'Bad request' } })).toThrow(/HTTP 400/);
  });

  it('cosmosGet rejects when the host resolves with an error object', async () => {
    installWindow({
      CosmosAsync: { get: async () => ({ code: 429, error: 'http_error', message: 'Too Many Requests' }) }
    });
    await expect(cosmosGet('https://api.spotify.com/v1/me')).rejects.toMatchObject({ status: 429 });
  });

  it('home fails instead of reporting an empty account when every feed request is 429', async () => {
    installWindow({
      CosmosAsync: { get: async () => ({ code: 429, error: 'http_error', message: 'Too Many Requests' }) }
    });
    const home = createHomeAdapter();
    await expect(home.getHome()).rejects.toThrow(/HTTP 429/);
  });

  it('create playlist rejects when PlaylistAPI resolves an error object', async () => {
    installWindow({
      CosmosAsync: { get: async () => ({}), post: async () => ({}) },
      Platform: {
        UserAPI: { getUser: async () => ({ id: 'u1', username: 'u1' }) },
        PlaylistAPI: {
          createPlaylist: async () => ({ code: 429, error: 'http_error', message: 'Too Many Requests' })
        }
      }
    });
    const playlists = createPlaylistsAdapter();
    await expect(playlists.create('SplineQATest')).rejects.toThrow(/HTTP 429/);
  });

  it('reads the display name for Liked Songs owner', async () => {
    installWindow({
      CosmosAsync: { get: async () => ({}) },
      Platform: {
        UserAPI: { getUser: async () => ({ id: 'txslm4', username: 'txslm4', displayName: 'ennio' }) },
        LibraryAPI: {
          getTracks: async () => ({
            items: [{ uri: 'spotify:track:t1', name: 'One', artists: [{ name: 'Artist' }], album: { name: 'Album', images: [] } }],
            totalLength: 1
          })
        }
      }
    });
    const playlists = createPlaylistsAdapter();
    const liked = await playlists.getLiked();
    expect(liked.owner.name).toBe('ennio');
    expect(liked.owner.name).not.toBe('txslm4');
  });

  it('uses displayName when normalizing users', () => {
    expect(normalizeUser({ id: 'raw', username: 'raw', displayName: 'ennio' }).name).toBe('ennio');
  });
});

describe('playback and queue host calls', () => {
  it('passes a context object, not a URI string, to Player.playUri', () => {
    const calls: any[] = [];
    const sp = {
      Player: {
        playUri: (...args: any[]) => { calls.push(args); return Promise.resolve(); }
      }
    };
    hostPlayUri(sp, 'spotify:track:x', 'spotify:playlist:y');
    expect(calls).toHaveLength(1);
    expect(calls[0][0]).toBe('spotify:track:x');
    expect(calls[0][1]).toMatchObject({ uri: 'spotify:playlist:y' });
    expect(typeof calls[0][1]).toBe('object');
    expect(calls[0][1].metadata?.['player.arch']).toBeTruthy();
  });

  it('mutes through setVolume so the M shortcut works when toggleMute is a no-op', () => {
    let volume = 0.8;
    const sp = {
      Player: {
        data: {
          item: { uri: 'spotify:track:t1', name: 'One', artists: [] },
          isPaused: false,
          duration: 180000,
          positionAsOfTimestamp: 0
        },
        getVolume: () => volume,
        setVolume: (v: number) => { volume = v; },
        getMute: () => false,
        toggleMute: () => {}
      }
    };
    installWindow(sp);
    const adapter = createPlayerAdapter();
    adapter.toggleMute();
    expect(volume).toBe(0);
    expect(adapter.getState().muted).toBe(true);
    adapter.toggleMute();
    expect(volume).toBeCloseTo(0.8);
    expect(adapter.getState().muted).toBe(false);
  });

  it('removes queue items with the documented array payload and ignores generic remove', () => {
    const removeFromQueue = vi.fn(() => Promise.resolve());
    const genericRemove = vi.fn();
    const sp = {
      Player: {
        data: {
          item: { uri: 'spotify:track:cur', name: 'Now', artists: [] },
          isPaused: false,
          duration: 1000,
          positionAsOfTimestamp: 0
        },
        origin: {
          _queue: {
            remove: genericRemove,
            removeFromQueue
          }
        }
      },
      Queue: {
        track: { uri: 'spotify:track:cur', name: 'Now', artists: [] },
        nextTracks: [
          { contextTrack: { uri: 'spotify:track:n1', uid: 'u1', metadata: { title: 'Next' } } }
        ],
        prevTracks: []
      }
    };
    installWindow(sp);
    const queue = createQueueAdapter();
    const state = queue.getState();
    expect(state.next).toHaveLength(1);
    queue.remove(state.next[0].queueId);
    expect(genericRemove).not.toHaveBeenCalled();
    expect(removeFromQueue).toHaveBeenCalledWith([{ uri: 'spotify:track:n1', uid: 'u1' }]);
    expect(queue.getState().next).toHaveLength(0);
  });
});

describe('live defects on healthy Spotify hosts', () => {
  const rateLimited = async () => ({ code: 429, error: 'http_error', message: 'Too Many Requests' });

  it('home loads real Platform library and recents when Web API feed calls fail', async () => {
    installWindow({
      CosmosAsync: { get: rateLimited },
      Platform: {
        RootlistAPI: {
          getContents: async () => ({
            items: [
              { type: 'folder', uri: 'spotify:folder:f1', name: 'Folder', items: [
                { type: 'playlist', uri: 'spotify:playlist:mix1', id: 'mix1', name: 'Daily Mix 1', owner: { displayName: 'Spotify' } }
              ] },
              null,
              { type: 'playlist', uri: 'spotify:playlist:pl2', id: 'pl2', name: 'Road Trip', owner: { displayName: 'Me' } }
            ]
          })
        },
        LibraryAPI: {
          getContents: async ({ filters }: any) => filters.includes('2')
            ? [{ type: 'playlist', uri: 'spotify:playlist:pl3', name: 'Library List' }]
            : filters.includes('0')
              ? { items: [{ type: 'album', uri: 'spotify:album:al1', name: 'Saved Album', artists: { items: [{ profile: { name: 'Artist' } }] }, coverArt: { sources: [{ url: 'https://i.scdn.co/al1' }] }, date: { year: 2025 } }] }
              : { items: [{ uri: 'spotify:artist:ar1', name: 'Saved Artist', images: [{ url: 'https://i.scdn.co/ar1' }] }] },
          getTracks: async () => ({
            totalLength: 1,
            items: [{ addedAt: 1, track: { uri: 'spotify:track:liked1', name: 'Liked One', artists: [{ name: 'Artist' }], album: { name: 'Album' } } }]
          })
        },
        RecentsAPI: {
          getContents: async () => ({
            items: [
              { uri: 'spotify:track:recent1', name: 'Recent One', type: 'track', contributors: [{ name: 'Recent Artist' }], album: { name: 'Recent Album' } },
              { broken: true }
            ]
          })
        }
      }
    });
    const home = createHomeAdapter();
    const data = await home.getHome();
    expect(data.mixes.map((m) => m.name)).toEqual(['Daily Mix 1']);
    expect(data.shelves.find((s) => s.id === 'your-playlists')?.items.map((i) => i.title)).toEqual(expect.arrayContaining(['Daily Mix 1', 'Road Trip', 'Library List']));
    expect(data.shelves.find((s) => s.id === 'jump-back')?.items[0].title).toBe('Recent One');
    expect(data.shelves.find((s) => s.id === 'jump-back')?.items[0].subtitle).toContain('Recent Artist');
    expect(data.shelves.find((s) => s.id === 'liked-songs')?.items[0].title).toBe('Liked One');
    expect(data.shelves.find((s) => s.id === 'saved-albums')?.items[0].title).toBe('Saved Album');
    expect(data.shelves.find((s) => s.id === 'artists-you-like')?.items[0].title).toBe('Saved Artist');
    expect(data.sourceChoices.some((s) => s.id === 'radio:liked')).toBe(true);
  });

  it('home treats undefined Cosmos responses as failures and still uses Platform fallbacks', async () => {
    installWindow({
      CosmosAsync: { get: async () => undefined },
      Platform: {
        LibraryAPI: {
          getTracks: async () => ({ items: [{ uri: 'spotify:track:l2', name: 'Liked Two', artists: [{ name: 'A' }] }] })
        }
      }
    });
    const data = await createHomeAdapter().getHome();
    expect(data.shelves.some((s) => s.id === 'liked-songs')).toBe(true);
    expect(data.sourceChoices[0].id).toBe('radio:liked');
  });

  it('home Jump back in picks high-resolution covers across nested image sets', async () => {
    const sizes = (base: string) => [
      { url: `https://i.scdn.co/${base}-64`, width: 64, height: 64 },
      { url: `https://i.scdn.co/${base}-300`, width: 300, height: 300 },
      { url: `https://i.scdn.co/${base}-640`, width: 640, height: 640 }
    ];
    installWindow({
      CosmosAsync: {
        get: async (url: string) => {
          if (url.includes('/me/player/recently-played')) {
            return {
              items: [{
                track: {
                  uri: 'spotify:track:recent-web',
                  name: 'Recent Web',
                  artists: [{ name: 'Artist' }],
                  images: [{ url: 'https://i.scdn.co/web-64', width: 64, height: 64 }],
                  album: { name: 'Album', images: sizes('web') }
                }
              }]
            };
          }
          if (url.includes('/me/tracks')) {
            return {
              items: [{
                track: {
                  uri: 'spotify:track:liked-web',
                  name: 'Liked Web',
                  artists: [{ name: 'Artist' }],
                  album: { name: 'Album', images: sizes('liked') }
                }
              }]
            };
          }
          return {};
        }
      },
      Platform: {
        RecentsAPI: {
          getContents: async () => ({
            items: [{
              uri: 'spotify:track:recent-platform',
              name: 'Recent Platform',
              type: 'track',
              contributors: [{ name: 'Platform Artist' }],
              images: [{ url: 'https://i.scdn.co/platform-64', width: 64, height: 64 }],
              albumOfTrack: { name: 'Album', coverArt: { sources: sizes('platform') } }
            }]
          })
        }
      }
    });
    const data = await createHomeAdapter().getHome();
    const jump = data.shelves.find((s) => s.id === 'jump-back');
    const liked = data.shelves.find((s) => s.id === 'liked-songs');
    expect(jump?.items.map((i) => i.cover)).toEqual([
      'https://i.scdn.co/web-640',
      'https://i.scdn.co/platform-640'
    ]);
    expect(liked?.items.map((i) => i.cover)).toEqual(['https://i.scdn.co/liked-640']);
  });

  it('search returns real results from Platform search when Web API search is rate limited', async () => {
    const calls: any[] = [];
    installWindow({
      CosmosAsync: { get: rateLimited },
      Platform: {
        SearchAPI: {
          getSearchCategoryResults: async (category: string, options: any) => {
            calls.push([category, options.searchTerm]);
            if (category === 'tracks') {
              return {
                items: [
                  { item: { data: {
                    __typename: 'Track',
                    uri: 'spotify:track:t1',
                    name: 'Search Track',
                    artists: { items: [{ profile: { name: 'Search Artist' } }] },
                    albumOfTrack: { name: 'Search Album', coverArt: { sources: [{ url: 'https://i.scdn.co/tr' }] } },
                    duration: { totalMilliseconds: 123000 }
                  } } }
                ]
              };
            }
            if (category === 'artists') {
              return { items: [{ item: { data: { __typename: 'Artist', uri: 'spotify:artist:a1', profile: { name: 'Artist Name' }, visuals: { avatarImage: { sources: [{ url: 'https://i.scdn.co/ar' }] } } } } }] };
            }
            if (category === 'albums') {
              return { items: [{ item: { data: { __typename: 'Album', uri: 'spotify:album:al1', name: 'Album Name', artists: { items: [{ profile: { name: 'Album Artist' } }] }, date: { year: 2025 }, coverArt: { sources: [{ url: 'https://i.scdn.co/al' }] } } } }] };
            }
            return { items: [{ item: { data: { __typename: 'Playlist', uri: 'spotify:playlist:p1', name: 'Playlist Name', ownerV2: { data: { username: 'owner', profile: { name: 'Owner' } } }, images: { items: [{ sources: [{ url: 'https://i.scdn.co/pl' }] }] } } } }] };
          }
        }
      }
    });
    const result = await createSearchAdapter().search('hello world', 'all');
    expect(calls.every(([, q]) => q === 'hello world')).toBe(true);
    expect(result.source).toBe('spotify-platform');
    expect(result.partialWarning).toBeUndefined();
    expect(result.items.map((i) => i.type)).toEqual(['track', 'artist', 'album', 'playlist']);
    expect(result.items.map((i) => i.title)).toEqual(['Search Track', 'Artist Name', 'Album Name', 'Playlist Name']);
    expect(result.items[2].subtitle).toContain('Album Artist');
    expect(result.items[3].subtitle).toContain('Owner');
  });

  it('search uses GraphQL searchDesktop when Platform SearchAPI is absent and Web API fails', async () => {
    installWindow({
      CosmosAsync: { get: rateLimited },
      GraphQL: {
        Definitions: { searchDesktop: { kind: 'Document' } },
        Request: async (_definition: any, variables: any) => {
          expect(variables.searchTerm).toBe('nova');
          return {
            data: {
              searchV2: {
                tracksV2: { items: [{ item: { data: { __typename: 'Track', uri: 'spotify:track:g1', name: 'Graph Track', artists: { items: [{ profile: { name: 'Graph Artist' } }] }, albumOfTrack: { name: 'Graph Album' }, duration: { totalMilliseconds: 1000 } } } }] },
                artistsV2: { items: [] },
                albumsV2: { items: [] },
                playlistsV2: { items: [] }
              }
            }
          };
        }
      }
    });
    const result = await createSearchAdapter().search('nova', 'all');
    expect(result.source).toBe('spotify-graphql');
    expect(result.items[0].title).toBe('Graph Track');
    expect(result.items[0].subtitle).toContain('Graph Artist');
  });

  it('search still returns results from the Web API response shape', async () => {
    installWindow({ CosmosAsync: { get: async () => searchFixture } });
    const result = await createSearchAdapter().search('search', 'all');
    expect(result.source).toBe('spotify-web-api');
    expect(result.items.map((i) => i.title)).toEqual(['Search Track', 'Search Artist', 'Search Album', 'Search Playlist']);
  });

  it('search rejects when every strategy fails so the error state remains truthful', async () => {
    installWindow({ CosmosAsync: { get: rateLimited } });
    await expect(createSearchAdapter().search('nova', 'all')).rejects.toThrow(/HTTP 429/);
  });

  it('profile loads through Platform.UserAPI when the Web API profile call fails', async () => {
    installWindow({
      CosmosAsync: { get: rateLimited },
      Platform: {
        UserAPI: {
          getUser: async () => ({
            username: 'txslm4',
            displayName: 'ennio',
            uri: 'spotify:user:txslm4',
            imageUrl: 'https://i.scdn.co/avatar'
          })
        },
        initialProductState: { product: 'premium' }
      }
    });
    const profile = await createUserAdapter().getProfile();
    expect(profile.id).toBe('txslm4');
    expect(profile.name).toBe('ennio');
    expect(profile.uri).toBe('spotify:user:txslm4');
    expect(profile.avatar).toBe('https://i.scdn.co/avatar');
    expect(profile.product).toBe('premium');
  });

  it('profile accepts wrapped or array Platform user shapes and per-item failures', async () => {
    installWindow({
      CosmosAsync: { get: async () => undefined },
      Platform: {
        UserAPI: {
          getUser: async () => ({ data: { username: 'wrapped', display_name: 'Wrapped User' } })
        }
      }
    });
    const profile = await createUserAdapter().getProfile();
    expect(profile.id).toBe('wrapped');
    expect(profile.name).toBe('Wrapped User');
    expect(profile.topArtists).toBeUndefined();
  });

  it('CosmosAsync response envelopes unwrap and surface HTTP errors', async () => {
    installWindow({
      CosmosAsync: { get: async () => ({ status: 200, headers: {}, body: { items: [{ id: 'a' }] } }) }
    });
    await expect(cosmosGet('https://api.spotify.com/v1/me/playlists')).resolves.toEqual({ items: [{ id: 'a' }] });
    installWindow({
      CosmosAsync: { get: async () => ({ status: 401, headers: {}, body: { error: 'unauthorized' } }) }
    });
    await expect(cosmosGet('https://api.spotify.com/v1/me')).rejects.toMatchObject({ status: 401 });
  });

  it('playlist scroll containers keep an absolute/flex viewport height instead of an inline relative override', () => {
    const scrollArea = sourceFile('../src/ui/primitives/ScrollArea.tsx');
    const css = sourceFile('../src/ui/tokens.css');
    expect(scrollArea).not.toContain("style={{ position: 'relative'");
    expect(css).toMatch(/\.sp-scroll-wrap\s*\{[^}]*position:\s*relative/);
    expect(css).toMatch(/\.sp-collection-scroll\s*\{[^}]*position:\s*absolute/);
    expect(css).toMatch(/\.sp-artist-scroll\s*\{[^}]*position:\s*absolute/);
    expect(css).toMatch(/\.sp-local-scroll\s*\{[^}]*position:\s*absolute/);
  });

  it('fullscreen controls dock at the top and the lyrics stage has no dark seam', () => {
    const css = sourceFile('../src/ui/tokens.css');
    const scene = sourceFile('../src/scenes/FullscreenPlayer.tsx');
    expect(scene).toContain('sp-fs-lyrics-slot');
    expect(scene).toMatch(/<div className="sp-fs-lyrics-slot">[\s\S]*<LyricsCanvas/);
    expect(css).toMatch(/\.sp-fs-top-close\s*\{[^}]*top:\s*6px[^}]*left:\s*6px/);
    expect(css).toMatch(/\.sp-fs-top-center\s*\{[^}]*top:\s*6px/);
    expect(css).not.toMatch(/\.sp-fs-top-close\s*\{[^}]*top:\s*42px/);
    expect(css).not.toMatch(/\.sp-fs-top-center\s*\{[^}]*top:\s*42px/);
    expect(css).toMatch(/\.sp-fs-lyrics-slot\s*\{[^}]*position:\s*relative[^}]*flex:\s*1[^}]*min-height:\s*0/);
    expect(css).toMatch(/\.sp-lyrics-fog\s*\{[^}]*backdrop-filter:\s*blur/);
    expect(css).toMatch(/\.sp-lyrics-fog-top\s*\{[^}]*mask-image:\s*linear-gradient\(to bottom/);
    expect(css).toMatch(/\.sp-lyrics-fog-bottom\s*\{[^}]*mask-image:\s*linear-gradient\(to top/);
    expect(css).not.toMatch(/\.sp-lyrics-fog-top\s*\{[^}]*rgba\(0,\s*0,\s*0/);
    expect(css).not.toMatch(/\.sp-lyrics-fog-bottom\s*\{[^}]*rgba\(0,\s*0,\s*0/);
  });

  it('space and other keys inside shadow-root text inputs never reach global shortcuts', () => {
    const input = { closest: (selector: string) => selector.includes('input') ? input : null };
    const host = { closest: () => null };
    const shadowEvent = { target: host, composedPath: () => [input, host] };
    expect(isEditableTarget(shadowEvent as any)).toBe(true);
    expect(isEditableTarget({ target: host, composedPath: () => [host] } as any)).toBe(false);
    const keys = sourceFile('../src/app/GlobalKeys.tsx');
    expect(keys).toContain('isEditableTarget(e)');
    const editableGuard = keys.indexOf('if (editable) return;');
    const playShortcut = keys.indexOf('shortcuts.playPause');
    expect(editableGuard).toBeGreaterThan(-1);
    expect(editableGuard).toBeLessThan(playShortcut);
  });
});

describe('release regression fixes', () => {
  const rateLimited = () => ({ code: 429, error: 'http_error', message: 'Too Many Requests', retryAfter: 0 });

  it('artist page uses internal GraphQL first, dedupes in flight, and caches the session result', async () => {
    let requests = 0;
    let webCalls = 0;
    installWindow({
      CosmosAsync: {
        get: async () => { webCalls++; return rateLimited(); }
      },
      GraphQL: {
        Definitions: { queryArtistOverview: { sha256Hash: 'a'.repeat(64) } },
        Request: async (_definition: any, variables: any) => {
          requests++;
          expect(variables.uri).toBe('spotify:artist:nova');
          return {
            data: {
              artistUnion: {
                uri: 'spotify:artist:nova',
                profile: { name: 'Nova Hart', biography: { text: 'Internal artist bio' } },
                visuals: {
                  avatarImage: { sources: [{ url: 'https://i.scdn.co/avatar', width: 320 }] },
                  headerImage: { sources: [{ url: 'https://i.scdn.co/header', width: 1280 }] }
                },
                stats: { followers: 1200, monthlyListeners: 45000 },
                discography: {
                  topTracks: {
                    items: [{
                      track: {
                        uri: 'spotify:track:t1',
                        name: 'Internal Song',
                        artists: { items: [{ profile: { name: 'Nova Hart' } }] },
                        albumOfTrack: { name: 'Internal Album', coverArt: { sources: [{ url: 'https://i.scdn.co/cov', width: 640 }] } },
                        duration: { totalMilliseconds: 123000 }
                      }
                    }]
                  },
                  albums: {
                    items: [{
                      uri: 'spotify:album:al1',
                      name: 'Internal Album',
                      type: 'ALBUM',
                      coverArt: { sources: [{ url: 'https://i.scdn.co/al', width: 640 }] },
                      date: { year: 2025 }
                    }]
                  },
                  singles: { items: [] },
                  popularReleases: { items: [] }
                }
              }
            }
          };
        }
      }
    });
    const catalog = createCatalogAdapter();
    const [first, second] = await Promise.all([catalog.getArtist('nova'), catalog.getArtist('nova')]);
    expect(webCalls).toBe(0);
    expect(requests).toBe(1);
    expect(first).toBe(second);
    expect(first.name).toBe('Nova Hart');
    expect(first.bio).toBe('Internal artist bio');
    expect(first.monthlyListeners).toBe(45000);
    expect(first.popularTracks.map((track) => track.name)).toEqual(['Internal Song']);
    expect(first.albums.map((album) => album.name)).toEqual(['Internal Album']);
    const cached = await catalog.getArtist('nova');
    expect(cached).toBe(first);
    expect(requests).toBe(1);
  });

  it('artist Web API fallback retries 429 and optional sections fail without breaking the page', async () => {
    let baseCalls = 0;
    let topCalls = 0;
    let albumCalls = 0;
    installWindow({
      CosmosAsync: {
        get: async (url: string) => {
          if (url.endsWith('/artists/a2')) {
            baseCalls++;
            if (baseCalls < 3) return rateLimited();
            return { id: 'a2', uri: 'spotify:artist:a2', name: 'Retry Artist', images: [{ url: 'https://i.scdn.co/a2', width: 640 }] };
          }
          if (url.includes('/top-tracks')) { topCalls++; return rateLimited(); }
          if (url.includes('/albums')) { albumCalls++; return rateLimited(); }
          return {};
        }
      }
    });
    const artist = await createCatalogAdapter().getArtist('a2');
    expect(artist.name).toBe('Retry Artist');
    expect(artist.popularTracks).toEqual([]);
    expect(artist.albums).toEqual([]);
    expect(baseCalls).toBe(3);
    expect(topCalls).toBeGreaterThan(1);
    expect(albumCalls).toBeGreaterThan(1);
  });

  it('placeholder covers never become a page backdrop on any scene', () => {
    expect(isPlaceholderCover(UNKNOWN_COVER)).toBe(true);
    expect(isPlaceholderCover('')).toBe(true);
    expect(isPlaceholderCover('https://i.scdn.co/real')).toBe(false);
    expect(pickBackdropCover(UNKNOWN_COVER, 'https://i.scdn.co/real')).toBe('https://i.scdn.co/real');
    expect(pickBackdropCover(UNKNOWN_COVER)).toBe('');
    const backdrop = sourceFile('../src/effects/PageCoverBackdrop.tsx');
    const home = sourceFile('../src/scenes/HomeScene.tsx');
    const artist = sourceFile('../src/scenes/ArtistScene.tsx');
    const collection = sourceFile('../src/scenes/CollectionScene.tsx');
    expect(backdrop).toContain('isPlaceholderCover');
    expect(backdrop).toContain('!coverGlow || !safeCover || !layers.length');
    expect(home).toContain('pickBackdropCover');
    expect(artist).toContain('pickBackdropCover');
    expect(collection).toContain('pickBackdropCover');
  });

  it('cover backdrops and the My Blend layer fill the full page height and fade only near the bottom', () => {
    const css = sourceFile('../src/ui/tokens.css');
    const home = sourceFile('../src/scenes/HomeScene.tsx');
    expect(css).toMatch(/\.sp-cover-backdrop\s*\{[^}]*position:\s*absolute;[^}]*inset:\s*0/);
    expect(css).toMatch(/\.sp-cover-backdrop-page\s*\{[^}]*height:\s*100%/);
    expect(css).toMatch(/\.sp-home-page\s*>\s*\.sp-cover-backdrop\s*\{[^}]*height:\s*100%/);
    expect(css).not.toContain('height: 520px');
    for (const layer of ['sp-backdrop-smeared', 'sp-backdrop-blur', 'sp-backdrop-top']) {
      expect(css).toMatch(new RegExp(`\\.${layer}\\s*\\{[^}]*mask-image:\\s*linear-gradient\\(to bottom, black 0%, black \\d+%, transparent 100%\\)`));
    }
    expect(css).not.toContain('transparent 86%');
    expect(css).not.toContain('transparent 64%');
    expect(css).not.toContain('transparent 55%');
    expect(css).toMatch(/\.sp-blend-backdrop\s*\{[^}]*height:\s*100%/);
    expect(home).toContain('transparent 100%');
    expect(home).not.toContain('rgba(0,0,0,0.2) 70%');
  });

  it('hero hint bubble centers on a plain anchor so Framer Motion cannot drop the transform', () => {
    const css = sourceFile('../src/ui/tokens.css');
    const home = sourceFile('../src/scenes/HomeScene.tsx');
    expect(css).toMatch(/\.sp-hint-anchor\s*\{[^}]*left:\s*50%;[^}]*transform:\s*translateX\(-50%\)/);
    expect(css).toMatch(/\.sp-hint-bubble\s*\{[^}]*position:\s*relative/);
    expect(css).not.toMatch(/\.sp-hint-bubble\s*\{[^}]*transform:/);
    expect(home).toMatch(/<div className="sp-hint-anchor">\s*<AnimatePresence>[\s\S]*className="sp-hint-bubble"/);
    expect(css).toMatch(/@media \(max-width: 520px\) \{\s*\.sp-hint-anchor \{ left: auto; right: 0; transform: none; \}/);
  });

  it('search slide animation is default and old stored morph preferences migrate unless explicitly chosen', () => {
    expect(DEFAULT_SETTINGS.searchMode).toBe('slide');
    expect(migrateSettings({ searchMode: 'morph' }).searchMode).toBe('slide');
    expect(migrateSettings({ searchMode: 'morph', settingsVersion: 1 }).searchMode).toBe('slide');
    expect(migrateSettings({ searchMode: 'morph', settingsVersion: 2 }).searchMode).toBe('morph');
    expect(migrateSettings({ searchMode: 'morph', searchModeExplicit: true }).searchMode).toBe('morph');
    expect(migrateSettings({ searchMode: 'slide' }).searchMode).toBe('slide');
    expect(migrateSettings(null).searchMode).toBe('slide');
  });

  it('Jump back in resolves a 640 px cover through internal GraphQL when Platform recents are low resolution', async () => {
    let graphCalls = 0;
    const lowRes = {
      items: [{
        uri: 'spotify:track:low',
        name: 'Low Res Track',
        type: 'track',
        contributors: [{ name: 'Artist' }],
        images: [
          { url: 'https://i.scdn.co/low-64', width: 64, height: 64 },
          { url: 'https://i.scdn.co/low-300', width: 300, height: 300 }
        ],
        albumOfTrack: {
          name: 'Album',
          coverArt: {
            sources: [
              { url: 'https://i.scdn.co/low-64', width: 64, height: 64 },
              { url: 'https://i.scdn.co/low-300', width: 300, height: 300 }
            ]
          }
        }
      }]
    };
    installWindow({
      CosmosAsync: { get: async () => rateLimited() },
      Platform: { RecentsAPI: { getContents: async () => lowRes } },
      GraphQL: {
        Definitions: { getTrack: { sha256Hash: 'b'.repeat(64) } },
        Request: async (_definition: any, variables: any) => {
          graphCalls++;
          expect(variables.uri).toBe('spotify:track:low');
          return {
            data: {
              trackUnion: {
                uri: 'spotify:track:low',
                albumOfTrack: {
                  coverArt: { sources: [{ url: 'https://i.scdn.co/low-640', width: 640, height: 640 }] }
                }
              }
            }
          };
        }
      }
    });
    const home = createHomeAdapter();
    const data = await home.getHome();
    const jump = data.shelves.find((shelf) => shelf.id === 'jump-back');
    expect(jump?.items[0].cover).toBe('https://i.scdn.co/low-640');
    expect(jump?.items[0].track?.cover).toBe('https://i.scdn.co/low-640');
    expect(jump?.items[0].track?.album.cover).toBe('https://i.scdn.co/low-640');
    expect(graphCalls).toBe(1);
    const again = await home.getHome();
    expect(again.shelves.find((shelf) => shelf.id === 'jump-back')?.items[0].cover).toBe('https://i.scdn.co/low-640');
    expect(graphCalls).toBe(1);
  });

  it('Jump back in prefers the high-resolution duplicate across Web and Platform recents', async () => {
    const low = [{ url: 'https://i.scdn.co/dup-300', width: 300 }];
    const high = [{ url: 'https://i.scdn.co/dup-64', width: 64 }, { url: 'https://i.scdn.co/dup-640', width: 640 }];
    let graphCalls = 0;
    installWindow({
      CosmosAsync: {
        get: async (url: string) => {
          if (url.includes('/me/player/recently-played')) {
            return { items: [{ track: { uri: 'spotify:track:dup', name: 'Dup', artists: [{ name: 'A' }], album: { name: 'Al', images: low } } }] };
          }
          return rateLimited();
        }
      },
      Platform: {
        RecentsAPI: {
          getContents: async () => ({
            items: [{ uri: 'spotify:track:dup', name: 'Dup', type: 'track', images: high, albumOfTrack: { name: 'Al', coverArt: { sources: high } } }]
          })
        }
      },
      GraphQL: {
        Definitions: { getTrack: { sha256Hash: 'c'.repeat(64) } },
        Request: async () => { graphCalls++; return { data: {} }; }
      }
    });
    const data = await createHomeAdapter().getHome();
    expect(data.shelves.find((shelf) => shelf.id === 'jump-back')?.items[0].cover).toBe('https://i.scdn.co/dup-640');
    expect(graphCalls).toBe(0);
  });

  it('window controls send Spotify window state commands and close with a shutdown fallback', async () => {
    const calls: any[] = [];
    let buttonsVisibility: any = null;
    const sp = {
      Platform: {
        ControlMessageAPI: {
          _updateUiClient: {
            transport: {
              callSingle: async (message: any) => { calls.push(message); }
            },
            setButtonsVisibility: (arg: any) => { buttonsVisibility = arg; }
          }
        }
      }
    };
    g.window = {
      Spicetify: sp,
      outerWidth: 800,
      outerHeight: 600,
      screen: { availWidth: 1920, availHeight: 1080 },
      addEventListener: () => {},
      removeEventListener: () => {},
      close: vi.fn(),
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
      localStorage: { getItem: () => null, setItem: () => {}, removeItem: () => {} }
    };
    const win = createWindowAdapter();
    expect(buttonsVisibility).toEqual({ showButtons: false });
    win.minimize();
    win.toggleMaximize();
    g.window.outerWidth = 1920;
    g.window.outerHeight = 1080;
    win.toggleMaximize();
    win.close();
    expect(calls).toHaveLength(4);
    expect(calls[0]).toMatchObject({ service: 'spotify.desktop.window_state_esperanto.proto.DesktopWindowState', method: 'SetWindowState' });
    expect(Array.from(calls[0].payload)).toEqual([8, 3]);
    expect(Array.from(calls[1].payload)).toEqual([8, 2]);
    expect(Array.from(calls[2].payload)).toEqual([8, 1]);
    expect(calls[3].method).toBe('CloseWindow');
    expect(Array.from(calls[3].payload)).toEqual([]);

    const post = vi.fn(async () => ({}));
    const close = vi.fn();
    g.window = {
      ...g.window,
      Spicetify: { CosmosAsync: { post } },
      close
    };
    createWindowAdapter().close();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(post).toHaveBeenCalledWith('sp://desktop/v1/shutdown', {});
    expect(close).toHaveBeenCalled();
  });

  it('macOS window controls toggle native fullscreen, track events, and keep non-mac maximize commands', async () => {
    const calls: any[] = [];
    const windowListeners: Record<string, Array<() => void>> = {};
    const documentListeners: Record<string, Array<() => void>> = {};
    let fullscreenElement: any = null;
    let buttonsVisibility: any = null;
    const documentElement: any = {
      requestFullscreen: vi.fn(async () => {
        fullscreenElement = documentElement;
        for (const fn of documentListeners.fullscreenchange || []) fn();
      })
    };
    const doc: any = {
      get fullscreenElement() { return fullscreenElement; },
      documentElement,
      exitFullscreen: vi.fn(async () => {
        fullscreenElement = null;
        for (const fn of documentListeners.fullscreenchange || []) fn();
      }),
      addEventListener: (name: string, fn: () => void) => {
        (documentListeners[name] ||= []).push(fn);
      },
      removeEventListener: () => {}
    };
    g.document = doc;
    const sp = {
      Platform: {
        PlatformData: { app_platform: 'darwin' },
        ControlMessageAPI: {
          _updateUiClient: {
            transport: {
              callSingle: async (message: any) => { calls.push(message); }
            },
            setButtonsVisibility: (arg: any) => { buttonsVisibility = arg; }
          }
        }
      }
    };
    g.window = {
      Spicetify: sp,
      outerWidth: 1200,
      outerHeight: 800,
      screen: { availWidth: 1440, availHeight: 900 },
      addEventListener: (name: string, fn: () => void) => {
        (windowListeners[name] ||= []).push(fn);
      },
      removeEventListener: () => {},
      close: vi.fn(),
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
      localStorage: { getItem: () => null, setItem: () => {}, removeItem: () => {} }
    };

    const win = createWindowAdapter();
    const states: Array<{ isMaximized: boolean; isFullScreen: boolean }> = [];
    win.subscribe((state) => states.push(state));
    expect(buttonsVisibility).toEqual({ showButtons: false });
    expect(win.isMaximized()).toBe(false);
    expect(win.isFullScreen()).toBe(false);
    expect(windowControlLabel({ isMaximized: false, isFullScreen: false })).toBe('Maximize');
    expect(windowControlShowsRestore({ isMaximized: false, isFullScreen: false })).toBe(false);

    win.toggleMaximize();
    expect(documentElement.requestFullscreen).toHaveBeenCalledTimes(1);
    expect(calls).toHaveLength(0);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(win.isFullScreen()).toBe(true);
    expect(states[states.length - 1]).toEqual({ isMaximized: false, isFullScreen: true });
    expect(windowControlLabel(states[states.length - 1])).toBe('Exit fullscreen');
    expect(windowControlShowsRestore(states[states.length - 1])).toBe(true);

    win.toggleMaximize();
    expect(doc.exitFullscreen).toHaveBeenCalledTimes(1);
    expect(calls).toHaveLength(0);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(win.isFullScreen()).toBe(false);
    expect(states[states.length - 1]).toEqual({ isMaximized: false, isFullScreen: false });
    expect(windowControlLabel(states[states.length - 1])).toBe('Maximize');
    expect(windowControlShowsRestore(states[states.length - 1])).toBe(false);

    fullscreenElement = documentElement;
    for (const fn of documentListeners.fullscreenchange || []) fn();
    expect(win.isFullScreen()).toBe(true);
    expect(states[states.length - 1]).toEqual({ isMaximized: false, isFullScreen: true });
    fullscreenElement = null;
    for (const fn of documentListeners.fullscreenchange || []) fn();
    expect(win.isFullScreen()).toBe(false);

    g.window.outerWidth = 1440;
    g.window.outerHeight = 900;
    for (const fn of windowListeners.resize || []) fn();
    expect(win.isMaximized()).toBe(true);
    expect(states[states.length - 1]).toEqual({ isMaximized: true, isFullScreen: false });
    expect(windowControlLabel(states[states.length - 1])).toBe('Restore');
    expect(windowControlShowsRestore(states[states.length - 1])).toBe(true);

    const source = sourceFile('../src/spicetify/window.ts');
    expect(source).toContain('requestFullscreen');
    expect(source).toContain('webkitRequestFullscreen');
    expect(source).toContain('exitFullscreen');
    expect(source).toContain('webkitfullscreenchange');
    expect(source).toContain('darwin');
  });

  it('window controls match the capsule, icon sizes, hover states, and placement', () => {
    const css = sourceFile('../src/ui/tokens.css');
    const component = sourceFile('../src/app/WindowControls.tsx');
    const frame = sourceFile('../src/app/AppFrame.tsx');
    const fullscreen = sourceFile('../src/scenes/FullscreenPlayer.tsx');
    expect(css).toMatch(/\.sp-window-controls-capsule\s*\{[^}]*height:\s*32px[^}]*padding:\s*0 3px/);
    expect(css).toMatch(/\.sp-window-controls-capsule\s*\{[^}]*gap:\s*2px/);
    expect(css).toMatch(/\.sp-window-control-btn\s*\{[^}]*width:\s*26px;[^}]*height:\s*26px/);
    expect(css).toMatch(/\.sp-window-control-btn\s*\{[^}]*opacity:\s*0\.7/);
    expect(css).toMatch(/\.sp-window-control-btn:hover\s*\{[^}]*opacity:\s*1/);
    expect(css).toMatch(/\.sp-window-control-btn:active\s*\{[^}]*scale\(0\.95\)/);
    expect(css).toMatch(/\.sp-window-control-close:hover\s*\{[^}]*#E81123/);
    expect(component).toContain("from '@phosphor-icons/react'");
    expect(component).toContain('size={14}');
    expect(component).not.toContain('<svg');
    expect(component).toContain('windowControlLabel(state)');
    expect(component).toContain('windowControlShowsRestore(state)');
    expect(frame).toContain('<WindowControls />');
    expect(fullscreen).toContain('WindowControlsNotch');
  });

  it('uses Phosphor icons throughout the app and keeps only brand and illustration SVGs', () => {
    const iconSources = [
      sourceFile('../src/ui/icons.tsx'),
      sourceFile('../src/ui/playerMorphIcons.tsx'),
      sourceFile('../src/app/WindowControls.tsx'),
      sourceFile('../src/app/MiniPlayer.tsx'),
      sourceFile('../src/scenes/FullscreenPlayer.tsx'),
      sourceFile('../src/scenes/HomeScene.tsx'),
      sourceFile('../src/ui/primitives/display.tsx')
    ];
    for (const source of iconSources) {
      expect(source).not.toMatch(/@solar-icons|@mingcute|lucide-react|react-icons|morphicons/);
    }
    expect(sourceFile('../src/ui/icons.tsx')).toContain("from '@phosphor-icons/react'");
    expect(sourceFile('../src/ui/playerMorphIcons.tsx')).toContain("from '@phosphor-icons/react'");
    expect(sourceFile('../src/ui/playerMorphIcons.tsx')).toContain('AnimatePresence');
    const pkg = JSON.parse(sourceFile('../package.json'));
    expect(pkg.dependencies['@phosphor-icons/react']).toBeTruthy();
    for (const removed of ['@solar-icons/react', '@mingcute/react', 'lucide-react', 'react-icons', 'morphicons']) {
      expect(pkg.dependencies[removed]).toBeUndefined();
    }
  });

  it('installers bootstrap Spicetify and disable Spotify automatic updates without breaking uninstall', () => {
    const sh = sourceFile('../site/install.sh');
    const ps = sourceFile('../site/install.ps1');
    expect(sh).toContain('https://raw.githubusercontent.com/spicetify/cli/main/install.sh');
    expect(sh).toContain('$HOME/.spicetify/spicetify');
    expect(sh).toContain('spicetify spotify-updates block');
    expect(sh).toContain('Spotify automatic updates were left unchanged');
    expect(sh).not.toContain('Spicetify CLI was not found.\nSpline needs');
    expect(ps).toContain('https://raw.githubusercontent.com/spicetify/cli/main/install.ps1');
    expect(ps).toContain('spicetify\\spicetify.exe');
    expect(ps).toContain('spotify-updates block');
    expect(ps).toContain('-NonInteractive');
    expect(ps).toContain('Spotify automatic updates were left unchanged');
  });

  it('uses cobalt as the default accent, migrates old accent ids, and keeps every accent option', () => {
    expect(DEFAULT_SETTINGS.accent).toBe('cobalt');
    expect(migrateSettings({ accent: 'pistachio' } as any).accent).toBe('cobalt');
    expect(migrateSettings({ accent: 'cobalt' }).accent).toBe('cobalt');
    expect(migrateSettings({ accent: 'red' }).accent).toBe('red');
    expect(migrateSettings({ accent: 'sky' }).accent).toBe('sky');
    expect(migrateSettings({ accent: 'amber' }).accent).toBe('amber');
    expect(migrateSettings({ accent: 'violet' }).accent).toBe('violet');
    const settings = sourceFile('../src/overlays/SettingsModal.tsx');
    expect(settings).toContain("id: 'cobalt'");
    expect(settings).toContain("id: 'red'");
    expect(settings).toContain("id: 'sky'");
    expect(settings).toContain("id: 'amber'");
    expect(settings).toContain("id: 'violet'");
    expect(settings).not.toContain('pistachio');
  });

  it('uses the new Spline app, theme, and site palettes without old green tokens', () => {
    const tokens = sourceFile('../src/ui/tokens.css');
    const site = sourceFile('../site/styles.css');
    const colorIni = sourceFile('../theme/color.ini');
    for (const value of ['#090c14', '#0e131f', '#151c2d', '#1a2235', '#f4f7ff', '#9dbbff', '#e6ebf5', '#f4f7fc', '#0f1524', '#3157ff']) {
      expect(tokens).toContain(value);
    }
    expect(tokens).not.toContain('#dcf4ca');
    expect(tokens).not.toContain('#c4e8a8');
    expect(tokens).not.toContain('#86b864');
    expect(site).toContain('--signal: #3157ff');
    expect(site).toContain('--paper: #e7ecf5');
    expect(site).toContain('--ink: #101522');
    expect(site).toContain('--registration: #f25c33');
    expect(site).not.toMatch(/pistachio|vellum|vermilion/i);
    expect(colorIni).toContain('button             = 9dbbff');
    expect(colorIni).toContain('button             = 3157ff');
    expect(colorIni).not.toContain('dcf4ca');
  });

  it('uses the Spotify logo mark across app, site assets, and favicon', () => {
    const assets = sourceFile('../src/assets.ts');
    expect(assets).toContain('M12 0C5.4 0 0 5.4 0 12');
    for (const file of ['../site/assets/spline-logo.svg', '../site/assets/spline-logo-reverse.svg', '../site/assets/spline-mark.svg', '../site/favicon.svg']) {
      const svg = sourceFile(file);
      expect(svg).toContain('M12 0C5.4 0 0 5.4 0 12');
    }
    const logo = sourceFile('../site/assets/spline-logo.svg');
    expect(logo).toContain('#3157ff');
    expect(logo).toContain('#101522');
    const app = sourceFile('../src/effects/DailyMixCover.tsx');
    expect(app).toContain('LOGO_PATH');
    expect(app).not.toContain('reference');
  });

  it('uses My Blend naming, a sliders settings icon, and filled skip icons', () => {
    const home = sourceFile('../src/scenes/HomeScene.tsx');
    const dialogs = sourceFile('../src/overlays/DialogHost.tsx');
    const fixtures = sourceFile('../src/harness/fixtures.ts');
    const homeAdapter = sourceFile('../src/spicetify/home.ts');
    for (const source of [home, dialogs, fixtures, homeAdapter]) {
      expect(source).not.toMatch(/Play mix|Mix settings|Spotify radio/i);
    }
    expect(home).toContain('SlidersHorizontal');
    expect(home).not.toContain('GearSix');
    expect(home).toContain("heroTitle2 = 'Blend'");
    expect(dialogs).toContain('Blend settings');
    expect(fixtures).toContain("blendTitle: 'Your\\nBlend'");
    const icons = sourceFile('../src/ui/icons.tsx');
    expect(icons).toMatch(/prev: phosphor\(SkipBack, 'fill'\)/);
    expect(icons).toMatch(/next: phosphor\(SkipForward, 'fill'\)/);
    const mini = sourceFile('../src/app/MiniPlayer.tsx');
    const fullscreen = sourceFile('../src/scenes/FullscreenPlayer.tsx');
    expect(mini).toContain('<SkipBack size={20} weight="fill" />');
    expect(mini).toContain('<SkipForward size={20} weight="fill" />');
    expect(fullscreen).toContain('<SkipBack size={22} weight="fill" />');
    expect(fullscreen).toContain('<SkipForward size={22} weight="fill" />');
  });

  it('ships original effects and components with the same contracts', () => {
    const ribbons = sourceFile('../src/effects/PrismRibbons.tsx');
    expect(ribbons).toContain('RIBBON_COUNT');
    expect(ribbons).toContain('new Path2D()');
    expect(ribbons).toContain('Math.min(window.devicePixelRatio || 1, 2)');
    expect(ribbons).toContain('prefers-reduced-motion: reduce');
    expect(ribbons).toContain('IntersectionObserver');
    expect(ribbons).not.toMatch(/Bayer|dot-matrix/i);
    const veil = sourceFile('../src/effects/veilEngine.ts');
    expect(veil).toContain('VEIL_FRAGMENT_SOURCE');
    expect(veil).toContain('WORK_TEXTURE_SIZE');
    expect(veil).not.toMatch(/kawase/i);
    const veilWrap = sourceFile('../src/effects/CoverVeil.tsx');
    expect(veilWrap).toContain('VEIL_RENDER_SCALE = 0.5');
    expect(veilWrap).toContain('IntersectionObserver');
    expect(veilWrap).toContain('prefers-reduced-motion: reduce');
    const mix = sourceFile('../src/effects/DailyMixCover.tsx');
    expect(mix).toContain('drawTileMosaic');
    expect(mix).not.toMatch(/BAYER|DITHER_CELL|bayer/i);
    expect(mix).toContain('labelType');
    const display = sourceFile('../src/ui/primitives/display.tsx');
    expect(display).toContain('radius: 9');
    expect(display).toContain('flare: 14');
    expect(display).toContain('control: 0.55228475');
    expect(display).not.toMatch(/NOTCH_RADIUS|NOTCH_FLARE|KAPPA/);
    const extract = sourceFile('../src/effects/colorExtract.ts');
    expect(extract).toContain('WeakMap');
    expect(extract).toContain('buildHueClusters');
    expect(extract).toContain('extractBannerRgb');
    expect(extract).toContain('useBannerColors');
    expect(() => sourceFile('../src/effects/PrismRibbons.tsx')).not.toThrow();
  });

  it('drops bundled SF Pro and uses the system UI stack with OFL fonts', () => {
    expect(() => sourceFile('../src/assets/fonts/SF-Pro.woff2')).toThrow();
    expect(() => sourceFile('../site/assets/fonts/SF-Pro.woff2')).toThrow();
    const tokens = sourceFile('../src/ui/tokens.css');
    expect(tokens).toContain('Roboto Flex');
    expect(tokens).toContain('Montserrat');
    expect(tokens).not.toContain('SF Pro');
    expect(tokens).toContain('-apple-system');
    const site = sourceFile('../site/styles.css');
    expect(site).not.toContain('SF Pro');
    expect(site).toContain('--font-body: -apple-system');
    expect(sourceFile('../LICENSES/OFL-1.1.txt')).toContain('SIL OPEN FONT LICENSE');
    expect(sourceFile('../LICENSES/RobotoFlex.txt')).toContain('Roboto Flex');
    expect(sourceFile('../LICENSES/Montserrat.txt')).toContain('Montserrat');
  });

  it('keeps public docs, site copy, manifest, and installers free of old identity wording', () => {
    const publicFiles = [
      '../README.md',
      '../PLAN.md',
      '../PRODUCT.md',
      '../DESIGN.md',
      '../docs/COMPATIBILITY.md',
      '../docs/INVENTORY.md',
      '../docs/MOTION.md',
      '../docs/parity-ledger.md',
      '../site/index.html',
      '../site/INSTALL.md',
      '../site/install.sh',
      '../site/install.ps1',
      '../src/main.ts',
      '../src/overlays/ProfileModal.tsx',
      '../theme/user.css',
      '../src/ui/tokens.css',
      '../scripts/build-extension.mjs',
      '../scripts/install-local.mjs'
    ];
    const forbidden = [/\breplica\b/i, /pistachio/i, /SF Pro/i, /jsxDEV/];
    for (const file of publicFiles) {
      const text = sourceFile(file);
      for (const pattern of forbidden) {
        expect(pattern.test(text), `${file} matches ${pattern}`).toBe(false);
      }
    }
    const build = sourceFile('../scripts/build-extension.mjs');
    expect(build).not.toContain('baseline:');
    expect(build).not.toContain('jsxDEV(');
    const siteHtml = sourceFile('../site/index.html');
    expect(siteHtml).not.toContain('Baseline');
    expect(siteHtml).toContain('My Blend');
    expect(siteHtml).toContain('The Spline interface');
  });
});
