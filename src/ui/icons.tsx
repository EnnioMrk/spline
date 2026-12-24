import type { SVGProps } from 'react';
import {
  ArrowClockwise,
  ArrowCounterClockwise,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowSquareOut,
  ArrowUp,
  ArrowsDownUp,
  Bookmarks,
  BookmarkSimple,
  CaretDown,
  CaretUp,
  Check,
  Circle,
  CircleNotch,
  Clock,
  ClockCounterClockwise,
  CloudSlash,
  Copy,
  CornersIn,
  CornersOut,
  Disc,
  DotsSixVertical,
  DotsThree,
  DotsThreeVertical,
  DownloadSimple,
  Eye,
  EyeSlash,
  Faders,
  FadersHorizontal,
  FileAudio,
  FilmStrip,
  Flag,
  Folder,
  FolderSimplePlus,
  GearSix,
  Globe,
  Heart,
  House,
  Info,
  Keyboard,
  Link,
  LinkSimple,
  List,
  ListBullets,
  ListChecks,
  ListPlus,
  MagicWand,
  MagnifyingGlass,
  MagnifyingGlassMinus,
  MicrophoneStage,
  Minus,
  Monitor,
  Moon,
  MusicNote,
  Palette,
  PaperPlaneRight,
  Pause,
  PencilSimple,
  Play,
  Plus,
  PlusCircle,
  PushPin,
  PushPinSlash,
  Queue,
  Radio,
  Repeat,
  RepeatOnce,
  Rows,
  ShareNetwork,
  Shuffle,
  Sidebar,
  SignOut,
  SkipBack,
  SkipForward,
  Sliders,
  SlidersHorizontal,
  Sparkle,
  SpeakerHigh,
  SpeakerLow,
  SpeakerSlash,
  SquaresFour,
  Stack,
  Star,
  Sun,
  TextT,
  Trash,
  Translate,
  User,
  UserCircle,
  Users,
  Waveform,
  WifiSlash,
  Warning,
  WarningCircle,
  X
} from '@phosphor-icons/react';
import { LOGO_PATH } from '../assets';

export type IconProps = SVGProps<SVGSVGElement> & { size?: number; strokeWidth?: number; fill?: string; weight?: string; className?: string };

type PhosphorWeight = 'thin' | 'light' | 'regular' | 'bold' | 'fill' | 'duotone';

function phosphorWeight(weight?: string): PhosphorWeight | undefined {
  if (!weight) return undefined;
  const key = weight.toLowerCase();
  if (key === 'outline' || key === 'regular' || key === 'line') return 'regular';
  if (key === 'bold') return 'bold';
  if (key === 'fill' || key === 'filled' || key === 'solid') return 'fill';
  if (key === 'light' || key === 'thin' || key === 'duotone') return key;
  return undefined;
}

function iconWeight(fill: string | undefined, weight: string | undefined, fallback: PhosphorWeight): PhosphorWeight {
  const explicit = phosphorWeight(weight);
  if (explicit) return explicit;
  if (fill === 'none' || fill === 'transparent') return 'regular';
  if (fill) return 'fill';
  return fallback;
}

function phosphor(Cmp: any, defaultWeight: PhosphorWeight = 'regular') {
  return function Icon({ size = 20, strokeWidth, fill, weight, className, ...rest }: IconProps) {
    void strokeWidth;
    const resolvedWeight = iconWeight(fill, weight, defaultWeight);
    const color = fill && fill !== 'none' && fill !== 'currentColor' && fill !== 'transparent' ? fill : undefined;
    return <Cmp size={size} weight={resolvedWeight} className={className} {...(color ? { color } : {})} {...rest} />;
  };
}

function HeartIcon({ size = 20, fill, strokeWidth, weight, ...rest }: IconProps) {
  void strokeWidth;
  const filled = iconWeight(fill, weight, 'regular') === 'fill';
  return <Heart size={size} weight={filled ? 'fill' : 'regular'} {...rest} />;
}

function HeartLineIcon(props: IconProps) { return <HeartIcon {...props} fill="none" />; }
function HeartFillIcon(props: IconProps) { return <HeartIcon {...props} fill="currentColor" />; }

