// Player control icons rendered from Phosphor Icons.
// The icon swap keeps the existing smooth spring transition with motion.
import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { Pause, Play, SpeakerHigh, SpeakerLow, SpeakerSlash } from '@phosphor-icons/react';

export const ICON_PLAY = Play;
export const ICON_PAUSE = Pause;
export const ICON_VOLUME_MUTE = SpeakerSlash;
export const ICON_VOLUME_LOW = SpeakerLow;
export const ICON_VOLUME_HIGH = SpeakerHigh;

export function PlayerMorphIcon({
  icon: Icon,
  size,
  weight = 'fill'
}: {
  icon: any;
  size: number;
  weight?: 'thin' | 'light' | 'regular' | 'bold' | 'fill' | 'duotone';
}) {
  const reduced = useReducedMotion();
  const key = (Icon as any)?.displayName || (Icon as any)?.name || String(Icon);
  return (
    <span className="sp-player-morph-icon" style={{ width: size, height: size, display: 'inline-flex', alignItems: 'center', justifyContent: 'center' }}>
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.span
          key={key}
          style={{ display: 'inline-flex', alignItems: 'center', justifyContent: 'center' }}
          initial={reduced ? false : { opacity: 0, scale: 0.55, rotate: -18 }}
          animate={{ opacity: 1, scale: 1, rotate: 0 }}
          exit={reduced ? { opacity: 0 } : { opacity: 0, scale: 0.55, rotate: 18 }}
          transition={reduced ? { duration: 0 } : { type: 'spring', stiffness: 520, damping: 41, mass: 0.8 }}
        >
          <Icon size={size} weight={weight} aria-hidden="true" />
        </motion.span>
      </AnimatePresence>
    </span>
  );
}
