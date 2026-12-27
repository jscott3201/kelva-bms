# Workspace theme

**Issue:** AIO-175 (the operator workspace), with the import as its own build issue in the Web
workspace project. **Status:** accepted by the owner on 2026-12-19 after three review passes against
the [operator workspace](operator-workspace.md) and
[engineering and commissioning](engineering-commissioning.md) notes. **Crates and lanes:** `web/`
and `guide/` (`kelva-web`).

The theme is the workspace's look: colours, type, spacing, the parts every page is built from, and
nine screens drawn with them. It was drawn in a design tool, which builders cannot open, so the parts
a builder needs are copied into [`workspace-theme/`](workspace-theme/). Where the theme and a design
note disagree, the note wins and the theme is corrected.

## What the folder holds

| Path | What it is | How to read it |
| --- | --- | --- |
| [`tokens.json`](workspace-theme/tokens.json) | Every colour, shadow, font, size, space and radius, for the three themes `light`, `dark` and `contrast`, each with its use in words | The contract. Names follow shadcn's CSS variables (`background`, `foreground`, `primary`, `ring`…) plus Kelva's own (`ok`, `warn`, `stale`, `agent`, the priority and chart colours) |
| [`components.d.ts`](workspace-theme/components.d.ts) | The props of every part, typed | The contract for each part's surface: names, variants and states |
| [`reference/`](workspace-theme/reference/) | The design tool's preview code: plain React with `kv-` classes, and its style sheet split in two (`parts.css`, `pages.css`) | A picture in code: exact spacing, states and media rules. Not production code; nothing imports it |
| [`prototypes/`](workspace-theme/prototypes/) | The nine screens, rendered from the reference code with sample data | Layout and wording to review against, not a specification |

`reference/primitives.jsx` imports an `icons.js` that is not copied: the Lucide icons it held come
from the `lucide-react` package, and Kelva's equipment glyphs are in
[`equipment-icons.js`](workspace-theme/reference/equipment-icons.js), with the list of Lucide names
the parts use. The stop-switch mark there is Lucide's octagon (ISC) with a square in it, so the build
can draw it from `lucide-react`'s `octagon` instead. The Now picture says "the BMS" where the design tool's copy named a product.

## How `web/` builds it

Owner decision of 2026-12-19, confirmed on 2026-12-20: **shadcn/ui components on the React Aria
base** (`shadcn init --base aria`), styled with Tailwind CSS. The theme is revisited when the build
shows a reason.

- **Tokens.** `tokens.json` moves into `web/` and is the one source. A generator writes the CSS
  variables for the three themes and the Tailwind theme from it, and the guide's colours from the
  same file, so `guide/src/styles/kelva.css` stops copying values by hand. A generated file that
  differs from what the generator writes fails the gate.
- **Parts.** Each part in `components.d.ts` is built as a shadcn component or a Kelva part on React
  Aria, restyled to match `reference/` and the pictures. The `kv-` class names are not kept; the
  props are, unless a design note says otherwise.
- **Icons.** `lucide-react` for the Lucide names in `ICON_GROUPS` (the theme was drawn with Lucide
  0.468; a name that changed since is mapped once, in one place), and Kelva's glyphs as components.
- **Fonts.** IBM Plex Sans and IBM Plex Mono, self-hosted, as the guide already does. Numbers use
  tabular figures.
