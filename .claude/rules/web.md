---
paths:
  - "web/**"
---

# web: the workspace

Source: [`docs/design/operator-workspace.md`](../../docs/design/operator-workspace.md) (AIO-175),
[`workspace-theme.md`](../../docs/design/workspace-theme.md),
[`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md) (AIO-176),
[`device-onboarding.md`](../../docs/design/device-onboarding.md) (AIO-871),
[`units-locale-time.md`](../../docs/design/units-locale-time.md) (AIO-408),
[`graph-views.md`](../../docs/design/graph-views.md) (AIO-258),
[`engineering-workflows.md`](../../docs/design/engineering-workflows.md) (AIO-1067),
[`equipment-views.md`](../../docs/design/equipment-views.md) (AIO-242) and the
owner decisions recorded on them. If a rule disagrees with a note or a later
decision, the note wins: tell the lead so this file is corrected.

- React 19, Vite and TypeScript, built into the node binary. The workspace talks to the node only
  through the generated API client.
- Organised by place (site, building, space, equipment, point) with a Now home page; services are
  lists scoped to the place.
- Now shows one "needs you" list ordered by urgency: the attention list's records plus every item
  due by a time (overrides ending, marks ending, follow-ups, one-offs today, rounds, node conditions),
  each with its one action; it reads those records and changes nothing twice (AIO-231). Open fault
  cases join the attention list at v0.5.2, in the node's order; a case that holds a posted alarm is one
  row with it, and a case without one has nothing to acknowledge (AIO-959).
- From v0.7.1 Now shows, above that list, one line per checkout run the person is in and that is not sealed:
  a link back to the run, no act, whatever place is selected, and never a run they are not in (AIO-254).
- A section or count whose service the node does not run yet says "not available", never "none" or 0;
  the shelved, suppressed and out of service counts read so until v0.7.1 (AIO-97, AIO-939).
- Workspaces (Operations, Engineering, Administration, Site summary) are chosen with a switch in the
  header; each has its own fixed section tabs, and the header's safety parts, the left rail's slot
  and the side panel are shared (AIO-773).
- One left rail, set by the section: the place tree in Operations and Site summary, the section's
  own tree in Drivers, Model, Sequences and Settings (the settings groups). Never a second navigation
  column beside it; where the rail holds another tree, place is a filter chip in the page head. The
  rail collapses to a 56 pixel icon strip, kept per person and workspace, and starts collapsed below
  1100 pixels (AIO-612).
- Site summary reads top to bottom: status sentence, "needs you", tiles, fixed and verified, times per
  company (AIO-240). The sentence comes from the note's table, worst row first; it never says
  "normally" with a stop switch tripped, a Critical alarm active, a restricted start, a failed backup
  or a figure not live. Sentence and "needs you" cover all the reader may read, whatever the rail has
  selected. "Needs you" is at most five rows of the Now list and a link to it, with no act.
- A closed month reads "as of" its close and describes the month, never the present. The node filters
  places and companies in the read; the page never hides a row itself.
- The side panel is one slot. From 1280 pixels it sits beside the main area; below that it lies over
  part of it and may cover page content and the page's own controls. It never covers the header, the
  status band, the section tabs, an open command or confirmation dialog, or the attention list, which
  keeps the panel beside it. Closing it uncovers the page; focus never rests on a covered control.
- Site, node state, attention counter, stop switches and the status band never fold. Site time folds
  below 1280 pixels, but shows in the header at every width while the page is not live; search to an icon below 1180, name to initials and logo to its mark below 1100 (phone: in the menu). Tabs that do not
  fit go into "More"; names are never cut short. A page head is one row (`operator-workspace.md`,
  "The shell").
- Landing pages: Operations on Now; Engineering on Drivers from v0.5.1, on the readiness board from
  v0.7.1; Administration on the stop switch reset page from v0.6, on People and roles from v0.8.1;
  Site summary on the summary. The order is the person's own landing choice (a preference, any tab they
  may still use), the role's own landing tabs, the workspace's landing tab, the first tab. Role landings
  are for a person whose only role beside Viewer is that one: a Security administrator lands on Sessions and access windows from v0.8.1 and on
  Security from v0.11.2 (read-only, no act of its own), an Auditor on Audit, an Analyst on Cases
  (the form that gives the role for energy sets the person's own choice to Energy); an Owner signs in to Site summary. Updates and backups is its own Administration tab, not part of the
  node page (`operator-workspace.md`, "The shell").
- Energy is Site summary's second tab (v0.11.1): Overview, Meters, Emissions and a page per meter. People
  whose work is energy land there. The meter tree is a table in the page. Its list holds energy
  decisions, never alarms. Under 95% measured (a guess), show the measured part and no comparison
  (`metering-energy-emissions.md`, "The energy pages").
- Engineering's Drivers tab replaces Import: a tree of compiled-in drivers, networks and devices;
  pages built from each driver's manifest; discover, review and enable inside each network; a simple
  and a detailed view per page, a personal preference, with the same records, acts and rights.
  Settings edits and enabling points are draft changes that publish; point writes go through
  command authority; a device action through command authority under its own right, inside
  engineering mode only where `remote-administration.md` lists it (`operator-workspace.md`, "Drivers").
- Drivers pages follow the onboarding rules: the scan page says it sends no writes, with its budget, expected time and a stop;
  profile matches show as a count with exceptions one at a time; enable shows poll load, history
  growth and each point's recording policy; the publish plan shows each changed network's request
  rate against its budget, warns from 85 % and shows the refusal above 100 % (AIO-869); network settings read-only until v0.7 Diagnose. A
  point with no accepted owner shows on its device page and in Drivers > Unplaced, a page beside the
  driver list. The device
  page carries the computed onboarding strip from v0.5.1; the Model tab arrives at v0.5.1 with
  classification review by equipment and naming rules as checked text, gains the allow list editor, slot survey and level table at v0.6 and
  template apply and bulk accept at v0.7.1; the guided "Add a device" flow (v0.7.1) stores no state of its own
  (`device-onboarding.md`).
- Air handler and terminal unit pages lead with the generated picture where the unit has parts (v0.10);
  every other equipment page, and a unit with no part to draw, shows key values by role and a 24 hour
  trend (AIO-242). Both drawings read one drawing state and decide nothing. 3D waits for the tablet test (AIO-776).
  - Only an ok feedback reading moves a part. A command draws an outline, never a position or a state.
  - A fan is running, off or not known, with the word beside it. Not known never looks like off.
  - Stale, bad, down, disabled, never read, or a device that says fault or out of service: grey and
    hatched, moving and colouring nothing. A position may stay where it last was, grey, hatched and
    with its age.
  - A point that could belong to two parts belongs to none: on an air handler, a status, speed, start
    command or damper position that does not say which fan or damper is only listed. A wheel stands
    still where status and speed disagree. Every value is also in the list. The picture never writes.
  - Closing the casing or zooming in hides no value, case or alarm.
  - `web/part-kit/`: its README says what a change renews.
- One point display everywhere: value, unit, quality, age, and who is in control (the level name).
- "Not live": after two missed heartbeats a red band shows and values grey out with their age.
- Writes show the plan first and wait for the node; no optimistic updates.
- Every graph is drawn by one component, `GraphCanvas` (React Flow with dagre), in edit, live, diff
  or replay mode. Only a program is edited on it; every other graph is generated and read-only. No
  canvas forces, overrides or commands a point: a write links to the command dialog.
- Every graph has a list twin holding the same facts (a program's text form, or a table): it is
  the keyboard and screen reader path and a phone's first view. Connector types differ by shape as
  well as colour; canvases use the `--flow-*` tokens and stay quiet unless something is abnormal.
- The block palette comes only from the engine catalog at the node's pin, with an origin badge per
  block. Frames, notes and folds live in the layout record, outside the program key and the
  content id. React Flow loads only on pages that draw a graph; every drag has a single-pointer
  alternative (pick, then click the target). Editing and replay come at v0.10.1.
- A phone approves a proposal only for an act it already offers directly; any other proposal can be
  read and rejected there (AIO-243). Every page head has a help link, under
  `/help/`, to its guide page or the nearest guide section (AIO-612).
- Units, locale and clock format are personal settings on the node. Layout choices (rail, simple or
  detailed, theme) stay in the browser under the person's id until v0.8.1, then on the node (AIO-484).
- Occupants (v0.5.2) is an Operations tab after Schedules. It holds Comfort calls, and gains a Requests list at v0.16. Ending
  a request shows the node's plan first, which says whether the air keeps running for others. The
  occupant reference and caller text show only with the right to them. Request types are edited on
  their own page in Settings (`occupant-services.md`).
- Phones use the same responsive workspace, installable, with no offline building data. A phone keeps
  only the person's own unsent observations, instrument readings, notes and photos, sent once with
  the time typed and the time received. Commands, test writes, releases, acknowledgements,
  approvals, sign-offs, the stop switches and configuration changes never wait on it. It sends only
  from an open page, never from the service worker, and a late item changes no verdict (AIO-935).
- My visit (v0.9) lists one person's jobs, held items and acts from the node's own reads and keeps no
  copy. Finish visit releases nothing by itself (AIO-945).
- Units: a site default with a per-person override. English only, through catalogues.
- Clock, number and date formats come from the site locale (`en-US`: 12-hour clock), which
  each person may override. Times show in site time with zone offsets taken from the node, never
  from the browser's own zone data.
- A typed number is parsed in the person's locale and the plan shows the number understood ("1,5"
  is 1.5 in de-DE and 15 in en-US). A typed time in a skipped hour is refused with the first valid
  time offered; in a repeated hour the picker shows both offsets. The locale's clock replaces the
  theme's fixed 24-hour default.
- WCAG 2.2 AA for every screen.
- The workspace works with AI off; AI text is labelled, never the only way to know. From v0.11
  proposals and remarks are rows on Now, below the alarms
  ([note](../../docs/design/assistant-and-operator.md)).
- Parts are shadcn/ui components on the React Aria base, styled with Tailwind. Every colour, size
  and font comes from the theme's `tokens.json` through generated CSS; none is written into a part.
- Build a part to its props in `docs/design/workspace-theme/components.d.ts` and its look in
  `reference/` and `prototypes/`. Where a picture and a note disagree, the note wins.
- Colour is never the only signal: priorities have shapes, states have words. Pages open in
  the Simple view.
- Red is for stopping, failing and deleting. Release is a plain button: lowering authority is
  the safe direction, never held back.
