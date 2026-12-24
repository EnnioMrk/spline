import type { SplineAdapters } from '../model/adapter';
import { refreshProbeReport } from './probes';
import { createPlatformAdapter } from './platform';
import { createPlayerAdapter } from './player';
import { createQueueAdapter } from './queue';
import { createLibraryAdapter } from './library';
import { createPlaylistsAdapter } from './playlists';
import { createCatalogAdapter } from './catalog';
import { createHomeAdapter } from './home';
import { createSearchAdapter } from './search';
import { createLyricsAdapter } from './lyrics';
import { createUserAdapter } from './user';
import { createWindowAdapter } from './window';

export function createSpicetifyAdapters(): SplineAdapters {
  refreshProbeReport();
  const platform = createPlatformAdapter();
  return {
    platform,
    player: createPlayerAdapter(),
    queue: createQueueAdapter(),
    library: createLibraryAdapter(),
    playlists: createPlaylistsAdapter(),
    catalog: createCatalogAdapter(),
    home: createHomeAdapter(),
    search: createSearchAdapter(),
    lyrics: createLyricsAdapter(),
    user: createUserAdapter(),
    window: createWindowAdapter()
  };
}
export { getProbeReport, refreshProbeReport } from './probes';