- **Charts and the canvas.** uPlot ([operator workspace](operator-workspace.md#building-blocks)) and
  React Flow (the shared graph canvas, [graph-views.md](graph-views.md)), styled from the tokens
  in `reference/charts.jsx` and `reference/flow.jsx`.

After the import `web/` is the source. The `reference/` folder is deleted by the issue that builds
the last part it shows, the pictures stay as the record of what was drawn, and a later change to the
look is a pull request that edits `web/` and this note together.

## Rules the theme already keeps

These were checked in review and stay true in the build.

1. **Every value is a token.** No colour, size or font is written into a part.
2. **Three themes, readable.** Every text pair in `tokens.json` passes 4.5:1, and the contrast theme
   is for people who need more. Print always uses the light theme, without chrome.
3. **Colour is never alone.** Priorities have shapes, states have words, quality has a tag, and
   forced-colour modes keep every border.
4. **Phones are the same workspace.** Below 640px the narrow rules apply, and touch targets are
   44px.
5. **Calm by default.** A page opens in the Simple view in Building mode and in the Detailed view in
   Engineering, and a person may choose per page. Simple shows badges only for exceptions, one mark
   per alarm, acknowledged alarms folded. The Detailed view shows the rest; the "why" panel and
   Detailed always show who is in control.
6. **Chart colours belong to the thing.** Series take `chart-1` to `chart-5` in a fixed order by
   entity, so a point keeps its colour when others are filtered out.
7. **Red is for stopping, failing and deleting.** Releasing an override lowers authority, is never
   held back, and is the node's own fail-safe ([command authority](command-authority.md)), so
   Release is a plain button. The equipment picture and `reference/parts.jsx` still draw it red; the
   build follows this rule, not the picture.
8. **Plain words.** No exclamation marks, no emoji, no marketing voice: "Not live since 09:42 EST",
   not "Connection lost!".

## The prototypes and the issues they inform

| Screen | Picture | Issues |
| --- | --- | --- |
| Now | [now.png](workspace-theme/prototypes/now.png) | AIO-231, AIO-228 |
| Now, AI off and not live | [now-ai-off-not-live.png](workspace-theme/prototypes/now-ai-off-not-live.png) | AIO-485, AIO-228 |
| Attention with alarm detail | [alarm-detail.png](workspace-theme/prototypes/alarm-detail.png) | AIO-95 |
| Equipment | [equipment.png](workspace-theme/prototypes/equipment.png) | AIO-234, AIO-236, AIO-242 |
| Phone: attention, not live | [phone-attention.png](workspace-theme/prototypes/phone-attention.png) | AIO-233, AIO-433 |
| Display and view preferences | [view-preferences.png](workspace-theme/prototypes/view-preferences.png) | AIO-228 |
| Integrator home | [integrator-home.png](workspace-theme/prototypes/integrator-home.png) | AIO-232, AIO-251 |
| Owner summary | [owner-summary.png](workspace-theme/prototypes/owner-summary.png) | AIO-240 |
| Phone checkout | [phone-checkout.png](workspace-theme/prototypes/phone-checkout.png) | AIO-254 |

Each screen carries a dashed "Early prototype" strip. Four show a site with AI on; with AI off the
Agents section, the Stop agents switch and the assistant paragraph go, and nothing else changes. The
Proposals section stays, for proposals between people.

## Not drawn yet

- **v0.8 and v0.8.1 forms:** put equipment in maintenance; take a point out of use (AIO-329).
- **v0.5.2 form:** log a comfort call, at phone width first (AIO-1252).
- **v0.6 forms:** change a setpoint; set a configured value over a selection, with a plan that shows
  each row before and after; the "changed from commissioned" list and drift report; manual samples in
  the trend and the history; the networks map and the capture viewer.
- **v0.10 forms:** sharing a value, and the page template editor.
- **The trend chart** still lacks labelled interpolation, a comparison period, live follow under the
  not-live rule, and 23- and 25-hour days.
- **Labels on the trend**: in the equipment picture "No data" and "Override" sit over the line;
  they need a place that keeps the line readable.
- **The two modes** (AIO-773; the modes and what each rail holds are the owner's decision of 2026-12-27, the rest the design lead's): the mode switch in the header, beside the site name, with its short label and its place on a phone; "Toolbox write mode is on" in the header of both modes; the rail of each mode, which are the building with the lists in Building and the tree in Engineering; the line with the path and the views. The strip of watched values on the boards has no release yet. What each holds is in [operator-workspace.md](operator-workspace.md), "The shell" and "Where each page lives", and `MODES` follows it. Every picture in this folder that shows a frame predates the modes and still draws tabs along the top: the frame of the note wins, and the page inside the frame still holds. `owner-summary.png` also shows an "Issues being handled" list and a "Who changed what" card, which the one-home-per-page rule leaves out.
- **The logo** (owner decision of 2026-12-22): the pictures and `AppHeader` in `reference/` show the name in capitals, "KELVA". The build shows the logo in its place, with the blocks and the name in the text colour around it (`foreground` in the header) and the chevron in `primary`, so it follows the three themes. `Logo` in `web/src/` draws it.
- **The one-list Now page** (AIO-231): `now.png` still shows a separate attention table and an overrides card. The note's order wins: stop switch state, one "needs you" list, then "since you were last here".
- **The "who is in control" badge** in its new words: a field schedule (observed or managed), "Outside" with no number over a virtual array, "Default" marked following on a shared point, and "Left at" a value. `ControlBadge` has them; no picture shows them yet.
- **Phone layouts** beyond the attention list: the equipment page and the alarm detail sheet.

Rule 1 has one known exception in `reference/pages.css`: the status band in print uses plain
`#000`, which the build replaces with a token.

Each is drawn before its issue is made Ready, and lands in this folder and the issue in the same way.

## Open questions the prototypes raise

- Should Now page sections fold past a few rows after a long weekend, with the count still shown?
- Does a technician at the unit want the equipment trend above the template sections?
- In compact mode, with the alarm panel open, acknowledging is from the panel only. Is that enough?

These are settled on the issue that builds the page, not here.
