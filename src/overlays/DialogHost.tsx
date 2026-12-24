import { useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, usePlayerState, useRuntime } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Dialog, Button, IconButton, Cover, Input, TextArea, EmptyState, Skeleton, Tooltip } from '../ui/primitives';
import { Icons } from '../ui/icons';
import { SettingsModal } from './SettingsModal';
import { ProfileModal } from './ProfileModal';
import { EASING, MOTIONS } from '../ui/motion';
import type { Artist, DialogState, Playlist, Track } from '../model/types';

function DialogHeader({ title, subtitle, onClose, disabled }: { title: string; subtitle?: string; onClose: () => void; disabled?: boolean }) {
  return (
    <div className="sp-dialog-header">
      <div>
        <div className="sp-dialog-title">{title}</div>
        {subtitle ? <div className="sp-dialog-subtitle">{subtitle}</div> : null}
      </div>
      <IconButton label="Close" size="sm" onClick={onClose} disabled={disabled}>
        <Icons.close size={18} />
      </IconButton>
    </div>
  );
}

function CreatePlaylistDialog({ open, payload, onClose }: { open: boolean; payload?: { tracks?: Track[] }; onClose: () => void }) {
  const adapters = useAdapters();
  const navigate = useApp((s) => s.navigate);
  const actions = useEntityActions();
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const tracks: Track[] = payload?.tracks || [];

  const submit = async () => {
    const trimmed = name.trim();
    if (!trimmed) { setError('Playlist name is required.'); return; }
    setBusy(true);
    try {
      const playlist = await adapters.playlists.create(trimmed, description.trim());
      if (tracks.length) await adapters.playlists.addTracks(playlist.id, tracks);
      actions.toast('Playlist created', trimmed, 'success');
      if (tracks.length) useApp.getState().closeAllDialogs();
      else {
        onClose();
        navigate({ name: 'playlist', id: playlist.id });
      }
    } catch (e: any) {
      setError(e?.message || 'Could not create playlist.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onClose={onClose} label="Create playlist" width={440}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Create playlist" subtitle={tracks.length ? `Add ${tracks.length} ${tracks.length === 1 ? 'track' : 'tracks'} to a new playlist.` : 'Give your new playlist a name.'} onClose={onClose} disabled={busy} />
        <div className="sp-form">
          <label className="sp-field">
            <span className="sp-field-label">Name</span>
            <Input value={name} onChange={(e) => { setName(e.target.value); if (error) setError(''); }} placeholder="My playlist" error={error} maxLength={120} data-autofocus autoFocus />
          </label>
          <label className="sp-field">
            <span className="sp-field-label">Description <span className="sp-field-optional">Optional</span></span>
            <TextArea value={description} onChange={(e) => setDescription(e.target.value)} placeholder="Add an optional description" rows={3} maxLength={400} />
          </label>
        </div>
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" onClick={submit} loading={busy} disabled={!name.trim()}>Create</Button>
        </div>
      </div>
    </Dialog>
  );
}

function EditPlaylistDialog({ open, playlist, onClose }: { open: boolean; playlist: Playlist; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const [name, setName] = useState(playlist.name);
  const [description, setDescription] = useState(playlist.description || '');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    if (!name.trim()) { setError('Playlist name is required.'); return; }
    setBusy(true);
    try {
      await adapters.playlists.updateDetails(playlist.id, { name: name.trim(), description: description.trim() });
      actions.toast('Playlist updated', name.trim(), 'success');
      window.dispatchEvent(new CustomEvent('spline:playlist-updated', { detail: { id: playlist.id, name: name.trim(), description: description.trim() } }));
      onClose();
    } catch (e: any) {
      setError(e?.message || 'Could not save playlist.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onClose={onClose} label="Edit playlist details" width={440}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Edit details" subtitle="Update the playlist name and description." onClose={onClose} disabled={busy} />
        <div className="sp-form">
          <label className="sp-field">
            <span className="sp-field-label">Name</span>
            <Input value={name} onChange={(e) => { setName(e.target.value); if (error) setError(''); }} error={error} maxLength={120} data-autofocus autoFocus />
          </label>
          <label className="sp-field">
            <span className="sp-field-label">Description</span>
            <TextArea value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={400} />
          </label>
        </div>
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" onClick={submit} loading={busy} disabled={!name.trim()}>Save</Button>
        </div>
      </div>
    </Dialog>
  );
}

function AddToPlaylistDialog({ open, tracks, onClose }: { open: boolean; tracks: Track[]; onClose: () => void }) {
  const adapters = useAdapters();
  const library = useAdapters().library.getState();
  const actions = useEntityActions();
  const openDialog = useApp((s) => s.openDialog);
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const playlists = library.playlists;

  useEffect(() => {
    const unsub = adapters.library.subscribe(() => {});
    return unsub;
  }, [adapters]);

  const filtered = useMemo(() => playlists.filter((p) => p.name.toLowerCase().includes(query.trim().toLowerCase())), [playlists, query]);

  const toggle = (id: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  };

  const submit = async () => {
    if (!selected.size) return;
    setBusy(true);
    setError('');
    try {
      for (const id of selected) {
        const pl = playlists.find((p) => p.id === id);
        if (pl) await adapters.playlists.addTracks(id, tracks);
      }
      const first = playlists.find((p) => selected.has(p.id));
      actions.toast('Added to playlist', `${tracks.length} ${tracks.length === 1 ? 'track' : 'tracks'}${first ? ` · ${first.name}` : ''}`, 'success');
      onClose();
    } catch (e: any) {
      setError(e?.message || 'Could not add tracks to the playlist.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onClose={onClose} label="Add to playlist" width={460}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Add to playlist" subtitle={`Add ${tracks.length} ${tracks.length === 1 ? 'track' : 'tracks'} to your playlists.`} onClose={onClose} disabled={busy} />
        <div className="sp-add-pl-top">
          <Input icon={<Icons.search size={15} />} placeholder="Search playlists" value={query} onChange={(e) => setQuery(e.target.value)} clearable onClear={() => setQuery('')} data-autofocus autoFocus aria-label="Search playlists" />
          <Button
            variant="secondary"
            size="sm"
            icon={<Icons.plus size={14} />}
            onClick={() => openDialog({ type: 'create-playlist', payload: { tracks } })}
          >
            New playlist
          </Button>
        </div>
        <div className="sp-add-pl-list" role="listbox" aria-multiselectable="true">
          {filtered.length === 0 ? (
            <EmptyState icon="list" title={query.trim() ? 'No playlists match' : 'No playlists yet'} description={query.trim() ? 'Try a different name.' : 'Create a playlist to add tracks.'} />
          ) : filtered.map((p) => {
            const isSel = selected.has(p.id);
            return (
              <button
                key={p.id}
                type="button"
                role="option"
                aria-selected={isSel}
                className={`sp-add-pl-row ${isSel ? 'is-selected' : ''}`}
                onClick={() => toggle(p.id)}
              >
                <Cover src={p.cover} size={44} radius={6} />
                <div className="sp-add-pl-text">
                  <div className="sp-add-pl-name">{p.name}</div>
                  <div className="sp-add-pl-sub">{p.trackCount} {p.trackCount === 1 ? 'track' : 'tracks'}</div>
                </div>
                <span className={`sp-checkbox ${isSel ? 'is-checked' : ''}`}>{isSel ? <Icons.check size={14} /> : null}</span>
              </button>
            );
          })}
        </div>
        {error ? <div className="sp-form-error">{error}</div> : null}
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" onClick={submit} loading={busy} disabled={!selected.size}>Add</Button>
        </div>
      </div>
    </Dialog>
  );
}

function ConfirmDialog({ open, payload, onClose }: { open: boolean; payload: any; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const run = async () => {
    setBusy(true);
    try {
      await payload.onConfirm?.();
      onClose();
    } catch (e: any) {
      setError(e?.message || 'The action could not be completed.');
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onClose={onClose} label={payload.title || 'Confirm'} width={400}>
      <div className="sp-dialog-pad">
        <DialogHeader title={payload.title || 'Are you sure?'} onClose={onClose} disabled={busy} />
        {payload.description ? <p className="sp-confirm-desc">{payload.description}</p> : null}
        {error ? <div className="sp-form-error">{error}</div> : null}
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant={payload.danger ? 'danger' : 'primary'} onClick={run} loading={busy}>{payload.confirmLabel || 'Confirm'}</Button>
        </div>
      </div>
    </Dialog>
  );
}

function ShareDialog({ open, payload, onClose }: { open: boolean; payload: { uri: string; name: string; entityType?: string }; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const [copied, setCopied] = useState(false);
  const parts = payload.uri.split(':');
  const type = parts[1] || payload.entityType || 'track';
  const id = parts[parts.length - 1];
  const url = `https://open.spotify.com/${type}/${id}`;
  const copy = async () => {
    try {
      await adapters.platform.copyText(url);
      setCopied(true);
      actions.toast('Link copied', url, 'success');
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      actions.toast('Could not copy link', undefined, 'error');
    }
  };
  return (
    <Dialog open={open} onClose={onClose} label="Share" width={420}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Share" subtitle={payload.name} onClose={onClose} />
        <div className="sp-share-preview">
          <Icons.link size={18} />
          <span className="sp-share-url">{url}</span>
        </div>
        <div className="sp-dialog-actions sp-share-actions">
          <Button variant="secondary" icon={<Icons.external size={15} />} onClick={() => adapters.platform.openExternal(url)}>Open in Spotify</Button>
          <Button variant="primary" icon={copied ? <Icons.check size={15} /> : <Icons.copy size={15} />} onClick={copy}>{copied ? 'Copied' : 'Copy link'}</Button>
        </div>
      </div>
    </Dialog>
  );
}

function ArtistAboutDialog({ open, artist, onClose }: { open: boolean; artist: Artist; onClose: () => void }) {
  const adapters = useAdapters();
  return (
    <Dialog open={open} onClose={onClose} label="About artist" width={520}>
      <div className="sp-dialog-pad">
        <DialogHeader title={`About ${artist.name}`} onClose={onClose} />
        <div className="sp-about-artist">
          <Cover src={artist.cover} size="100%" radius={10} className="sp-about-artist-cover" />
          <div className="sp-about-artist-meta">
            {artist.monthlyListeners != null ? <div>Monthly listeners: {artist.monthlyListeners.toLocaleString()}</div> : null}
            {artist.followers != null ? <div>Followers: {artist.followers.toLocaleString()}</div> : null}
            {artist.genres?.length ? <div>Genres: {artist.genres.join(', ')}</div> : null}
          </div>
          <p className="sp-about-bio">{artist.bio || 'No biography available for this artist.'}</p>
          <div className="sp-about-links">
            <Button variant="secondary" size="sm" icon={<Icons.external size={14} />} onClick={() => adapters.platform.openExternal(`https://open.spotify.com/artist/${artist.id}`)}>Open in Spotify</Button>
          </div>
        </div>
      </div>
    </Dialog>
  );
}

function BlendSettingsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const [choices, setChoices] = useState<{ id: string; label: string }[] | null>(null);
  const [loadError, setLoadError] = useState(false);
  const [selected, setSelected] = useState(() => adapters.platform.getStorage<string>('spline:blendSource:v1', ''));
  const [discovery, setDiscovery] = useState<'familiar' | 'balanced' | 'new'>(() => adapters.platform.getStorage<'familiar' | 'balanced' | 'new'>('spline:blendDiscovery:v1', 'balanced'));
  const [applying, setApplying] = useState(false);
  const [status, setStatus] = useState('');
  const [applyingError, setApplyingError] = useState('');

  useEffect(() => {
    let alive = true;
    setChoices(null);
    setLoadError(false);
    adapters.home.getHome().then((h) => {
      if (!alive) return;
      setChoices(h.sourceChoices);
      setSelected((cur) => (h.sourceChoices.some((c) => c.id === cur) ? cur : h.sourceChoices[0]?.id || ''));
    }).catch(() => { if (alive) { setLoadError(true); setChoices([]); } });
    return () => { alive = false; };
  }, [adapters]);

  const apply = async () => {
    if (!selected || applying) return;
    setApplying(true);
    setApplyingError('');
    adapters.platform.setStorage('spline:blendSource:v1', selected);
    adapters.platform.setStorage('spline:blendDiscovery:v1', discovery);
    try {
      const res = await adapters.home.startBlend(selected);
      if (res.started) {
        actions.toast('Blend started', 'Playing from a Spotify source', 'success');
        onClose();
      } else {
        setApplyingError(res.message || 'Could not start this blend source.');
        setApplying(false);
      }
    } catch (e: any) {
      setApplyingError(e?.message || 'Could not start this blend source.');
      setApplying(false);
    }
  };

  return (
    <Dialog open={open} onClose={onClose} label="Blend settings" width={440} closeOnBackdrop={!applying}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Blend settings" subtitle="Pick a Spotify source for your hero blend." onClose={onClose} disabled={applying} />
        <div className="sp-blend-settings">
          <div className="sp-field-label">Source</div>
          {choices === null ? (
            <div className="sp-blend-chips">
              {Array.from({ length: 3 }).map((_, i) => <Skeleton key={i} width={116} height={36} radius={999} />)}
            </div>
          ) : loadError || choices.length === 0 ? (
            <div className="sp-blend-status sp-blend-status-error">
              <Icons.alert size={16} />
              <span>{loadError ? 'Could not load Spotify sources.' : 'No sources are available for this account.'}</span>
            </div>
          ) : (
            <>
              <div className="sp-blend-chips" role="radiogroup" aria-label="Blend source">
                {choices.map((c) => (
                  <button
                    key={c.id}
                    type="button"
                    role="radio"
                    aria-checked={selected === c.id}
                    className={`sp-blend-chip ${selected === c.id ? 'is-active' : ''}`}
                    onClick={() => { setSelected(c.id); setApplyingError(''); }}
                  >
                    <Icons.radio size={15} />
                    <span>{c.label}</span>
                  </button>
                ))}
              </div>
              <div className="sp-blend-status">
                <Icons.check size={15} />
                <span>{selected ? `Spotify blend from ${choices.find((c) => c.id === selected)?.label || 'selected source'}` : 'Select a source to continue'}</span>
              </div>
            </>
          )}
          <div className="sp-field-label" style={{ marginTop: 18 }}>Discovery</div>
          <div className="sp-discovery" role="tablist" aria-label="Discovery">
            {(['familiar', 'balanced', 'new'] as const).map((d) => (
              <button
                key={d}
                type="button"
                role="tab"
                aria-selected={discovery === d}
                className={`sp-discovery-item ${discovery === d ? 'is-active' : ''}`}
                onClick={() => setDiscovery(d)}
              >
                {discovery === d && <motion.span layoutId="discovery-highlight" className="sp-discovery-highlight" transition={{ duration: MOTIONS.discoveryHighlight.duration / 1000, ease: EASING.snap }} />}
                <span>{d === 'familiar' ? 'Familiar' : d === 'balanced' ? 'Balanced' : 'New'}</span>
              </button>
            ))}
          </div>
          <div className="sp-discovery-help">Discovery depth is saved as a preference. Spotify controls the actual recommendations.</div>
          {applyingError ? <div className="sp-form-error">{applyingError}</div> : null}
        </div>
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={applying}>Cancel</Button>
          <Button variant="primary" onClick={apply} loading={applying} disabled={!selected || choices === null}>
            {applying ? 'Starting' : 'Play blend'}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

function ReportLyricsDialog({ open, payload, onClose }: { open: boolean; payload: { track: Track; provider?: string; lyricsType?: string }; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const providers = adapters.lyrics.getProviders();
  const [provider, setProvider] = useState(payload.provider || providers[0]?.id || 'spotify');
  const [issue, setIssue] = useState('timing');
  const [description, setDescription] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const submit = async () => {
    setBusy(true);
    setError('');
    try {
      if (typeof adapters.lyrics.reportLyrics === 'function') {
        await adapters.lyrics.reportLyrics({ trackUri: payload.track.uri, provider, issue, description: description.trim() });
        actions.toast('Report sent', 'Thanks for reporting this lyric issue.', 'success');
      } else {
        const debug = JSON.stringify({ track: payload.track.uri, name: payload.track.name, provider, lyricsType: payload.lyricsType, issue, description: description.trim(), platform: adapters.platform.getInfo() }, null, 2);
        await adapters.platform.copyText(debug);
        actions.toast('Report details copied', 'Spotify has no report endpoint. Paste the details to send feedback.', 'neutral');
      }
      onClose();
    } catch (e: any) {
      setError(e?.message || 'Could not send the report.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onClose={onClose} label="Report lyrics" width={440}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Report lyrics" subtitle={payload.track.name} onClose={onClose} disabled={busy} />
        <div className="sp-form">
          {providers.length > 1 ? (
            <label className="sp-field">
              <span className="sp-field-label">Provider</span>
              <select className="sp-input" value={provider} onChange={(e) => setProvider(e.target.value)}>
                {providers.map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
              </select>
            </label>
          ) : null}
          <label className="sp-field">
            <span className="sp-field-label">Issue</span>
            <select className="sp-input" value={issue} onChange={(e) => setIssue(e.target.value)}>
              <option value="timing">Timing is off</option>
              <option value="wrong">Lyrics are wrong</option>
              <option value="missing">Lyrics are missing</option>
              <option value="sync">Lines do not sync</option>
              <option value="other">Other</option>
            </select>
          </label>
          <label className="sp-field">
            <span className="sp-field-label">Description <span className="sp-field-optional">Optional</span></span>
            <TextArea value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={500} placeholder="What is wrong with these lyrics?" />
          </label>
          {error ? <div className="sp-form-error">{error}</div> : null}
        </div>
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" onClick={submit} loading={busy} icon={<Icons.send size={15} />}>{typeof adapters.lyrics.reportLyrics === 'function' ? 'Submit report' : 'Copy report details'}</Button>
        </div>
      </div>
    </Dialog>
  );
}

function StatsNerdsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const adapters = useAdapters();
  const player = usePlayerState();
  const runtime = useRuntime();
  const info = adapters.platform.getInfo();
  const track = player.track;
  const progress = Math.round(runtime.clock.getProgress());
  const rows: [string, string][] = [
    ['Track', track ? `${track.name} — ${track.artists.map((a) => a.name).join(', ')}` : 'Nothing playing'],
    ['Track URI', track?.uri || '—'],
    ['Album URI', track?.album?.uri || '—'],
    ['Duration', track ? `${track.durationMs} ms` : '—'],
    ['Progress', `${progress} ms`],
    ['State', player.loading ? 'Loading' : player.buffering ? 'Buffering' : player.paused ? 'Paused' : 'Playing'],
    ['Context', player.context ? `${player.context.name} (${player.context.type})` : 'None'],
    ['Shuffle', player.shuffle ? 'On' : 'Off'],
    ['Repeat', player.repeat],
    ['Volume', `${Math.round(player.volume * 100)}%${player.muted ? ' (muted)' : ''}`],
    ['Local track', track ? (track.isLocal ? 'Yes' : 'No') : '—'],
    ['Explicit', track ? (track.explicit ? 'Yes' : 'No') : '—'],
    ['Platform', info.name],
    ['Spotify version', info.spotifyVersion || '—'],
    ['Spicetify version', info.spicetifyVersion || '—']
  ];
  return (
    <Dialog open={open} onClose={onClose} label="Stats for nerds" width={500}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Stats for nerds" subtitle="Read-only facts from Spotify and the player adapter." onClose={onClose} />
        <div className="sp-stats-grid">
          {rows.map(([label, value]) => (
            <div key={label} className="sp-stats-row">
              <div className="sp-stats-label">{label}</div>
              <div className="sp-stats-value">{value}</div>
            </div>
          ))}
        </div>
        <div className="sp-stats-note">Audio codec, bitrate, and loudness are not exposed by Spotify. They are not estimated here.</div>
      </div>
    </Dialog>
  );
}

function ImportPlaylistDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const [url, setUrl] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    const val = url.trim();
    const match = val.match(/^https:\/\/open\.spotify\.com\/playlist\/([A-Za-z0-9]+)(\?.*)?$/) || val.match(/^spotify:playlist:([A-Za-z0-9]+)$/);
    if (!match) {
      setError('Enter a valid Spotify playlist link. Only Spotify links are supported.');
      return;
    }
    setBusy(true);
    setError('');
    try {
      await adapters.playlists.save(match[1]);
      actions.toast('Playlist saved', 'Added to your library', 'success');
      onClose();
    } catch (e: any) {
      setError(e?.message || 'Could not save the playlist. Check that the link is public.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onClose={onClose} label="Import Spotify playlist" width={440}>
      <div className="sp-dialog-pad">
        <DialogHeader title="Import a Spotify playlist" subtitle="Save a public Spotify playlist to your library." onClose={onClose} disabled={busy} />
        <div className="sp-form">
          <label className="sp-field">
            <span className="sp-field-label">Spotify playlist link</span>
            <Input value={url} onChange={(e) => { setUrl(e.target.value); if (error) setError(''); }} placeholder="https://open.spotify.com/playlist/..." error={error} data-autofocus autoFocus />
          </label>
        </div>
        <div className="sp-dialog-actions">
          <Button variant="secondary" onClick={onClose} disabled={busy}>Cancel</Button>
          <Button variant="primary" onClick={submit} loading={busy} disabled={!url.trim()}>Save playlist</Button>
        </div>
      </div>
    </Dialog>
  );
}

export function DialogHost() {
  const dialogStack = useApp((s) => s.dialogStack);
  const closeDialog = useApp((s) => s.closeDialog);
  const [entries, setEntries] = useState<{ dialog: DialogState; open: boolean }[]>([]);

  useEffect(() => {
    const activeUids = new Set(dialogStack.map((d) => d.uid));
    setEntries((prev) => {
      let next = prev.map((e) => (activeUids.has(e.dialog.uid) ? (e.open ? e : { ...e, open: true }) : (e.open ? { ...e, open: false } : e)));
      for (const d of dialogStack) {
        if (!next.some((e) => e.dialog.uid === d.uid)) next = [...next, { dialog: d, open: true }];
      }
      return next;
    });
  }, [dialogStack]);

  useEffect(() => {
    const activeUids = new Set(dialogStack.map((d) => d.uid));
    const closing = entries.some((e) => !activeUids.has(e.dialog.uid));
    if (!closing) return;
    const t = window.setTimeout(() => {
      setEntries((prev) => prev.filter((e) => activeUids.has(e.dialog.uid)));
    }, MOTIONS.dialogBackdrop.duration + 60);
    return () => window.clearTimeout(t);
  }, [entries, dialogStack]);

  if (!entries.length) return null;

  const renderEntry = (active: DialogState, open: boolean) => {
    switch (active.type) {
      case 'create-playlist': return <CreatePlaylistDialog open={open} payload={active.payload} onClose={closeDialog} />;
      case 'edit-playlist': return <EditPlaylistDialog open={open} playlist={active.payload.playlist} onClose={closeDialog} />;
      case 'add-to-playlist': return <AddToPlaylistDialog open={open} tracks={active.payload.tracks} onClose={closeDialog} />;
      case 'confirm':
      case 'remove-from-playlist':
      case 'remove-from-library':
        return <ConfirmDialog open={open} payload={active.payload} onClose={closeDialog} />;
      case 'share': return <ShareDialog open={open} payload={active.payload} onClose={closeDialog} />;
      case 'artist-about': return <ArtistAboutDialog open={open} artist={active.payload.artist} onClose={closeDialog} />;
      case 'blend-settings': return <BlendSettingsDialog open={open} onClose={closeDialog} />;
      case 'report-lyrics': return <ReportLyricsDialog open={open} payload={active.payload} onClose={closeDialog} />;
      case 'stats-nerds': return <StatsNerdsDialog open={open} onClose={closeDialog} />;
      case 'import-playlist': return <ImportPlaylistDialog open={open} onClose={closeDialog} />;
      case 'settings': return <SettingsModal key={`${active.uid}`} open={open} onClose={closeDialog} />;
      case 'profile': return <ProfileModal key={`${active.uid}`} open={open} onClose={closeDialog} />;
      default: return null;
    }
  };

  return (
    <>
      {entries.map((entry) => (
        <div key={entry.dialog.uid} className="sp-dialog-entry" data-dialog-type={entry.dialog.type}>
          {renderEntry(entry.dialog, entry.open)}
        </div>
      ))}
    </>
  );
}
