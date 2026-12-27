# PiHome dashboard design system

Design for a glance across the room and a tap at arm’s length. On the 7-inch, 800 × 480 touchscreen, the most important reading should be obvious before the viewer reads a label. Give each module one clear job and leave space between jobs.

## Visual direction

- **Palm OS 1–2 and Handspring Visor** inspire compact labels, simple outlines, direct controls and unmistakable black-and-white selection states.
- **Analogue Pocket OS** inspires crisp type, precise alignment and generous empty space around the primary information.
- **Teenage Engineering** inspires the orderly grouping of a physical instrument. Keep units next to readings and controls close to what they change.

Let the retro character come from the typography and interaction. Skip simulated LCD texture, hardware bezels, gradients, shadows and decorative animation.

## Shared visual defaults

Use a white canvas with black text. Reserve gray for hierarchy and black fills for emphasis. The dashboard should remain fully legible in monochrome.

| Role | Value | Use |
| --- | --- | --- |
| Paper | `#FFFFFF` | Canvas and text on black |
| Ink | `#000000` | Readings, labels, icons, control outlines and selected fills |
| Secondary | `#555555` | Units, timestamps and supporting text on paper |
| Rule | `#BFBFBF` | Optional dividers between groups |
| Surface | `#EEEEEE` | Occasional grouping behind related items |

### Typography

Use the two bundled faces in `assets/fonts` across all modules. Load them through the shared UI so the Pi and preview use the same fonts.

- **Primary — Jersey 10 Regular.** Use its square pixel shapes for prominent readings. The clock uses 66 px type. Align the first digit’s visible left edge with the weekday. Center the remaining digits in fixed-width slots to prevent movement.
- **Secondary — IBM Plex Mono Medium.** Use 16 px for dates, units and supporting text, and 20–24 px for controls. Keep labels short. Use uppercase for all button labels, such as `TAKE A REST` and `RESTART`. Use sentence case for other labels unless specified otherwise.

The clock sits 16 px from the top and left edges. Show local 24-hour time as `09:05` with a steady colon. Set the date below in secondary gray with uppercase weekday and month abbreviations, as in `MON, DEC 28`. Omit seconds and the year to keep the module compact.

### Layout and interaction

- **Spacing** — Work in 4 px increments. Start with 16 px outer margins, 16 px between modules and 8 px between related elements. Align neighboring labels and value baselines. Use whitespace first, then a single divider if grouping remains unclear.
- **Geometry** — Use square corners, simple silhouettes and 1 px rules. Align strokes to the pixel grid. Use 2 px strokes for small icons that need more weight. Avoid boxing every module.
- **Touch** — Give each target at least 48 × 48 px with 8 px between targets. Show immediate feedback on press. Use a persistent black fill with white text for selection and a label or check mark when the state could be ambiguous. Keep actions usable without hover.
- **Transitions** — Animate transitions whenever possible. Use brief, eased motion to show where elements enter and leave. Keep nearby readings steady and touch targets aligned with their controls throughout the motion.
- **Updates** — Change the affected reading in place. Avoid flashing, scrolling labels and layout shifts. Show an em dash for a missing value. If keeping a stale reading, label it with its last update time. Keep errors and retry controls inside the affected module.

## Component boundaries

Build each dashboard module as an independent Rust component. Keep its layout, drawing, wording, interaction state, data formatting and refresh rules together. A change to one module should be testable without running its neighbors.

| Owner | Responsibilities |
| --- | --- |
| Dashboard | Arrange components, assign bounds, route input and coordinate redraws. |
| Shared UI | Provide palette, type and spacing constants plus reusable drawing and control primitives. |
| Component | Accept explicit data and time inputs, update local state, handle local taps, emit actions and draw within its bounds. |
| Host | Supply time, data and device access. Execute requested actions and pass results back to the component. |

Keep drawing free of I/O and state changes. Save the Cairo context, translate to the component origin, clip to its bounds and restore the context after drawing. Use the same local coordinates for drawing and hit testing. Keep the Rust renderer shared between SDL and the browser preview.

For example, a weather component decides when a reading is stale and how to display it. A tap on `RETRY` emits a refresh request. The host fetches the reading and returns the result. The dashboard only needs to know where the component sits.

## Before adding a module

1. Identify its primary reading or action. Move secondary details out of the first view if they compete with it.
2. Render it alone with sample inputs, including the longest expected label, missing data and any pressed, selected or error states.
3. Check the full 800 × 480 frame in grayscale. Exercise the touch targets and confirm that updates leave neighboring modules unchanged.
