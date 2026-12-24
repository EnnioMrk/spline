import { useAdapters } from '../app/context';
import { useEntityActions } from '../app/actions';
import { Icons } from '../ui/icons';
import { Button, EmptyState, ListPanel, ScrollArea, SectionHeading } from '../ui/primitives';
import { TrackRow, TrackListSkeleton, useAsync } from './shared';
import { useApp } from '../stores/app';
import { LOCAL_FILES_COVER } from '../assets';

function localTotalHint(count: number) { return count === 1 ? '1 local track' : `${count} local tracks`; }

export function LocalFilesScene() {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const openDialog = useApp((s) => s.openDialog);
  const { status, data, error, retry } = useAsync(() => adapters.playlists.getLocal(), [adapters]);
  const tracks = data || [];

  return (
    <div className="sp-page sp-local-page">
      <ScrollArea className="sp-local-scroll" scrollKey="local">
        <div className="sp-local-inner">
          <section className="sp-collection-hero sp-local-hero">
            <div className="sp-cover-banner-inner">
              <div className="sp-cover-banner-row">
                <div className="sp-collection-cover">
                  <img className="sp-collection-cover-img" src={LOCAL_FILES_COVER} alt="" draggable={false} />
                </div>
                <div className="sp-cover-banner-text">
                  <h1 className="sp-collection-title">Local Files</h1>
                  <div className="sp-cover-banner-sub"><p className="sp-cover-banner-subtitle">From this computer</p></div>
                  <div className="sp-cover-banner-meta">
                    <span>{tracks.length} {tracks.length === 1 ? 'track' : 'tracks'}</span>
                  </div>
                </div>
              </div>
              <div className="sp-cover-banner-actions">
                <div className="sp-cover-banner-actions-left">
                  <button
                    type="button"
                    className="sp-hero-btn"
                    disabled={!tracks.length}
                    onClick={() => tracks[0] && adapters.player.playUri(tracks[0].uri)}
                  >
                    <Icons.play size={16} fill="currentColor" strokeWidth={0} />
                    <span>Play all</span>
                  </button>
                </div>
                <div className="sp-cover-banner-actions-right">
                  <button type="button" className="sp-hero-btn sp-hero-glass-btn sp-add-queue-btn" onClick={() => openDialog({ type: 'stats-nerds' })}>
                    {localTotalHint(tracks.length)}
                  </button>
                </div>
              </div>
            </div>
          </section>

          {status === 'loading' ? (
            <ListPanel><TrackListSkeleton rows={6} showAlbum={false} /></ListPanel>
          ) : status === 'error' ? (
            <div className="sp-centered-state sp-centered-inline">
              <div className="sp-state-icon"><Icons.alert size={26} /></div>
              <h2>Could not load local files</h2>
              <p>{error || 'Spotify did not return your local files.'}</p>
              <Button variant="primary" onClick={retry} icon={<Icons.retry size={16} />}>Try again</Button>
            </div>
          ) : tracks.length === 0 ? (
            <EmptyState
              icon="fileMusic"
              title="No local files found"
              description="Add a local files folder in Spotify settings, then turn on local files for this device. Local tracks appear here when Spotify indexes them."
            />
          ) : (
            <>
              <ListPanel className="sp-collection-list">
                <div className="sp-track-list" role="table">
                  {tracks.map((track, index) => (
                    <TrackRow
                      key={`${track.uri}-${index}`}
                      track={track}
                      index={index}
                      contextUri=""
                      showCover
                      onRemove={undefined}
                    />
                  ))}
                </div>
              </ListPanel>
            </>
          )}
        </div>
      </ScrollArea>
    </div>
  );
}
