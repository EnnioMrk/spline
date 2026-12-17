# Motion Specification

**Status:** implemented in `src/ui/motion.ts`. `docs/motion-audit.json` is the generated token audit from `src/ui/motion.ts`. `test/motion.test.ts` checks the token values when run separately. This document records no motion capture pass. Run motion verification separately.

Spline uses Framer Motion across the scenes and overlays, plus CSS keyframes and several canvas and WebGL loops. This document defines the shared motion system and the required animation behavior.

Do not invent a new curve or spring for one component. Add a named motion to `src/ui/motion.ts` and use it everywhere the same motion appears.

## 1. Shared easings

| Name | Value | Typical use |
| --- | --- | --- |
| Calm / primary | `cubic-bezier(0.22, 1, 0.36, 1)` | Page entry, drawer, fullscreen, popup content, dialogs, cover fades, profile |
| Swift | `cubic-bezier(0.16, 1, 0.3, 1)` | Search slide, search dim |
| Snap | `cubic-bezier(0.32, 0.72, 0, 1)` | Notch status, settings reveal, accent transitions |
| Material standard | `cubic-bezier(0.4, 0, 0.2, 1)` | Skeleton sweep, notch exit |
| Drag move | `cubic-bezier(0.2, 0, 0, 1)` | Queue row shift while dragging |

## 2. Shared springs

| Name | Stiffness | Damping | Mass | Use |
| --- | --- | --- | --- | --- |
| Popup morph | 520 | 41 | 0.8 | Search bar and island, mini player popovers |
| Thumb / track | 400 | 30 | 0.8 | Timeline and volume track thickness and color |
| Toast deck | 480 | 38 | 0.8 | Toast entry and stack settle |
| Pointer float | 520 | 40 | 0.5 | Tooltip follow |
| Pill tabs | 450 | 32 | 1 | Pill and preset tabs |
| Settings nav | 520 | 40 | 1 | Settings sidebar active pill |
| Segmented | 500 | 38 | 1 | Segmented controls, shortcut scope tabs |
| Search filter | 450 | 35 | 1 | Search result filter pill |
| Notice | 420 | 34 | 1 | Human check and similar notices (mostly dropped) |
| Soft select | 400 | 30 | 0.8 | Volume track |

Popup morph is critically damped (`damping = 2 * sqrt(stiffness * mass)`). It must settle without overshoot.

## 3. Named transitions

### 3.1 Page and shell

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-SHELL-01 | App shell mount | Opacity 0 -> 1 | 200 ms `ease-out` |
| M-SHELL-02 | Route entry (non-kept page) | Opacity 0, translateY 6 px -> 1, 0 | 200 ms Calm |
| M-SHELL-03 | Kept page re-shown | Replay M-SHELL-02 without a lasting transform | 200 ms Calm |
| M-SHELL-04 | Main page width cap to queue | `clip-path` right inset 0 -> 446 px, 14 px rounding | 280 ms Calm |
| M-SHELL-05 | Queue drawer | TranslateX 446 px -> 0, exit reverse | 280 ms Calm |
| M-SHELL-06 | Fullscreen overlay | TranslateY 100% -> 0, exit reverse | 280 ms Calm |
| M-SHELL-07 | Fullscreen shell hide | Shell becomes hidden after overlay entry completes | After 280 ms |
| M-SHELL-08 | Header hide in fullscreen | Opacity 1 -> 0 | 220 ms `ease-out` |
| M-SHELL-09 | Cover backdrop crossfade | Layer opacity 0 -> 0.38 or 0.55; old layer out | 380 ms `ease-out` |
| M-SHELL-10 | Boot reveal | Native hidden by theme; Spline fades with shell | No extra intro animation |

### 3.2 Rail and icon controls

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-RAIL-01 | Nav item press | Scale 1 -> 0.96 | 150 ms |
| M-RAIL-02 | Nav item hover / active | Background and icon opacity | 150 ms `ease-out` |
| M-RAIL-03 | Sidebar cover press | Scale 1 -> 0.96 | 100 ms |
| M-RAIL-04 | New sidebar item | Entry animation class; settled items stay still | 180 ms CSS transition |
| M-RAIL-05 | Logo press | Scale 1 -> 0.95 | 150 ms |
| M-ICON-01 | Action icon press | Scale to 0.94 or 0.95 | 150 ms |
| M-ICON-02 | Active popover icon | Scale 1 -> 1.08, springy curve | 200 ms `cubic-bezier(0.34, 1.56, 0.64, 1)` |
| M-ICON-03 | Play button hover / press | Scale 1 -> 1.05 on hover; 1 -> 0.96 on press | 150 ms `ease-out` |

