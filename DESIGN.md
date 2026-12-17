---
name: Spline
description: A drafting sheet for a smoother Spotify, plotted point by point.
colors:
  ink: "#101522"
  ink-secondary: "#2b3446"
  ink-tertiary: "#4d5a70"
  paper: "#e7ecf5"
  paper-high: "#f2f5fb"
  paper-deep: "#d7dfee"
  signal: "#3157ff"
  signal-deep: "#2548dc"
  signal-light: "#9dbbff"
  signal-ink: "#f4f7ff"
  registration: "#f25c33"
  plate: "#0b101d"
  plate-2: "#141b2c"
  plate-line: "#3f4a63"
  on-plate: "#eef2fb"
  on-plate-muted: "#a8b4cb"
  frame-bar-ink: "#e8eefc"
  footer-text: "#b4c0d8"
  footer-legal: "#a5b2ca"
  signal-hover: "#2b50e8"
  ink-hover: "#182033"
  ink-deep: "#050812"
  screen-black: "#050812"
typography:
  display:
    fontFamily: "Roboto Flex, Helvetica Neue, Arial, sans-serif"
    fontSize: "clamp(2.55rem, 4.42vw, 4.05rem)"
    fontWeight: 770
    lineHeight: 0.93
    letterSpacing: "-0.022em"
    fontVariation: "'wght' 770, 'wdth' 106, 'opsz' 120"
  headline:
    fontFamily: "Roboto Flex, Helvetica Neue, Arial, sans-serif"
    fontSize: "clamp(2rem, 3.5vw, 3.3rem)"
    fontWeight: 750
    lineHeight: 0.98
    letterSpacing: "-0.018em"
    fontVariation: "'wght' 750, 'wdth' 108, 'opsz' 96"
  title:
    fontFamily: "Roboto Flex, Helvetica Neue, Arial, sans-serif"
    fontSize: "clamp(1.3rem, 1.7vw, 1.6rem)"
    fontWeight: 740
    lineHeight: 1.05
    letterSpacing: "-0.01em"
    fontVariation: "'wght' 740, 'wdth' 106"
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, Segoe UI, Roboto Flex, system-ui, sans-serif"
    fontSize: "1.0625rem"
    fontWeight: 400
    lineHeight: 1.55
    letterSpacing: "0em"
  label:
    fontFamily: "Roboto Flex, Helvetica Neue, Arial, sans-serif"
    fontSize: "0.6875rem"
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: "0.1em"
  lyric:
    fontFamily: "Montserrat, system-ui, sans-serif"
    fontSize: "clamp(1.55rem, 3.1vw, 2.9rem)"
    fontWeight: 660
    lineHeight: 1.14
    letterSpacing: "-0.012em"
rounded:
  square: "0px"
  cut-sm: "8px"
  cut-md: "16px"
  cut-lg: "22px"
  dot: "50%"
spacing:
  "2xs": "4px"
  xs: "8px"
  sm: "12px"
  md: "16px"
  lg: "24px"
  xl: "40px"
  "2xl": "56px"
  section: "96px"
components:
  button-primary:
    backgroundColor: "{colors.signal}"
    textColor: "{colors.signal-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.cut-sm}"
    padding: "0 20px"
    height: "48px"
  button-primary-hover:
    backgroundColor: "{colors.signal-hover}"
    textColor: "{colors.signal-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.cut-sm}"
    padding: "0 20px"
    height: "48px"
  button-ink:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.signal-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.cut-sm}"
    padding: "0 24px"
    height: "54px"
  button-light:
    backgroundColor: "transparent"
    textColor: "{colors.on-plate}"
    typography: "{typography.label}"
    rounded: "{rounded.cut-sm}"
    padding: "0 20px"
    height: "48px"
  control-point:
    backgroundColor: "{colors.paper-high}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.dot}"
    size: "30px"
  control-point-active:
    backgroundColor: "{colors.signal}"
    textColor: "{colors.signal-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.dot}"
    size: "30px"
  copy-button:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.square}"
    padding: "0 11px"
    height: "32px"
  copy-button-plate:
    backgroundColor: "transparent"
    textColor: "{colors.on-plate}"
    typography: "{typography.label}"
    rounded: "{rounded.square}"
    padding: "0 8px"
    height: "26px"
  note-panel:
    backgroundColor: "{colors.paper-high}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.square}"
    padding: "20px 22px 22px"
