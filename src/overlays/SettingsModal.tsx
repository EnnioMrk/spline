import { useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters } from '../app/context';
import { comboMatches, normalizeCombo } from '../app/GlobalKeys';
import { DEFAULT_SETTINGS, useApp, type Settings } from '../stores/app';
import { Icons, AppMark } from '../ui/icons';
import { Avatar, Button, Dialog, IconButton, Input, ScrollArea, SegmentedControl, Skeleton, Slider, Toggle, Tooltip } from '../ui/primitives';
import { EASING, MOTIONS, SPRINGS } from '../ui/motion';
import type { User } from '../model/types';

type TabId = 'account' | 'appearance' | 'playback' | 'shortcuts' | 'about';

const TABS: { id: TabId; label: string; icon: keyof typeof Icons; group: string; keywords: string }[] = [
  { id: 'account', label: 'Account', icon: 'user', group: 'General', keywords: 'profile email account spotify identity followers plan' },
  { id: 'appearance', label: 'Appearance', icon: 'palette', group: 'General', keywords: 'theme dark light accent color sidebar language popup morph cover glow motion reduced search animation' },
  { id: 'playback', label: 'Playback', icon: 'play', group: 'General', keywords: 'autoplay double click context pause device action' },
  { id: 'shortcuts', label: 'Shortcuts', icon: 'keyboard', group: 'Support', keywords: 'keyboard keys hotkeys recorder reset search queue play pause next previous seek like mute back' },
  { id: 'about', label: 'About', icon: 'info', group: 'Support', keywords: 'version updates links build spotify spicetify' }
];

const SHORTCUT_ACTIONS: { id: keyof Settings['shortcuts']; label: string; scope: 'Playback' | 'Search' | 'Navigation'; desc: string }[] = [
  { id: 'search', label: 'Open search', scope: 'Search', desc: 'Open the search overlay from anywhere.' },
  { id: 'queue', label: 'Toggle queue', scope: 'Search', desc: 'Open or close the queue drawer.' },
  { id: 'fullscreen', label: 'Toggle fullscreen player', scope: 'Navigation', desc: 'Open or close the fullscreen player.' },
  { id: 'playPause', label: 'Play / pause', scope: 'Playback', desc: 'Toggle playback for the current track.' },
  { id: 'next', label: 'Next track', scope: 'Playback', desc: 'Skip to the next item in the queue.' },
  { id: 'previous', label: 'Previous track', scope: 'Playback', desc: 'Go back to the previous track.' },
  { id: 'seekForward', label: 'Seek forward', scope: 'Playback', desc: 'Move playback forward by 5 seconds.' },
  { id: 'seekBack', label: 'Seek back', scope: 'Playback', desc: 'Move playback back by 5 seconds.' },
  { id: 'like', label: 'Like current track', scope: 'Playback', desc: 'Save or remove the current track from Liked Songs.' },
  { id: 'mute', label: 'Mute', scope: 'Playback', desc: 'Mute or unmute Spotify.' },
  { id: 'back', label: 'Back', scope: 'Navigation', desc: 'Close the top overlay or go back in history.' }
];

function SettingsRow({ title, desc, children }: { title: string; desc?: string; children: React.ReactNode }) {
  return (
    <div className="sp-settings-row">
      <div className="sp-settings-row-text">
        <div className="sp-settings-row-title">{title}</div>
        {desc ? <div className="sp-settings-row-desc">{desc}</div> : null}
      </div>
      <div className="sp-settings-row-control">{children}</div>
    </div>
  );
}

function rowMatches(text: string, query: string) {
  return text.toLowerCase().includes(query.toLowerCase());
}

const LANGUAGES = [
  { value: 'en', label: 'English' },
  { value: 'es', label: 'Español' },
  { value: 'ru', label: 'Русский' },
  { value: 'uk', label: 'Українська' },
  { value: 'de', label: 'Deutsch' },
  { value: 'it', label: 'Italiano' },
  { value: 'fr', label: 'Français' },
  { value: 'pl', label: 'Polski' },
  { value: 'tr', label: 'Türkçe' },
  { value: 'pt', label: 'Português (Brasil)' },
  { value: 'id', label: 'Bahasa Indonesia' }
];

