import { useMemo } from 'react';
import { useAdapters, usePlayerState, useRuntime } from './context';
import { useApp } from '../stores/app';
import type { Album, Artist, MenuItem, Playlist, SearchItem, Track } from '../model/types';

export function useEntityActions() {
  const adapters = useAdapters();
  const runtime = useRuntime();
  const playerState = usePlayerState();
  return useMemo(() => {
    const store = () => useApp.getState();
    const toast = (title: string, description?: string, tone?: 'neutral' | 'success' | 'error' | 'warning', actionLabel?: string, onAction?: () => void) =>
      store().pushToast({ title, description, tone, actionLabel, onAction });

    const openExternal = (uri: string) => {
      const id = uri.split(':').pop();
      const kind = uri.split(':')[1];
      const url = kind === 'track' || kind === 'album' || kind === 'artist' || kind === 'playlist'
        ? `https://open.spotify.com/${kind}/${id}`
        : uri;
      adapters.platform.openExternal(url);
    };

    const copyLink = async (uri: string) => {
      const id = uri.split(':').pop();
      const kind = uri.split(':')[1] || 'track';
      const url = `https://open.spotify.com/${kind}/${id}`;
      try {
        await adapters.platform.copyText(url);
        toast('Link copied', url, 'success');
      } catch {
        toast('Could not copy link', undefined, 'error');
      }
    };

    const playTrack = (track: Track, contextUri?: string) => {
      try {
        const ctx = contextUri ?? (store().settings.defaultContext === 'album' && track.album?.uri ? track.album.uri : undefined);
        adapters.player.playUri(track.uri, ctx);
      } catch (e: any) {
        toast('Could not play track', e?.message, 'error');
      }
    };

    const setLiked = (track: Track, liked: boolean, onDone?: (liked: boolean) => void) => {
      try {
        const op = liked ? adapters.library.saveTrack(track) : adapters.library.removeTrack(track);
        Promise.resolve(op).then(() => {
          onDone?.(liked);
        }).catch(() => {
          toast(liked ? 'Could not save track' : 'Could not remove track', undefined, 'error');
        });
      } catch {
        toast('Could not update library', undefined, 'error');
      }
    };

    const toggleLike = (track: Track) => {
      const liked = adapters.library.isSaved(track.uri);
      setLiked(track, !liked);
    };

    const addToQueue = (track: Track, position: 'next' | 'end' = 'end') => {
      try {
        adapters.queue.add(track, position);
        toast(position === 'next' ? 'Added to queue next' : 'Added to queue', track.name, 'success');
      } catch {
        toast('Could not add to queue', undefined, 'error');
      }
    };

    const removeQueueItem = (queueId: string, track: Track, index: number) => {
      const q = adapters.queue.getState();
      try {
        adapters.queue.remove(queueId);
        const canUndo = q.canUndoRemove && typeof adapters.queue.undoRemove === 'function';
        if (canUndo) {
          store().pushToast({
            title: `Removed ${track.name}`,
            description: 'From the queue',
            actionLabel: 'Undo',
            duration: 7000,
            onAction: () => {
              const restored = adapters.queue.undoRemove?.({ queueId, track, index });
              if (restored) toast('Restored to queue', track.name, 'success');
              else toast('Could not restore track', undefined, 'error');
            }
          });
        } else {
          store().pushToast({
            title: `Removed ${track.name}`,
            description: 'From the queue',
            duration: 5000
          });
        }
      } catch {
        toast('Could not remove from queue', undefined, 'error');
      }
    };

    const openShare = (uri: string, name: string, type = 'track') => {
      store().openDialog({ type: 'share', payload: { uri, name, entityType: type } });
    };

    const openAddToPlaylist = (tracks: Track[]) => {
      if (!tracks.length) return;
      store().openDialog({ type: 'add-to-playlist', payload: { tracks } });
    };

    const openCreatePlaylist = () => {
      store().openDialog({ type: 'create-playlist' });
    };

    const openEditPlaylist = (playlist: Playlist) => {
      store().openDialog({ type: 'edit-playlist', payload: { playlist } });
    };

    const goArtist = (id: string) => {
      if (!id) return;
      store().navigate({ name: 'artist', id });
    };

    const goAlbum = (id: string) => {
      if (!id) return;
      store().navigate({ name: 'album', id });
    };

    const goPlaylist = (id: string) => {
      store().navigate({ name: 'playlist', id });
    };

    const trackMenu = (track: Track, opts: { playlistId?: string; playlistTrackIndex?: number; onRemove?: () => void; liked?: boolean; onLikeChange?: (liked: boolean) => void } = {}): MenuItem[] => {
      const liked = opts.liked ?? (adapters.library.isSaved(track.uri) || track.isLiked === true);
      const items: MenuItem[] = [
        { id: 'play', label: 'Play', icon: 'play', onSelect: () => playTrack(track) },
        { id: 'play-next', label: 'Play next', icon: 'listPlus', onSelect: () => addToQueue(track, 'next') },
        { id: 'queue', label: 'Add to queue', icon: 'queue', onSelect: () => addToQueue(track, 'end') },
        { id: 'like', label: liked ? 'Remove from Liked Songs' : 'Save to Liked Songs', icon: 'heart', onSelect: () => setLiked(track, !liked, opts.onLikeChange) },
        { id: 'playlist', label: 'Add to playlist', icon: 'plusCircle', separatorBefore: true, onSelect: () => openAddToPlaylist([track]) },
        {
          id: 'artist',
          label: 'Go to artist',
          icon: 'user',
          onSelect: () => {
            const a = track.artists[0];
            if (a?.id) goArtist(a.id);
            else toast('Artist is not available', undefined, 'warning');
          }
        },
        {
          id: 'album',
          label: 'Go to album',
          icon: 'disc',
          onSelect: () => {
            if (track.album?.id) goAlbum(track.album.id);
            else toast('Album is not available', undefined, 'warning');
          }
        },
        { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(track.uri) },
        { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(track.uri, track.name, 'track') },
        { id: 'stats', label: 'Stats for nerds', icon: 'info', onSelect: () => store().openDialog({ type: 'stats-nerds' }) }
      ];
      if (opts.onRemove) {
        items.push({
          id: 'remove-playlist',
          label: 'Remove from this playlist',
          icon: 'listX',
          danger: true,
          separatorBefore: true,
          onSelect: opts.onRemove
        });
      }
      if (track.isLocal) {
        items.splice(3, 1);
      }
      return items;
    };

    const openTrackMenu = (track: Track, opts?: { playlistId?: string; onRemove?: () => void; liked?: boolean; onLikeChange?: (liked: boolean) => void }, pos?: { x: number; y: number }) => {
      const items = trackMenu(track, opts);
      store().openContextMenu({ x: pos?.x ?? window.innerWidth / 2, y: pos?.y ?? window.innerHeight / 2, items });
    };

    const albumMenu = (album: Album): MenuItem[] => {
      const liked = adapters.library.isSaved(album.uri);
      return [
        { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(album.uri) },
        { id: 'queue', label: 'Add to queue', icon: 'queue', onSelect: () => toast('Album queued', album.name, 'success') },
        {
          id: 'save',
          label: liked ? 'Remove from library' : 'Save to library',
          icon: 'bookmark',
          onSelect: () => {
            if (!liked) {
              adapters.library.saveAlbum(album).then(() => toast('Saved to library', album.name, 'success')).catch(() => toast('Could not update library', undefined, 'error'));
            } else {
              store().openDialog({
                type: 'confirm',
                payload: {
                  title: `Remove "${album.name}" from library?`,
                  description: 'You can save it again from Spotify at any time.',
                  confirmLabel: 'Remove',
                  danger: true,
                  onConfirm: async () => {
                    await adapters.library.removeAlbum(album);
                    toast('Removed from library', album.name, 'success');
                  }
                }
              });
            }
          }
        },
        { id: 'artist', label: 'Go to artist', icon: 'user', separatorBefore: true, onSelect: () => album.artists[0]?.id && goArtist(album.artists[0].id) },
        { id: 'copy', label: 'Copy link', icon: 'link', onSelect: () => copyLink(album.uri) },
        { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(album.uri, album.name, 'album') },
        { id: 'pin', label: store().settings.pinned.includes(album.id) ? 'Unpin from sidebar' : 'Pin to sidebar', icon: 'pin', separatorBefore: true, onSelect: () => store().togglePinned(album.id) },
        { id: 'hide', label: 'Hide from sidebar', icon: 'hide', onSelect: () => store().hideSidebarItem(album.id) }
      ];
    };

    const openAlbumMenu = (album: Album, pos?: { x: number; y: number }) => {
      store().openContextMenu({ x: pos?.x ?? window.innerWidth / 2, y: pos?.y ?? window.innerHeight / 2, items: albumMenu(album) });
    };

    const playlistMenu = (playlist: Playlist): MenuItem[] => {
      const items: MenuItem[] = [
        { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(playlist.uri) },
        { id: 'queue', label: 'Add to queue', icon: 'queue', onSelect: () => toast('Playlist queued', playlist.name, 'success') },
        { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(playlist.uri) },
        { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(playlist.uri, playlist.name, 'playlist') },
        { id: 'pin', label: store().settings.pinned.includes(playlist.id) ? 'Unpin from sidebar' : 'Pin to sidebar', icon: 'pin', separatorBefore: true, onSelect: () => store().togglePinned(playlist.id) },
        { id: 'hide', label: 'Hide from sidebar', icon: 'hide', onSelect: () => store().hideSidebarItem(playlist.id) }
      ];
      if (playlist.isOwned) {
        items.push({ id: 'edit', label: 'Edit details', icon: 'edit', separatorBefore: true, onSelect: () => openEditPlaylist(playlist) });
        items.push({
          id: 'delete',
          label: 'Delete playlist',
          icon: 'trash',
          danger: true,
          onSelect: () => {
            store().openDialog({
              type: 'confirm',
              payload: {
                title: `Delete "${playlist.name}"?`,
                description: 'This removes the playlist from your Spotify library.',
                confirmLabel: 'Delete',
                danger: true,
                onConfirm: () => {
                  adapters.playlists.unsave(playlist.id).then(() => toast('Playlist removed', playlist.name, 'success')).catch(() => toast('Could not delete playlist', undefined, 'error'));
                }
              }
            });
          }
        });
      } else if (!playlist.isLiked) {
        items.push({
          id: 'save',
          label: 'Save to library',
          icon: 'bookmark',
          separatorBefore: true,
          onSelect: () => adapters.playlists.save(playlist.id).then(() => toast('Saved to library', playlist.name, 'success')).catch(() => toast('Could not save playlist', undefined, 'error'))
        });
      }
      return items;
    };

    const openPlaylistMenu = (playlist: Playlist, pos?: { x: number; y: number }) => {
      store().openContextMenu({ x: pos?.x ?? window.innerWidth / 2, y: pos?.y ?? window.innerHeight / 2, items: playlistMenu(playlist) });
    };

    const artistMenu = (artist: Artist): MenuItem[] => {
      const following = adapters.library.isSaved(artist.uri);
      return [
        { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(artist.uri) },
        {
          id: 'follow',
          label: following ? 'Unfollow artist' : 'Follow artist',
          icon: 'heart',
          onSelect: () => (following ? adapters.library.unfollowArtist(artist) : adapters.library.followArtist(artist)).catch(() => toast('Could not update library', undefined, 'error'))
        },
        { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(artist.uri) },
        { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(artist.uri, artist.name, 'artist') }
      ];
    };

    const openArtistMenu = (artist: Artist, pos?: { x: number; y: number }) => {
      store().openContextMenu({ x: pos?.x ?? window.innerWidth / 2, y: pos?.y ?? window.innerHeight / 2, items: artistMenu(artist) });
    };

    const searchItemMenu = (item: SearchItem): MenuItem[] => {
      if (item.type === 'track' && item.track) return trackMenu(item.track);
      if (item.type === 'album') {
        return [
          { id: 'open', label: 'Open album', icon: 'disc', onSelect: () => goAlbum(item.id) },
          { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(item.uri) },
          { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(item.uri) },
          { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(item.uri, item.title, 'album') }
        ];
      }
      if (item.type === 'artist') {
        return [
          { id: 'open', label: 'Open artist', icon: 'user', onSelect: () => goArtist(item.id) },
          { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(item.uri) },
          { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(item.uri) },
          { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(item.uri, item.title, 'artist') }
        ];
      }
      if (item.type === 'playlist') {
        return [
          { id: 'open', label: 'Open playlist', icon: 'list', onSelect: () => goPlaylist(item.id) },
          { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(item.uri) },
          { id: 'copy', label: 'Copy link', icon: 'link', separatorBefore: true, onSelect: () => copyLink(item.uri) },
          { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(item.uri, item.title, 'playlist') }
        ];
      }
      return [
        { id: 'copy', label: 'Copy link', icon: 'link', onSelect: () => copyLink(item.uri) },
        { id: 'share', label: 'Share', icon: 'share', onSelect: () => openShare(item.uri, item.title, item.type) }
      ];
    };

    const openSearchItemMenu = (item: SearchItem, pos?: { x: number; y: number }) => {
      store().openContextMenu({ x: pos?.x ?? window.innerWidth / 2, y: pos?.y ?? window.innerHeight / 2, items: searchItemMenu(item) });
    };

    const openItem = (item: SearchItem) => {
      if (item.type === 'track' && item.track) {
        playTrack(item.track, item.track.album?.uri);
      } else if (item.type === 'artist') goArtist(item.id);
      else if (item.type === 'album') goAlbum(item.id);
      else if (item.type === 'playlist') goPlaylist(item.id);
      else if (item.type === 'user') store().openDialog({ type: 'profile' });
    };

    return {
      toast, copyLink, openExternal, playTrack, setLiked, toggleLike, addToQueue, removeQueueItem,
      openShare, openAddToPlaylist, openCreatePlaylist, openEditPlaylist,
      goArtist, goAlbum, goPlaylist, trackMenu, openTrackMenu, albumMenu, openAlbumMenu,
      playlistMenu, openPlaylistMenu, artistMenu, openArtistMenu, searchItemMenu, openSearchItemMenu,
      openItem, runtime, playerState
    };
  }, [adapters, runtime, playerState]);
}