---

# Design System: Spline

## Overview

**Creative North Star: "The Spline Drafting Table"**

Spline's public site is a live drafting sheet. A pale blueprint paper ground carries a fine 1 px measurement grid, and deep navy ink draws the sheet furniture: a top rail, a plotted spline curve, control-point handles, a title block, and cut-corner plates. A screenshot of the real interface sits on the sheet inside a dark cut-corner frame, pinned to the active control point, so the product is shown as a measured figure rather than a floating mockup.

The world comes from the tool the product name promises: a spline drawn through points. The visitor moves through three real interface states (Home dark, Fullscreen, Lyrics) by choosing one of three numbered control points on the curve. One cobalt signal carries the live state, the primary install action, and the download slab. Tiny ember registration marks act as printer's marks, never as decoration. The tone is technical, plain, and confident: it shows the interface, states the package facts, gives the install path, and names the host limits without hedging.

**Key Characteristics:**
- Pale blueprint paper ground (#e7ecf5) with a 24 px minor and 120 px major 1 px measurement grid.
- Deep navy ink type and rules; ultramarine cobalt as the single live signal; ember only in tiny registration marks.
- Hard square geometry with cut corners on frames, slab, title block, and markdraw plate, plus the circular Spotify mark. No rounded cards and no blur shadows.
- Three pinned local faces: Roboto Flex for display and technical labels, system UI stack for reading text, Montserrat only for lyric specimens.
- One authored motion: a damped spring that redraws the spline curve and moves the pinned frame; reduced motion swaps instantly.
- Real fixture-harness screenshots, labeled "Screens from the Spline fixture harness." and "Demo data, not a live Spotify session."

## Colors

The palette is a restrained press sheet: two neutrals (pale blueprint paper and navy ink), one live signal (cobalt), and one tiny registration accent (ember).

### Primary
- **Live Cobalt** (`{colors.signal}`): The single live signal. Fills the active control point, the primary install buttons, and the download slab field. It never appears as a passive decoration.
- **Signal Deep** (`{colors.signal-deep}`): The drawn curve segment from the Spotify node to the active control point, hover shifts on primary buttons, and the active-state marker beside "LIVE" pips.

### Secondary
- **Registration Ember** (`{colors.registration}`): Registration marks only. Corner bracket marks on the hero, the pin on the frame leader, the 9 px ledger squares, and the verification mark. Never used for text or large fills.

### Neutral
- **Blueprint Paper** (`{colors.paper}`): Page ground, rail, and sheet background. Cool blue-grey, never warm cream.
- **Paper High** (`{colors.paper-high}`): Plates that sit above the sheet: title block, note panels, markdraw, control-point dots, and handle knobs.
- **Paper Deep** (`{colors.paper-deep}`): Scrollbar track and quiet tonal steps.
- **Navy Ink** (`{colors.ink}`): Display type, body headings, 1.5 px section rails, primary outlines, dark buttons, and footer ground.
- **Secondary Ink** (`{colors.ink-secondary}`): Body paragraphs on paper.
- **Tertiary Ink** (`{colors.ink-tertiary}`): Technical annotations, captions, spec keys, and meta lines. It holds at least 5.8:1 on paper. Never use it on cobalt.
- **Plate Dark** (`{colors.plate}`): Frame interiors, terminal panel, and footer ground.
- **Plate Edge** (`{colors.plate-line}`): The 1.5 px clipped edge drawn behind every cut-corner frame.
- **On-Dark Ink** (`{colors.on-plate}`): Text on dark plates and footer actions.
- **On-Dark Muted** (`{colors.on-plate-muted}`): Frame coordinates, captions, and footer legal text.
- **On-Signal Ink** (`{colors.signal-ink}`): Light ink for text on cobalt: primary button labels, the skip link, active control-point labels, selected OS tabs, and heading, paragraph, and note text inside the download slab.
- **Frame Bar Ink** (`{colors.frame-bar-ink}`): Bright bar labels inside dark frames.
- **Footer Text** (`{colors.footer-text}`): Footer brand paragraph.
- **Footer Legal** (`{colors.footer-legal}`): Footer bottom links and legal text.
- **Signal Hover** (`{colors.signal-hover}`): Hover fill for primary buttons.
- **Ink Hover** (`{colors.ink-hover}`): Hover fill for the ink button on the download slab.
- **Ink Deep** (`{colors.ink-deep}`): Active press state for the ink button.
- **Dark Step** (`{colors.plate-2}`): Scrollbar tracks inside the dark command panel.
- **Screen Black** (`{colors.screen-black}`): Letterbox background behind framed screenshots before paint.

### Named Rules
**The One Signal Rule.** Cobalt marks the live state and the primary action only: the active control point, the live curve segment, the download slab, and the primary install buttons. It never decorates a passive section.

**The Registration Rule.** Ember stays inside marks of 16 px or smaller: corner brackets, the frame pin, ledger squares, and the verification mark. It never sets type and never fills a region.

**The Dark Plate Rule.** Dark ground appears only inside framed product plates, the terminal panel, frame bars, and the footer. It never becomes the page background.

## Typography

**Display Font:** Roboto Flex (variable width and weight, with Helvetica Neue and Arial fallbacks)
**Body Font:** System UI stack (`-apple-system`, `BlinkMacSystemFont`, Segoe UI, Roboto Flex, system-ui)
**Label Font:** Roboto Flex (uppercase technical labels)
**Specimen Font:** Montserrat (lyric specimens only)

**Character:** Roboto Flex carries the drafting-sheet voice: tight, heavy, slightly extended headings; uppercase tracked labels for measurements. The system UI stack keeps long paragraphs plain and readable and matches the desktop host. Montserrat appears only where the product shows lyrics, so the specimen strip echoes the real lyrics stage.

### Hierarchy
- **Display** (weight 770, width 106, `clamp(2.55rem, 4.42vw, 4.05rem)`, line-height 0.93, tracking -0.022em): The hero headline only, set as three explicit lines.
- **Headline** (weight 750, width 108, `clamp(2rem, 3.5vw, 3.3rem)`, line-height 0.98): Section headings. Each heading carries its own weight; no label sits above it.
- **Title** (weight 740, width 106, `clamp(1.3rem, 1.7vw, 1.6rem)`): Plate captions, step titles, note headings, and ledger row names.
- **Body** (system UI, 400, 17 px on desktop and 16 px below 640 px, line-height 1.55, measure up to 62ch for ledes): Paragraphs, steps, limits, and notes.
- **Label** (Roboto Flex, 600–700, 11–14 px, tracking 0.07–0.16em, uppercase): Rail links, buttons, frame bars, captions, spec keys, tags, and meta rows. Never below 11 px.
- **Specimen** (Montserrat, 660 and 500, `clamp(1.55rem, 3.1vw, 2.9rem)`, line-height 1.14): The fixture lyric specimen only.

### Named Rules
**The Three-Voice Rule.** Roboto Flex draws display and technical labels; the system UI stack sets reading text; Montserrat appears only on lyric specimens. Do not add a fourth face and do not substitute a system display face.

**The Label Floor Rule.** Functional labels, captions, and coordinates never go below 11 px, including on mobile. Numerals in data (coordinates, sizes, SHA-256, step numbers) use tabular figures.

**The Plain Heading Rule.** Headings speak alone. No kicker, eyebrow, or uppercase label sits above an h2. Section notes sit at the end of the heading row on desktop and are hidden on small screens.

## Layout

The sheet is capped at 1440 px with side padding `clamp(20px, 3.9vw, 56px)`. A 64 px sticky rail carries the lockup at left and the Install button at right. The body ground is a 24 px minor / 120 px major grid aligned to the viewport origin.

- **Hero (1100 px and wider):** One drafting sheet, `calc(100svh - 64px)` tall with a 880 px cap. The plot layer is capped at 1440 px and centered on the sheet; the copy block aligns with the capped sheet left edge; the frame sits at 52–56% of the plot width and 29–32% of its height so it never crosses the headline. A vertical margin annotation runs down the capped sheet left margin.
- **Hero (below 1100 px):** Copy stacks above the plot. The plot becomes a measured stage with height `min(100vw - 2*pad - 8px, 560px) * 0.625 + 290px` so the centered frame always fits under the curve.
- **Interface plates:** Twelve-column editorial grid on desktop: rows alternate an 8-column plate with a 3-column note (10–12) and a 3-column note (1–3) with an 8-column plate (5–12). Below 1024 px they stack in a single column with the text under the figure.
- **Download slab:** Two columns inside the cobalt field: lead copy and action at left, title block with file facts and SHA-256 at right. Single column below 1024 px.
- **Install and mark:** Two columns with the steps at left and terminal, script, rollback, and verification panels at right; the mark section pairs the construction plate with its text. Single column below 1024 px, with the mark text first on mobile.
- **Limits:** A two-column ledger table with a ember square before each row name. Below 640 px each row becomes a stacked block.
- **Spacing rhythm:** Section padding 96 px desktop, 80 px at 1024 px and below, 60 px at 640 px and below. Nothing relies on card gaps; rhythm comes from ruled section heads and large vertical intervals.

Responsive review widths: 1440, 1280, 900, 600, 390. No horizontal overflow at any of them.

## Elevation & Depth

There are no soft shadows in this system. Depth comes from hard-edged layering on a flat sheet: dark cut-corner frames sit over the paper ground and over the plotted curve; paper-high plates sit above the grid; pieced bars of ink (frame bars, title block header, terminal bar) cap the plates. The only `box-shadow` declarations are solid paper knock-out rings around the numbered control-point dots so the curve never crosses a numeral. The frame's 1.5 px edge is painted by a clipped pseudo-element behind the plate, not by a shadow.

### Named Rules
**The Flat Sheet Rule.** No blurred shadows, no glass, no backdrop blur, no gradient fills on UI surfaces (the only gradients are the 1 px grid hairlines and the tiny cut-corner notch on buttons). Depth is layering, never lighting.

## Shapes

Every container is a hard square or a square with chamfered (cut) corners. Circles appear only as the three control-point dots and the ember leader pin.

- **Cut corners:** The Spotify mark tile is a 48 px circle with three curved arcs. Frames cut top-left and bottom-right Frames cut the same opposite corners: 16 px on the hero frame, 18 px on plate frames, 14 px on the command panel. The download slab cuts 22 px, the title block 14 px on its bottom-right, and the markdraw plate 20 px. Buttons cut a 9 px bottom-right corner with a hairline diagonal; the copy button stays square.
- **Rules:** Section rails are 1.5 px ink; the rail bottom is 1.5 px; hairline separators are 1 px ink at 28–35% alpha; dark plates use 1 px `on-dark` rules at 10–20% alpha.
- **Control points:** 30 px dots centered in a 44 px hit box with a 1.5 px ink border and a 5 px paper knock-out ring. Active and hovered points turn cobalt with light ink numerals; active points add a second ink ring at 7 px and their name tag inverts to ink with light ink text.
- **Frames:** A frame is a bar (34 px) with a cobalt "LIVE" pip, a coordinate readout, the 16:10 screen, and a caption strip. No padding inside the plate; the media bleeds to the clipped edge by design.

## Components

### Buttons
- **Shape:** Hard square with a 9 px bottom-right cut corner and a 1.5 px ink border (8 px cut on the small rail button).
- **Primary:** Cobalt fill, light ink (`{colors.signal-ink}`) in Roboto Flex 700 (0.075em tracking), 48 px tall (54 px large, 38 px small), 20 px side padding (24 px large, 14 px small); an authored 1.8 px stroke icon leads or trails.
- **Hover / Focus / Active:** Hover shifts the fill to Cobalt Hover; active drops to Signal Deep. Label text stays light ink (`{colors.signal-ink}`). Focus-visible uses a 2 px ink outline at 4 px offset (light cobalt on the dark footer). On the cobalt slab, the ink button inverts to ink fill with light ink text; on the footer, the light button is transparent with an on-dark border and turns light cobalt with ink text on hover.
- **Rail button:** Small primary button, 38 px tall, always visible in the sticky rail.

### Control Points
- **Style:** Numbered 1–3 dots sitting on the plotted spline. Inactive: paper-high fill, ink numeral, ink border. Active: cobalt fill with light ink numeral and double ink ring; name tag inverted to ink with light ink text. Hover and active states use `{colors.signal-ink}` on cobalt.
- **Behavior:** Click, tap, or drag between points; arrow keys, Home, and End move selection and focus. Dragging along the curve hit-stroke scrubs between points. A damped spring (k = 130, c = 23) moves the points and frame; reduced motion snaps.

### Frame / Plate
- **Style:** Dark interior, 1.5 px `dark-line` clipped edge, cut top-left and bottom-right corners, uppercase 11 px bar with a 7 px cobalt pip, 16:10 screenshot, and an uppercase 11 px caption strip on the dark interior.
- **Hero variant:** Positioned by script; the crossfade shows only the active shot at rest; the outgoing shot fades over the incoming one for 0.42 s when motion is allowed. The frame is linked to the active point by a dashed 1.1 px leader that ends at a ember pin sitting in the cut corner.

### Title Block
- **Style:** Paper-high sheet with a 1.5 px ink border and bottom-right cut. Ink header bar with "Spline / Package" and "v0.1.0". Rows are 86 px key + value with 1 px separators; keys are 11 px uppercase tertiary ink; values are 14 px Roboto Flex. The SHA-256 is selectable as a block and paired with a copy button.

### Command Panel and Notes
- **Command panel:** Dark frame with a bar reading "Terminal — config + apply" and a compact copy button; commands are 13.5 px Roboto Flex at 1.8 line height with horizontal scroll on small screens.
- **Notes:** Paper-high panels with a 1 px ink border, 20–22 px padding, a 1.1rem Roboto Flex title, and 15.5 px body. The verification note uses a 1.5 px border and a ember registration mark in its top-right corner. No side stripes.

### Copy Buttons
- **Style:** Square, transparent, 1.5 px ink border (32 px tall for the title block; 26 px and 36% on-dark border with light ink inside the command bar). On success the label becomes "Copied", the background flips to ink (signal on the command bar) with light ink text, and the copy icon swaps to a check for 1.9 s. Focus-visible uses a light cobalt ring inside dark frames.

### Ledger (Limits)
- **Style:** Table with 11 px uppercase column keys over a 1.5 px rule. Row names are Roboto Flex 720 at 1.08–1.35rem preceded by a 9 px ember square. Body cells are 16.5 px system UI in secondary ink, capped near 68ch. On mobile rows become stacked blocks.

### Markdraw Plate
- **Style:** Paper-high plate with a 20 px top-left and bottom-right cut, a ruled header ("Mark / Construction", "1 curve · 3 knots · 1 playhead"), a 20 px grid field with dashed center axes and four corner tags, and a size strip showing the tile at 16, 24, 32, and 48 px.

## Do's and Don'ts

### Do:
- **Do** keep the ground on Blueprint Paper with the 1 px measurement grid; it is the sheet the whole page lives on.
- **Do** reserve cobalt for the active state and the primary action, and keep ember inside marks of 16 px or smaller.
- **Do** use the cut-corner geometry (opposite corners: top-left and bottom-right) on frames, slab, and markdraw plate, and keep every hairline at 1 px or 1.5 px.
- **Do** label every screenshot "Screens from the Spline fixture harness." and mark fixture data as demo data.
- **Do** state package facts exactly: version 0.1.0, 606,153 bytes, SHA-256 `7686f9a7ecc9385c1130b3c37538671971e8f23081c24ab645ca88ce4608c5bf`, and the real install commands. The app UI uses Phosphor Icons; the site's own inline SVG marks and illustrations stay local.
- **Do** keep functional labels at 11 px or larger and keep focus rings visible on paper, cobalt, and dark plates.
- **Do** switch instantly when `prefers-reduced-motion: reduce` is set: no spring, no crossfade animation, no smooth scroll.

### Don't:
- **Don't** add blurred shadows, glass panels, backdrop blur, gradient text, or rounded cards.
- **Don't** put a kicker, eyebrow, or uppercase label above a section heading.
- **Don't** use a dark page background or a neon-on-black treatment; dark belongs to framed plates and the footer only.
- **Don't** mix in a fourth typeface or use monospace as decoration; technical values use tabular Roboto Flex.
- **Don't** invent testimonials, user counts, benchmarks, or capabilities; state the host-only limits as they are.
- **Don't** draw fake EQ, speed, pitch, reverb, or key-lock controls.
- **Don't** ship a raster without provenance; `site/assets/shots/provenance.json` records how each screenshot was captured.