const ACCENTS: { id: Settings['accent']; label: string; color: string }[] = [
  { id: 'cobalt', label: 'Cobalt', color: '#9dbbff' },
  { id: 'red', label: 'Red', color: '#f26b6b' },
  { id: 'sky', label: 'Sky', color: '#9fd8ff' },
  { id: 'amber', label: 'Amber', color: '#ffd58a' },
  { id: 'violet', label: 'Violet', color: '#c9b8ff' }
];

export function SettingsModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const adapters = useAdapters();
  const settings = useApp((s) => s.settings);
  const updateSettings = useApp((s) => s.updateSettings);
  const resetSettings = useApp((s) => s.resetSettings);
  const openDialog = useApp((s) => s.openDialog);
  const pushToast = useApp((s) => s.pushToast);
  const [tab, setTab] = useState<TabId>('account');
  const [query, setQuery] = useState('');
  const [profile, setProfile] = useState<User | null>(null);
  const [profileError, setProfileError] = useState(false);
  const [profileNonce, setProfileNonce] = useState(0);
  const [scope, setScope] = useState<'All' | 'Playback' | 'Search' | 'Navigation'>('All');
  const [recording, setRecording] = useState<keyof Settings['shortcuts'] | null>(null);
  const [conflict, setConflict] = useState('');
  const info = adapters.platform.getInfo();

  useEffect(() => {
    let alive = true;
    setProfileError(false);
    adapters.user.getProfile().then((p) => { if (alive) { setProfile(p); setProfileError(false); } }).catch(() => { if (alive) setProfileError(true); });
    return () => { alive = false; };
  }, [adapters, profileNonce]);
  const retryProfile = () => setProfileNonce((n) => n + 1);

  const tabRowKeywords: Record<TabId, string> = useMemo(() => ({
    account: 'profile account type followers plan spotify account open account read only',
    appearance: 'theme mode dark light system accent color hue sidebar show sidebar pinned only cover glow popup morph search animation morph slide reduced motion',
    playback: 'autoplay double click action context default context audio output device',
    shortcuts: SHORTCUT_ACTIONS.map((a) => `${a.label} ${a.desc} ${settings.shortcuts[a.id] || ''}`).join(' ') + ' reset all keyboard shortcut',
    about: 'version build client check time updates links spotify spicetify open source'
  }), [settings.shortcuts]);

  const matchingTabs = useMemo(() => {
    if (!query.trim()) return TABS.map((t) => t.id);
    const q = query.trim();
    return TABS.filter((t) => rowMatches(t.label, q) || rowMatches(t.keywords, q) || rowMatches(tabRowKeywords[t.id], q)).map((t) => t.id);
  }, [query, tabRowKeywords]);

  useEffect(() => {
    if (!query.trim()) return;
    if (matchingTabs.length && !matchingTabs.includes(tab)) {
      setTab(matchingTabs[0]);
    }
  }, [query, matchingTabs, tab]);

  useEffect(() => {
    return () => {
      (window as any).__spRecordingShortcut = false;
    };
  }, []);

  useEffect(() => {
    if (!recording) return;
    (window as any).__spRecordingShortcut = true;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      const key = e.key;
      if (key === 'Escape') {
        setRecording(null);
        (window as any).__spRecordingShortcut = false;
        return;
      }
      if (['Shift', 'Control', 'Alt', 'Meta'].includes(key)) return;
      const combo = normalizeCombo(e);
      if (combo.split('+').pop() === '') return;
      const dup = SHORTCUT_ACTIONS.find((a) => a.id !== recording && settings.shortcuts[a.id] === combo);
      const action = SHORTCUT_ACTIONS.find((a) => a.id === recording);
      if (dup) {
        setConflict(`That shortcut is already used by "${dup.label}".`);
        setRecording(null);
        (window as any).__spRecordingShortcut = false;
        return;
      }
      updateSettings({ shortcuts: { ...settings.shortcuts, [recording]: combo } });
      setConflict('');
      setRecording(null);
      (window as any).__spRecordingShortcut = false;
      pushToast({ title: 'Shortcut updated', description: `${action?.label || 'Action'}: ${formatCombo(combo)}`, tone: 'success' });
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [recording, settings.shortcuts, updateSettings, pushToast]);

  const showRow = (text: string) => !query.trim() || rowMatches(text, query.trim());
  const visibleTabs = TABS.filter((t) => matchingTabs.includes(t.id));
  const grouped = ['General', 'Support'].map((g) => ({ group: g, tabs: visibleTabs.filter((t) => t.group === g) })).filter((g) => g.tabs.length);

  const renderTab = () => {
    switch (tab) {
      case 'account':
        return (
          <div className="sp-settings-tab-content">
            <h2 className="sp-settings-title">Account</h2>
            <p className="sp-settings-lead">This is a read-only view of your Spotify identity. Account changes happen on Spotify.</p>
            <div className="sp-settings-card">
              {showRow('profile name identity') && (
                <div className="sp-settings-row">
                  <div className="sp-settings-row-text">
                    <div className="sp-settings-row-title">Profile</div>
                    <div className="sp-settings-row-desc">Signed in with Spotify</div>
                  </div>
                  <div className="sp-settings-row-control">
                    {profile ? (
                      <div className="sp-settings-profile-chip">
                        <Avatar src={profile.avatar} name={profile.name} size={32} />
                        <span>{profile.name}</span>
                      </div>
                    ) : profileError ? (
                      <span className="sp-settings-profile-chip">
                        <span className="sp-muted">Unavailable</span>
                        <button type="button" className="sp-link" onClick={retryProfile}>Try again</button>
                      </span>
                    ) : <Skeleton width={120} height={28} radius={999} />}
                  </div>
                </div>
              )}
              {showRow('account type plan product premium free') && (
                <SettingsRow title="Account type" desc="Plan managed by Spotify">
                  {profile ? <span className="sp-settings-value">{profile.product ? profile.product[0].toUpperCase() + profile.product.slice(1) : 'Spotify'}</span>
                    : profileError ? <span className="sp-muted">Unavailable</span> : <Skeleton width={70} height={18} />}
                </SettingsRow>
              )}
              {showRow('followers count') && (
                <SettingsRow title="Followers" desc="Public followers on Spotify">
                  {profile ? <span className="sp-settings-value">{profile.followers != null ? profile.followers.toLocaleString() : 'Not shared'}</span>
                    : profileError ? <span className="sp-muted">Unavailable</span> : <Skeleton width={60} height={18} />}
                </SettingsRow>
              )}
              {showRow('open spotify account email password devices deletion') && (
                <SettingsRow title="Account settings" desc="Email, password, devices, and plan are managed on Spotify.">
                  <Button variant="secondary" size="sm" icon={<Icons.external size={14} />} onClick={() => adapters.platform.openExternal('https://www.spotify.com/account/overview/')}>Open Spotify account</Button>
                </SettingsRow>
              )}
            </div>
          </div>
        );
      case 'playback':
        return (
          <div className="sp-settings-tab-content">
            <h2 className="sp-settings-title">Playback</h2>
            <p className="sp-settings-lead">Only options backed by Spotify are shown. Audio effects are not available.</p>
            <div className="sp-settings-card">
              {showRow('autoplay') && (
                <SettingsRow title="Autoplay" desc="Continue playing related music when the queue ends.">
                  <Toggle label="Autoplay" checked={settings.autoplay} onChange={(v) => updateSettings({ autoplay: v })} />
                </SettingsRow>
              )}
              {showRow('double click action') && (
                <SettingsRow title="Double-click action" desc="Action when you double-click a track row.">
                  <SegmentedControl
                    label="Double-click action"
                    value={settings.doubleClickAction}
                    onChange={(v) => updateSettings({ doubleClickAction: v as Settings['doubleClickAction'] })}
                    options={[
                      { value: 'play', label: 'Play' },
                      { value: 'queue', label: 'Queue' },
                      { value: 'like', label: 'Like' }
                    ]}
                  />
                </SettingsRow>
              )}
              {showRow('default context album playlist') && (
                <SettingsRow title="Default context" desc="What plays when a single track starts.">
                  <SegmentedControl
                    label="Default context"
                    value={settings.defaultContext}
                    onChange={(v) => updateSettings({ defaultContext: v as Settings['defaultContext'] })}
                    options={[
                      { value: 'album', label: 'Album' },
                      { value: 'playlist', label: 'Track only' }
                    ]}
                  />
                </SettingsRow>
              )}
              {info.capabilities.audioOutput && showRow('audio output device') && (
                <SettingsRow title="Audio output" desc="Device selection from Spotify Connect.">
                  <span className="sp-settings-value">System default</span>
                </SettingsRow>
              )}
            </div>
          </div>
        );
      case 'shortcuts': {
        const actions = SHORTCUT_ACTIONS.filter((a) => (scope === 'All' || a.scope === scope) && (showRow(`${a.label} ${a.desc} ${settings.shortcuts[a.id] || ''}`) || rowMatches(TABS.find((t) => t.id === tab)?.label || '', query.trim())));
        return (
          <div className="sp-settings-tab-content">
            <div className="sp-settings-title-row">
              <h2 className="sp-settings-title">Shortcuts</h2>
              <Button variant="secondary" size="sm" onClick={() => { updateSettings({ shortcuts: { ...DEFAULT_SETTINGS.shortcuts } }); setConflict(''); pushToast({ title: 'Shortcuts reset', tone: 'success' }); }}>
                Reset all
              </Button>
            </div>
            <p className="sp-settings-lead">These shortcuts work while the Spotify window is focused. Changes save instantly.</p>
            <div className="sp-shortcut-scopes">
              {(['All', 'Playback', 'Search', 'Navigation'] as const).map((s) => (
                <button key={s} type="button" className={`sp-shortcut-scope ${scope === s ? 'is-active' : ''}`} onClick={() => setScope(s)}>
                  {scope === s && <motion.span layoutId="settings-scope-pill" className="sp-shortcut-scope-bg" transition={SPRINGS.pillTabs} />}
                  <span>{s}</span>
                </button>
              ))}
            </div>
            {conflict ? <div className="sp-form-error">{conflict}</div> : null}
            <div className="sp-settings-card">
              {actions.map((action) => {
                const isRec = recording === action.id;
                return (
                  <div key={action.id} className="sp-settings-row">
                    <div className="sp-settings-row-text">
                      <div className="sp-settings-row-title">{action.label}</div>
                      <div className="sp-settings-row-desc">{action.desc}</div>
                    </div>
                    <div className="sp-settings-row-control sp-shortcut-control">
                      <AnimatePresence mode="wait" initial={false}>
                        <motion.div
                          key={isRec ? 'recording' : 'idle'}
                          className="sp-shortcut-state"
                          initial={{ opacity: 0, y: 3 }}
                          animate={{ opacity: 1, y: 0 }}
                          exit={{ opacity: 0, y: -3 }}
                          transition={{ duration: 0.15, ease: EASING.snap }}
                        >
                          {isRec ? (
                            <span className="sp-shortcut-recording">Press keys…</span>
                          ) : (
                            <span className="sp-shortcut-keys">
                              {(settings.shortcuts[action.id] || '—').split('+').map((k, i) => <kbd key={i} className="sp-kbd">{formatKey(k)}</kbd>)}
                            </span>
                          )}
                        </motion.div>
                      </AnimatePresence>
                      <Button variant="secondary" size="sm" onClick={() => { setConflict(''); setRecording(isRec ? null : action.id); (window as any).__spRecordingShortcut = !isRec; }}>
                        {isRec ? 'Cancel' : 'Change'}
                      </Button>
                    </div>
                  </div>
                );
              })}
              {actions.length === 0 ? <div className="sp-settings-empty">No shortcuts match this search.</div> : null}
            </div>
          </div>
        );
      }
      case 'appearance':
        return (
          <div className="sp-settings-tab-content">
            <h2 className="sp-settings-title">Appearance</h2>
            <p className="sp-settings-lead">Theme, accent, and layout options apply immediately.</p>
            <div className="sp-settings-card">
              {showRow('language locale') && (
                <SettingsRow title="Language" desc="Language used for Spline labels.">
                  <select
                    className="sp-input sp-language-select"
                    aria-label="Language"
                    value={settings.language}
                    onChange={(e) => updateSettings({ language: e.target.value })}
                  >
                    {LANGUAGES.map((l) => <option key={l.value} value={l.value}>{l.label}</option>)}
                  </select>
                </SettingsRow>
              )}
              {showRow('theme mode dark light system') && (
                <SettingsRow title="Theme" desc="Choose dark, light, or follow the system.">
                  <SegmentedControl
                    label="Theme"
                    value={settings.themeMode}
                    onChange={(v) => updateSettings({ themeMode: v as Settings['themeMode'] })}
                    options={[
                      { value: 'system', label: 'System', icon: <Icons.monitor size={14} /> },
                      { value: 'dark', label: 'Dark', icon: <Icons.moon size={14} /> },
                      { value: 'light', label: 'Light', icon: <Icons.sun size={14} /> }
                    ]}
                  />
                </SettingsRow>
              )}
              {showRow('accent color hue preview') && (
                <div className="sp-settings-block">
                  <div className="sp-settings-row-text">
                    <div className="sp-settings-row-title">Accent color</div>
                    <div className="sp-settings-row-desc">Used for highlights, active states, and the hero.</div>
                  </div>
                  <div className="sp-accent-picker">
                    {ACCENTS.map((a) => (
                      <button
                        key={a.id}
                        type="button"
                        className={`sp-accent-chip ${settings.accent === a.id ? 'is-active' : ''}`}
                        aria-label={a.label}
                        title={a.label}
                        onClick={() => updateSettings({ accent: a.id })}
                      >
                        <span className="sp-accent-dot" style={{ background: a.color }} />
                        <span>{a.label}</span>
                        {settings.accent === a.id ? <Icons.check size={14} /> : null}
                      </button>
                    ))}
                  </div>
                  <div className="sp-accent-hue-row">
                    <span className="sp-muted">Hue shift</span>
                    <Slider label="Accent hue" min={0} max={360} step={1} value={settings.accentHue} onChange={(v) => updateSettings({ accentHue: v })} format={(v) => `${v}°`} className="sp-accent-slider" />
                    <span className="sp-accent-hue-value">{settings.accentHue}°</span>
                  </div>
                </div>
              )}
              {showRow('sidebar show') && (
                <SettingsRow title="Show sidebar library" desc="Show playlist and album covers in the rail.">
                  <Toggle label="Show sidebar library" checked={settings.sidebarShow} onChange={(v) => updateSettings({ sidebarShow: v })} />
                </SettingsRow>
              )}
              {showRow('sidebar pinned only') && (
                <SettingsRow title="Pinned only" desc="Show only pinned covers in the rail.">
                  <Toggle label="Pinned only" checked={settings.sidebarPinnedOnly} onChange={(v) => updateSettings({ sidebarPinnedOnly: v })} />
                </SettingsRow>
              )}
              {showRow('cover glow backdrop') && (
                <SettingsRow title="Cover glow" desc="Show a blurred cover backdrop behind pages.">
                  <Toggle label="Cover glow" checked={settings.coverGlow} onChange={(v) => updateSettings({ coverGlow: v })} />
                </SettingsRow>
              )}
              {showRow('popup morph search') && (
                <>
                  <SettingsRow title="Popup morph" desc="Animate popups from their trigger.">
                    <Toggle label="Popup morph" checked={settings.popupMorph} onChange={(v) => updateSettings({ popupMorph: v })} />
                  </SettingsRow>
                  <SettingsRow title="Search animation" desc="Morph from the search button or slide in.">
                    <SegmentedControl
                      label="Search animation"
                      value={settings.searchMode}
                      onChange={(v) => updateSettings({ searchMode: v as Settings['searchMode'], searchModeExplicit: true })}
                      options={[
                        { value: 'morph', label: 'Morph' },
                        { value: 'slide', label: 'Slide' }
                      ]}
                    />
                  </SettingsRow>
                </>
              )}
              {showRow('reduced motion') && (
                <SettingsRow title="Reduced motion" desc="Minimize transitions and stop continuous animation.">
                  <Toggle label="Reduced motion" checked={settings.reduceMotion} onChange={(v) => updateSettings({ reduceMotion: v })} />
                </SettingsRow>
              )}
            </div>
          </div>
        );
      case 'about':
        return (
          <div className="sp-settings-tab-content sp-about-tab">
            <div className="sp-about-backdrop" aria-hidden="true" />
            {showRow('brand logo version build client check time') && (
              <div className="sp-about-hero">
                <div className="sp-about-logo"><AppMark size={54} /></div>
                <h2 className="sp-settings-title">Spline</h2>
                <div className="sp-about-version">Version 0.1.0</div>
                <p className="sp-settings-lead">A Spicetify theme and extension that gives Spotify the Spline interface inside the app window.</p>
              </div>
            )}
            <div className="sp-settings-card sp-about-info">
              {showRow('client spotify version') && <SettingsRow title="Client" desc="Active runtime adapter"><span className="sp-settings-value">{info.name}</span></SettingsRow>}
              {showRow('spotify version') && <SettingsRow title="Spotify version"><span className="sp-settings-value">{info.spotifyVersion || 'Unknown'}</span></SettingsRow>}
              {showRow('spicetify version') && <SettingsRow title="Spicetify version"><span className="sp-settings-value">{info.spicetifyVersion || 'Not detected'}</span></SettingsRow>}
              {showRow('check time build') && <SettingsRow title="Last probe check"><span className="sp-settings-value">{new Date().toLocaleString()}</span></SettingsRow>}
              {showRow('updates links') && (
                <SettingsRow title="Updates and links" desc="Updates are delivered through your Spicetify install.">
                  <div className="sp-about-links-grid">
                    <Button variant="secondary" size="sm" icon={<Icons.external size={14} />} onClick={() => adapters.platform.openExternal('https://spicetify.app/docs/development/extensions')}>Spicetify docs</Button>
                    <Button variant="secondary" size="sm" icon={<Icons.external size={14} />} onClick={() => adapters.platform.openExternal('https://open.spotify.com')}>Spotify</Button>
                  </div>
                </SettingsRow>
              )}
            </div>
            <div className="sp-about-footer">Spline is an independent project. Uses Spotify data and playback.</div>
          </div>
        );
      default:
        return null;
    }
  };

  return (
    <Dialog open={open} onClose={onClose} label="Settings" width={940} height={720} blurBackdrop={false} glass={false} className="sp-settings-dialog">
      <div className="sp-settings-shell">
        <aside className="sp-settings-sidebar">
          <div className="sp-settings-search">
            <Input
              icon={<Icons.search size={15} />}
              placeholder="Search settings"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              clearable
              onClear={() => setQuery('')}
              aria-label="Search settings"
            />
          </div>
          <div className="sp-settings-nav">
            {grouped.length === 0 ? (
              <div className="sp-settings-no-results">
                <Icons.searchX size={22} />
                <div>No settings match "{query.trim()}"</div>
                <button type="button" className="sp-link" onClick={() => setQuery('')}>Clear search</button>
              </div>
            ) : grouped.map(({ group, tabs }) => (
              <div key={group} className="sp-settings-group">
                <div className="sp-settings-group-label">{group}</div>
                {tabs.map((t) => {
                  const active = t.id === tab;
                  const Icon = Icons[t.icon];
                  return (
                    <button key={t.id} type="button" className={`sp-settings-nav-item ${active ? 'is-active' : ''}`} onClick={() => setTab(t.id)}>
                      {active && <motion.span layoutId="settings-nav-pill" className="sp-settings-nav-pill" transition={SPRINGS.settingsNav} />}
                      <span className="sp-settings-nav-icon"><Icon size={18} /></span>
                      <span>{t.label}</span>
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
          <div className="sp-settings-footer">
            <button type="button" className="sp-settings-user" onClick={() => openDialog({ type: 'profile' })}>
              {profile ? <Avatar src={profile.avatar} name={profile.name} size={32} /> : <div className="sp-avatar sp-skeleton" style={{ width: 32, height: 32 }} />}
              <div className="sp-settings-user-text">
                <div className="sp-settings-user-name">{profile?.name || 'Spotify user'}</div>
                <div className="sp-settings-user-sub">{profile?.product ? `${profile.product[0].toUpperCase()}${profile.product.slice(1)}` : 'Account'}</div>
              </div>
              <Icons.forward size={16} />
            </button>
            <button type="button" className="sp-settings-reset" onClick={() => { resetSettings(); pushToast({ title: 'Settings reset', description: 'All preferences restored to defaults.', tone: 'success' }); }}>
              Reset preferences
            </button>
          </div>
        </aside>
        <div className="sp-settings-content-wrap">
          <div className="sp-settings-content-head">
            <span>Settings</span>
            <IconButton label="Close settings" size="sm" onClick={onClose}><Icons.close size={18} /></IconButton>
          </div>
          <ScrollArea className="sp-settings-content-scroll" scrollKey={tab}>
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={tab}
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{ duration: MOTIONS.settingsTab.duration / 1000, ease: EASING.calm }}
                className="sp-settings-tab-wrap"
              >
                {renderTab()}
              </motion.div>
            </AnimatePresence>
          </ScrollArea>
        </div>
      </div>
    </Dialog>
  );
}

function formatKey(k: string) {
  if (k === 'Mod') return navigator.platform.toLowerCase().includes('mac') ? '⌘' : 'Ctrl';
  if (k === 'ArrowRight') return '→';
  if (k === 'ArrowLeft') return '←';
  return k;
}
function formatCombo(combo: string) {
  return combo.split('+').map(formatKey).join(' + ');
}
