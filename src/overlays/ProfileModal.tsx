import { useEffect, useState } from 'react';
import { useAdapters } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Avatar, Button, Cover, Dialog, IconButton, ScrollArea, ScrollableRow, SectionHeading, Skeleton } from '../ui/primitives';
import { MediaCard } from '../scenes/shared';
import type { User } from '../model/types';

function ProfileModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const navigate = useApp((s) => s.navigate);
  const openDialog = useApp((s) => s.openDialog);
  const [profile, setProfile] = useState<User | null>(null);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(true);
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setError('');
    adapters.user.getProfile().then((u) => {
      if (!alive) return;
      setProfile(u);
      setLoading(false);
    }).catch((e) => {
      if (!alive) return;
      setError(e?.message || 'Could not load your profile.');
      setLoading(false);
    });
    return () => { alive = false; };
  }, [adapters, nonce]);

  return (
    <Dialog open={open} onClose={onClose} label="Profile" width={820} className="sp-profile-dialog">
      <div className="sp-profile-shell">
        <div className="sp-dialog-header sp-profile-head">
          <div className="sp-dialog-title">Profile</div>
          <div className="sp-profile-head-actions">
            <Button variant="secondary" size="sm" icon={<Icons.settings size={14} />} onClick={() => openDialog({ type: 'settings' })}>Settings</Button>
            <IconButton label="Close profile" size="sm" onClick={onClose}><Icons.close size={18} /></IconButton>
          </div>
        </div>
        <ScrollArea className="sp-profile-scroll" scrollKey="profile">
          {loading ? (
            <div className="sp-profile-body">
              <div className="sp-profile-hero">
                <Skeleton width={112} height={112} radius={999} />
                <div style={{ flex: 1 }}>
                  <Skeleton width={220} height={28} />
                  <Skeleton width={160} height={14} style={{ marginTop: 10 }} />
                  <Skeleton width="80%" height={14} style={{ marginTop: 14 }} />
                </div>
              </div>
              <Skeleton width={180} height={22} style={{ marginTop: 28 }} />
              <div className="sp-profile-skel-row">
                {Array.from({ length: 4 }).map((_, i) => (
                  <div key={i} style={{ width: 150 }}>
                    <Skeleton width={150} height={150} radius={8} />
                    <Skeleton width={100} height={14} style={{ marginTop: 9 }} />
                  </div>
                ))}
              </div>
            </div>
          ) : error ? (
            <div className="sp-centered-state sp-centered-inline">
              <div className="sp-state-icon"><Icons.alert size={26} /></div>
              <h2>Could not load profile</h2>
              <p>{error}</p>
              <Button variant="primary" onClick={() => setNonce((n) => n + 1)} icon={<Icons.retry size={16} />}>Try again</Button>
            </div>
          ) : profile ? (
            <div className="sp-profile-body">
              <div className="sp-profile-hero">
                <Avatar src={profile.avatar} name={profile.name} size={112} className="sp-profile-avatar" />
                <div className="sp-profile-identity">
                  <h1 className="sp-profile-name">{profile.name}</h1>
                  <div className="sp-profile-meta">
                    {profile.product ? <span className="sp-badge sp-badge-accent">{profile.product[0].toUpperCase() + profile.product.slice(1)}</span> : null}
                    {profile.followers != null ? <span className="sp-muted">{profile.followers.toLocaleString()} followers</span> : null}
                  </div>
                  {profile.bio ? <p className="sp-profile-bio">{profile.bio}</p> : null}
                  <div className="sp-profile-actions">
                    <Button variant="secondary" size="sm" icon={<Icons.external size={14} />} onClick={() => adapters.platform.openExternal(`https://open.spotify.com/user/${profile.id}`)}>Open in Spotify</Button>
                    <Button variant="secondary" size="sm" icon={<Icons.link size={14} />} onClick={() => actions.copyLink(profile.uri)}>Copy profile link</Button>
                  </div>
                </div>
              </div>

              {profile.topArtists && profile.topArtists.length > 0 ? (
                <section className="sp-profile-section">
                  <SectionHeading title="Top artists" />
                  <ScrollableRow ariaLabel="Top artists">
                    {profile.topArtists.map((artist) => (
                      <MediaCard
                        key={artist.id}
                        item={artist}
                        type="artist"
                        title={artist.name}
                        subtitle="Artist"
                        cover={artist.avatar}
                        round
                        onOpen={() => { onClose(); navigate({ name: 'artist', id: artist.id }); }}
                        onPlay={() => adapters.player.playUri(artist.uri)}
                        onMenu={(x, y) => actions.openArtistMenu(artist, { x, y })}
                      />
                    ))}
                  </ScrollableRow>
                </section>
              ) : null}

              {profile.topTracks && profile.topTracks.length > 0 ? (
                <section className="sp-profile-section">
                  <SectionHeading title="Top tracks" />
                  <div className="sp-profile-tracks">
                    {profile.topTracks.slice(0, 6).map((track, i) => (
                      <div key={`${track.uri}-${i}`} className="sp-profile-track-row">
                        <span className="sp-profile-rank">{i + 1}</span>
                        <button type="button" className="sp-profile-track-main" onClick={() => { onClose(); actions.playTrack(track, track.album?.uri); }}>
                          <Cover src={track.cover} size={40} radius={6} />
                          <span className="sp-profile-track-text">
                            <span className="sp-profile-track-title">{track.name}</span>
                            <span className="sp-profile-track-sub">{track.artists.map((a) => a.name).join(', ')}</span>
                          </span>
                        </button>
                        <button type="button" className="sp-profile-track-play" aria-label={`Play ${track.name}`} onClick={() => { onClose(); actions.playTrack(track, track.album?.uri); }}>
                          <Icons.play size={16} fill="currentColor" strokeWidth={0} />
                        </button>
                      </div>
                    ))}
                  </div>
                </section>
              ) : null}

              {(!profile.topArtists || profile.topArtists.length === 0) && (!profile.topTracks || profile.topTracks.length === 0) ? (
                <div className="sp-profile-empty">Spotify did not return public top items for this profile.</div>
              ) : null}
              <div className="sp-profile-note">Profile data is read-only and comes from Spotify. Modules, friends, and editing are not part of Spline.</div>
            </div>
          ) : null}
        </ScrollArea>
      </div>
    </Dialog>
  );
}

export { ProfileModal };