### 3.3 Search

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-SRCH-01 | Search open, bar shell | Button rectangle -> bar rectangle, radius 9 -> 8 | Spring 520/41/0.8 |
| M-SRCH-02 | Search open, content | Opacity 0, blur 6 px -> 1, 0 | 160 ms `ease-out`, 70 ms delay |
| M-SRCH-03 | Search close, bar shell | Bar -> button rectangle, opacity 1 -> 0 with delay | Same spring; opacity 100 ms with 120 ms delay |
| M-SRCH-04 | Search close, content | Opacity 1, blur 0 -> 0, blur 6 | 80 ms `ease-in` |
| M-SRCH-05 | Search open, results island | Starts as 8 px sliver under bar, expands to results size | Same spring; content M-SRCH-02 |
| M-SRCH-06 | Search slide mode | Bar opacity 0, y -12, scale 0.99 -> 1, 0, 1 | 180 ms Swift |
| M-SRCH-07 | Search dim | Opacity 0 -> 1 on black/20 layer | 220 ms Swift |
| M-SRCH-08 | Loading icon swap | Search icon and spinner crossfade and scale 0.8 <-> 1, mode wait | 100 ms |
| M-SRCH-09 | Clear button | Opacity 0, scale 0.85 -> 1, 1 | 120 ms |
| M-SRCH-10 | Filter pill | Shared layout indicator moves to new tab | Spring 450/35 |
| M-SRCH-11 | Filter label change | Old label out and new label in with y 4 px and blur | 120 ms |
| M-SRCH-12 | Search re-open | Query is retained for 60 seconds, then clears without animation | Timed |

### 3.4 Dialogs, menus, tooltips, toasts

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-OVL-01 | Dialog backdrop | Opacity 0 -> 1, exit reverse | 200 ms |
| M-OVL-02 | Dialog panel | Opacity 0, scale 0.97, y 10 -> 1, 1, 0; exit reverse | 200 ms Calm |
| M-OVL-03 | Dialog height change (where enabled) | Measured height -> new height | 220 ms Calm |
| M-OVL-04 | Dropdown / context menu | Opacity 0, scale 0.96, y -2 above trigger or +2 below -> rest; exit reverse | 100 ms `ease-out` |
| M-OVL-05 | Select popover | Opacity and y enter | 130 ms `ease-out` |
| M-OVL-06 | Tooltip | Opacity 0, scale 0.96 -> 1, 1; pointer follow lags | 140 ms Calm; 200 ms open delay |
| M-OVL-07 | Toast top entry | Opacity 0, y -20, scale 0.95 -> rest | Spring 480/38/0.8 |
| M-OVL-08 | Toast stack | Next cards y 8 and 15, scale 0.96 and 0.92, opacity 0.95 and 0.75 | Spring 480/38/0.8 |
| M-OVL-09 | Toast exit | Opacity 0, y -48, scale 0.92 | 180 ms `ease-in` |
| M-OVL-10 | Toast drag | Only top card; drag y; elastic 0.85 up / 0.08 down; dismiss under y -12 or velocity below -120 | Spring back or exit |
| M-OVL-11 | Notch status visibility | Opacity 0, y -12 -> 1, 0; exit reverse | Enter 400 ms Snap; exit 240 ms Material |
| M-OVL-12 | Window controls notch move | Shared layout element moves between header and fullscreen | 280 ms Calm |
| M-OVL-13 | Confirm pill / account roll | Text rolls with opacity sub-transition | 280 ms Calm; opacity 120 ms |
| M-OVL-14 | Progress bar | Width to new value | 700 ms smooth |
| M-OVL-15 | Tab content in settings | Opacity 0, y 6 -> 1, 0 | 160 ms Calm |