export const Icons = {
  home: phosphor(House, 'fill'),
  search: phosphor(MagnifyingGlass, 'fill'),
  library: phosphor(Bookmarks, 'fill'),
  settings: phosphor(GearSix, 'fill'),
  back: phosphor(ArrowLeft),
  forward: phosphor(ArrowRight),
  down: phosphor(CaretDown),
  up: phosphor(CaretUp),
  play: phosphor(Play, 'fill'),
  pause: phosphor(Pause, 'fill'),
  prev: phosphor(SkipBack, 'fill'),
  next: phosphor(SkipForward, 'fill'),
  shuffle: phosphor(Shuffle),
  repeat: phosphor(Repeat),
  repeatOne: phosphor(RepeatOnce),
  heart: HeartIcon,
  heartFill: HeartFillIcon,
  heartLine: HeartLineIcon,
  volume: phosphor(SpeakerHigh, 'bold'),
  volumeLow: phosphor(SpeakerLow, 'bold'),
  volumeMute: phosphor(SpeakerSlash, 'bold'),
  queue: phosphor(Sidebar),
  fullscreen: phosphor(CornersOut),
  exitFullscreen: phosphor(CornersIn),
  more: phosphor(DotsThree, 'fill'),
  more1: phosphor(DotsThreeVertical, 'fill'),
  close: phosphor(X),
  plus: phosphor(Plus),
  minus: phosphor(Minus),
  check: phosphor(Check),
  trash: phosphor(Trash),
  edit: phosphor(PencilSimple),
  share: phosphor(ShareNetwork),
  copy: phosphor(Copy),
  link: phosphor(Link),
  folder: phosphor(Folder),
  folderCheck: phosphor(FolderSimplePlus),
  pin: phosphor(PushPin),
  pinOff: phosphor(PushPinSlash),
  hide: phosphor(EyeSlash),
  clock: phosphor(Clock),
  sort: phosphor(ArrowsDownUp),
  grid: phosphor(SquaresFour),
  list: phosphor(List),
  disc: phosphor(Disc),
  users: phosphor(Users),
  user: phosphor(User),
  plusCircle: phosphor(PlusCircle),
  music: phosphor(MusicNote),
  info: phosphor(Info),
  alert: phosphor(WarningCircle),
  loader: phosphor(CircleNotch),
  retry: phosphor(ArrowCounterClockwise),
  send: phosphor(PaperPlaneRight),
  flag: phosphor(Flag),
  external: phosphor(ArrowSquareOut),
  fileMusic: phosphor(FileAudio),
  mic: phosphor(MicrophoneStage),
  sparkles: phosphor(Sparkle),
  sliders: phosphor(SlidersHorizontal),
  languages: phosphor(Translate),
  palette: phosphor(Palette),
  keyboard: phosphor(Keyboard),
  radio: phosphor(Radio),
  sun: phosphor(Sun),
  moon: phosphor(Moon),
  monitor: phosphor(Monitor),
  history: phosphor(ClockCounterClockwise),
  logout: phosphor(SignOut),
  link2: phosphor(LinkSimple),
  arrowUp: phosphor(ArrowUp),
  arrowDown: phosphor(ArrowDown),
  musicNote: phosphor(MusicNote),
  layers: phosphor(Stack),
  wand: phosphor(MagicWand),
  searchX: phosphor(MagnifyingGlassMinus),
  wifiOff: phosphor(WifiSlash),
  cloudOff: phosphor(CloudSlash),
  download: phosphor(DownloadSimple),
  bookmark: phosphor(BookmarkSimple),
  globe: phosphor(Globe),
  equalizer: phosphor(Sliders),
  type: phosphor(TextT),
  eye: phosphor(Eye),
  grip: phosphor(DotsSixVertical),
  star: phosphor(Star),
  dot: phosphor(Circle, 'fill'),
  circleUser: phosphor(UserCircle),
  speaker: phosphor(SpeakerHigh, 'bold'),
  wave: phosphor(Waveform),
  filter: phosphor(FadersHorizontal),
  listPlus: phosphor(ListPlus),
  listX: phosphor(ListBullets),
  listVideo: phosphor(FilmStrip),
  maximize: phosphor(CornersOut),
  panelLeft: phosphor(Sidebar),
  panelTop: phosphor(Rows),
  rotate: phosphor(ArrowClockwise),
  stop: phosphor(Circle, 'fill'),
  waveform: phosphor(Waveform),
  playlist: phosphor(Queue, 'fill'),
  playlistLine: phosphor(Queue),
  explicit: phosphor(Warning, 'fill'),
  faders: phosphor(Faders)
};

export function BrandMark({ size = 34, ...rest }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true" {...rest}>
      <path d={LOGO_PATH} fill="currentColor" />
    </svg>
  );
}

export function AppMark({ size = 42 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <path d={LOGO_PATH} fill="currentColor" />
    </svg>
  );
}