### 3.5 Mini player and fullscreen

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-PLAY-01 | Track change, cover | Old cover stays; new opacity 0 -> 1, then old removed | 250 ms Calm |
| M-PLAY-02 | Track change, text | Old y 0 -> -4, opacity 0; new y 4 -> 0, opacity 0 -> 1 in same grid cell | 200 ms Calm |
| M-PLAY-03 | Fullscreen track change, cover | Opacity 0, blur 8 px -> 1, 0; exit reverse | 200 ms `ease-out` |
| M-PLAY-04 | Timeline fill | Whole-second position steps; translateX moves | 600 ms Calm; 0 ms while dragging |
| M-PLAY-05 | Timeline / volume hover or drag | Track scaleY to factor (1.3 to 1.5 by size) and background change | Spring 400/30/0.8 |
| M-PLAY-06 | Volume fill | TranslateX follows level | 200 ms color; follow while dragging |
| M-PLAY-07 | Play/pause icon | Swap between Phosphor play and pause glyphs with a snappy spring scale and rotation | 520/41/0.8 spring; reduced motion swaps instantly |
| M-PLAY-08 | Heart like | Scale 0.6 -> 1.18 -> 1 | 320 ms `ease-out` |
| M-PLAY-09 | Popover open | Background expands from toggle rectangle to popup; content fades and unblurs | Spring 520/41/0.8; content 160 ms, 70 ms delay; out 80 ms |
| M-PLAY-10 | Popover without morph | Opacity 0, y 10, scale 0.985 -> rest | 160 ms Calm |
| M-FS-01 | Fullscreen column layout change | Cover and controls move to new flex layout | 500 ms Calm |
| M-FS-02 | Warp layer image change | Crossfade between source textures | 1000 ms |
| M-FS-03 | Warp layer reveal | Opacity 0 -> 1 after load, with extra 600 ms hold | 500 ms CSS fade |
| M-FS-04 | Lyrics track swap | Old canvas opacity 1 -> 0, pointer off; new 0 -> 1 | 220 ms `ease-in-out` |
| M-FS-05 | Lyrics active line | Line scale, opacity, blur transition to active values | 320 ms Calm; blur 320 ms ease |
| M-FS-06 | Lyrics line hover | Inactive line to scale 0.98, opacity 0.75, blur 0 | 320 ms Calm |
| M-FS-07 | Lyrics edge blur | Top and bottom fade layers fade with edge state | 450 ms Calm |
| M-FS-08 | Lyrics free scroll return | Wheel input stops follow; after 6 s, return to active line | 6000 ms timer; damped canvas follow curve |
| M-FS-09 | Lyrics loading dots | TranslateY 0 -> -4 -> 0 per dot with stagger | 0.8 s `ease-in-out` infinite |

### 3.6 Home

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-HOME-01 | Hero play/pause swap | Old y 0 -> -12, opacity 0, blur 3 px; new y 12 -> 0, opacity 1, blur 0 | 320 ms Calm; popLayout |
| M-HOME-02 | Start loading spinner | Scale 0.6 -> 1, opacity 0 -> 1; label blur and dim | 200 ms Calm |
| M-HOME-03 | Hint bubble | Opacity 0, y -4 -> 1, 0; exit reverse; layout changes glide | 200 ms Calm |
| M-HOME-04 | Hint Hide button reveal | Width 0 -> auto, opacity 0 -> 1 | 220 ms Calm |
| M-HOME-05 | Section entry after data | `page-enter` on the mixes block | 200 ms |
| M-HOME-06 | Skeleton exit | Block opacity 1 -> 0 after a 400 ms hold; unmount after transition | 300 ms `ease-out` |
| M-HOME-08 | Blend settings style status | Loading -> loaded or error, y 6, opacity | 260 ms Calm; exit 160 ms |
| M-HOME-09 | Discovery highlight | TranslateX to selected third | 250 ms Snap |
| M-RIBBON-01 | Continuous ribbons | Prism ribbons orbit on harmonic paths; smooth energy toward playing 1 / idle 0 at rate 5; hover at rate 8; phase speed 0.55 idle, faster when active or hovered | 24 fps idle, 60 fps active/hover; DPR cap 2 |
| M-RIBBON-02 | Reduced motion ribbons | Draw one static frame, no loop | Immediate |

### 3.7 Queue

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-QUE-01 | Drag row | Dragged row floats; drop placeholder at target; other rows shift one row height | 180 ms `cubic-bezier(0.2, 0, 0, 1)` |
| M-QUE-02 | Remove row, fading row | Opacity 0, translateX -6 px, scale 0.98, blur 4 px | 180 ms Calm |
| M-QUE-03 | Remove row, rows below | Shift up 68 px after a 90 ms delay | 260 ms Calm |
| M-QUE-04 | Undo restore | Reverse M-QUE-02 and M-QUE-03 with delay offset | 180/90/260 ms sequence |
| M-QUE-05 | Auto-scroll | Scroll near top or bottom edge during drag | RAF, max 18 px per frame |

### 3.8 Artist, cards, and secondary motion

| ID | Trigger | From -> to | Timing |
| --- | --- | --- | --- |
| M-ART-01 | Artist banner image | Fade in and out on image change | 400 to 450 ms Calm |
| M-CARD-01 | Song card hover | Background color and play-icon swap | 150 ms |
| M-CARD-02 | Row press | Scale 1 -> 0.99 or 0.96 depending on row | 150 ms |
| M-CARD-03 | Card context menu | Dropdown transition | 100 ms |
| M-ART-02 | Artist popular list expand | Opacity and scale for extra rows | 120 ms |
| M-PROF-01 | Profile modules load | Opacity 0, y 10 -> 1, 0 | 280 ms Calm |
| M-PROF-02 | Profile editor open | Dialog max-width grows by editor width plus gap | 300 ms Calm |
| M-ACC-01 | Accent / theme preview | Staggered color and preview transition | 160 ms Snap |
| M-SHORTCUT-01 | Shortcut recorder state | Key capture rows crossfade | 120 to 450 ms Snap |

## 4. Continuous motion

| Effect | Loop behavior | Pause rules |
| --- | --- | --- |
| PrismRibbons | Canvas prism ribbons: six orbit paths with travelling bright heads, layered glow strokes, harmonic contour wobble; 24 fps idle, 60 fps active or hovered; DPR cap 2 | Pause when not visible, window hidden, unfocused, or reduced motion. Draw once when reduced motion. |
| CoverVeil | WebGL separable Gaussian blur into FBO albums, then an original swirl-and-ripple veil pass with cover crossfade, prism bands, tint, vignette, and grain. Render at 0.5 scale, DPR cap 2, 30 fps cap. | Stop on fullscreen close. Suspend when window hidden or offscreen. Re-size after 300 ms settle. |
| Lyrics canvas | RAF-driven line layout, word fill, scroll spring, active index. Draw only dirty regions when possible. | Stop on fullscreen close or hidden. Return to active line after 6 s free scroll. |
| PageCoverBackdrop | Static images after crossfade. No continuous loop. | None. |
| Equalizer bars / mascot / Lottie | Not rendered in this build. These belong to dropped or host-only surfaces. | — |
| Skeleton | CSS `skeleton-breathe` 2.4 s and `skeleton-sweep` 2.2 s; Tailwind `animate-pulse` 2 s where used. | Disabled under reduced motion. |
| Spinners | Tailwind `animate-spin`; search spinner 1.5 px border; button spinners 2 px. | Under reduced motion, keep a static progress mark or slowed indicator. |

## 5. Reduced motion

Spline checks `prefers-reduced-motion` in CSS and in components. It follows these rules:

- Page entry and shell entry animations do not run.
- Search popup and mini player popovers use opacity only, not morph or slide.
- Lyric line transitions are off; active line still reads by color and weight.
- Skeleton shimmer stops; opacity stays at 0.6.
- Prism ribbons draw one static frame and do not loop.
- CoverVeil shows a still blurred cover instead of the animated warp layer.
- Pointer tracking still needs function. Keep tooltips anchored near the element.
- Never remove needed state feedback. Selection, hover, open, and error must stay visible without motion.

## 6. Motion test rules

1. Each named motion has one exported constant or factory in `src/ui/motion.ts`. Components do not inline different numbers for the same motion.
2. `test/motion.test.ts` checks the exported values against the motion table. Run the test separately.
3. `scripts/extract-motion-audit.mjs` writes `docs/motion-audit.json` from `src/ui/motion.ts`. Run it after a token change.
4. Record Spline at 60 fps with the same fixture state. Compare:
   - start frame,
   - 50% progress frame,
   - peak overshoot,
   - settle frame,
   - exit completion.
5. Allowed tolerance is one frame at 60 fps for discrete CSS transitions. Springs must settle without visible overshoot.
6. Test interruptions:
   - close search before the bar reaches full width,
   - open queue during a route change,
   - change track twice within 250 ms,
   - close fullscreen before entry ends,
   - drag a queue row and remove another row,
   - open a dialog from a dialog,
   - push three toasts and swipe the top one away.
7. Test at 60 Hz and 120 Hz displays or use a frame clock to verify time-based, not frame-based, durations.
8. A motion that cannot pass because the host browser differs is listed in the parity ledger with measured evidence.
9. Do not record a motion pass without a capture, recording, or test result. Run verification separately.
