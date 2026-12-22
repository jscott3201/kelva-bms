# Kelva design note: live equipment views

Status: written 2026-12-22 from the owner's decision of that day: live 3D equipment views arrive in v0.10 Sequences, the flat drawing stays as the fallback, and a tablet test in v0.7 Diagnose comes first and can still stop the 3D view (AIO-776, AIO-242). The other rules and figures below are the design lead's calls, open to review. A prototype was drawn and measured in a test browser ("What was checked"); nothing is built in `web/`.

## Summary

The equipment page opens with a picture of the unit whose parts do what the readings say: a fan turns when it runs, a damper stands at its position, air takes the colour of its measured temperature. A person sees the leaking valve before reading a number.

1. **One part, two drawings.** A fan is defined once, keyed by its Brick class. A flat symbol and a 3D shape are two drawings of that one definition.
2. **The site model decides what a unit has.** The picture is assembled from the unit's own parts. An air handler and a fan powered box use the same fan.
3. **Only a reading moves a part.** A command alone, an old value and a guess never do.
4. **Every value is also in a list.** The page loses nothing without 3D, without a pointer or with motion turned off.
5. **The picture never writes.** It has no command control.

It replaces the decision of 2026-12-20 that kept generated flat drawings as the only picture until after the first release.

## One part, two drawings

A **part definition** is checked data that ships with the node, beside the page templates. It is Kelva's own: presentation is not the library's business.

| Field | What it holds |
| --- | --- |
| Kind | `fan`, `damper`, `filter`, `coil`, `valve`, `flow_pickup`, `sensor` |
| Classes | The Brick classes that pick it. `Fan`, `Supply_Fan`, `Return_Fan` and `Exhaust_Fan` all pick the fan. The most specific match wins, so `Heating_Coil` picks the coil with its heating marks |
| Roles | The point roles that show the part exists when the site model has no row for it |
| Readings | Which point drives which effect ("What a reading does") |
| Flat symbol | The SVG symbol, with the places its values stand |
| Shape | The names of its pieces in the part kit, and the axis each moving piece turns or slides on |

One function takes a unit's parts, its accepted points and its live values and returns the **drawing state**: per part, whether it runs, its position, its colour, its quality, its age, its words. Both drawings read that state and nothing else. Neither reads a point, judges quality or knows a fault, so the two cannot tell different stories, and the state is tested without a graphics card.

## What the picture shows

**Which parts.** A part is drawn when one of these holds, and never because units of that kind usually have one:

- the published site model has an equipment row whose parent is the unit and whose class picks a definition ([site-model.md](site-model.md), `equipment.parent`);
- an accepted point owned by the unit has a role that names the part, such as a supply fan status held on the air handler itself. A row and a role for the same part make one part.

A proposed fact draws nothing until a person accepts it.

**In what order.** The page template of an equipment kind gains an **air path**: the ordered places air passes, each naming a part kind or class, some optional. The order is stored nowhere else today. A site that copies a page template may change the order in its copy (AIO-297, v0.10). A part that fits no place is listed under the picture as "not placed in the picture".

**More than one.** Two parts for one place are drawn side by side, up to four. Past four, the first four are drawn with "and 2 more", and the list holds them all.

**Fan powered boxes.** Brick has no class for one, so a terminal unit is drawn with a fan when it has a fan part. Whether the fan stands in the primary air (series) or beside it (parallel) is a fact about the site. When the accepted template does not record it, the fan is drawn apart from the air path with the words "arrangement not recorded", and no air is drawn through it.

**What is only drawing.** Casing, ducts, drain pan and actuators carry no reading. They are drawn in one quiet tone and never change. A person who asks for the list does not see them there.

The first kinds are air handlers and terminal units (`vav`, `fpb`, `fcu`). A new kind needs its air path and its missing pieces, and no change to the drawings.

## What a reading does

| Part | Reading | Effect |
| --- | --- | --- |
| Fan | Run status | Decides whether the wheel turns at all |
| Fan | Measured speed | Sets how fast it turns. With no measured speed a running fan turns at one fixed slow rate and says "speed not measured" |
| Damper | Measured position | Sets the blade angle |
| Damper, valve | Command | An outline where it was asked to be, only while it differs from the measured position by more than 5 % |
| Valve | Measured position | Fills the gauge on the valve |
| Coil | Air temperature before and after | Tints the coil by the measured change, with the number |
| Filter | Pressure drop against its limit | Darkens the filter. With no limit recorded it shows the number alone |
| Air | A temperature sensor in that stretch | Colours that stretch, and no other |
| Air | Measured airflow | Moves the marks in the air |
| Any part | An open fault case that names one of its points | Takes the colour of the case's severity, with an icon and the case's title |

- **Which readings count.** Status, speed and position come from a feedback point. A command point drives the outline and nothing else. The status and the command of one actuator are matched by their pairing row ([site-model.md](site-model.md), `pairing`).
- **No status point.** A fan with a measured speed or a measured airflow turns from that, and says which. A fan with a command alone stands still with "commanded on, not confirmed".
- **Readings that disagree.** Status off with a measured speed above zero draws the wheel still and shows both values. Judging a disagreement is a fault rule's work.
- **The turning is a sign, not a measurement.** The wheel turns between 0.2 and 1 turn a second whatever the real speed. Nothing flashes.
- **Position with no feedback.** The part is drawn in its rest pose, hatched, with "position not measured".
- **Quiet when normal.** Parts are neutral. Severity colours are kept for faults, as [workspace-theme.md](workspace-theme.md) has them.

## When a value is not known

| The value is | The part | The words |
| --- | --- | --- |
| Stale or bad | Stops where it is, turns grey and hatched | The value, the quality word and its age |
| Never read, or the point is missing | Rest pose, hatched | "Not measured" or "never read" |
| Read, but the page is not live | Everything stops and greys, as every value on the page does ([operator-workspace.md](operator-workspace.md), "Live data and the “not live” rule") | The page's band |
| From a point whose meaning is only proposed | Not used by the picture | Listed with "not confirmed" |

The grey of "not known" and the neutral colour of air at a normal temperature are different tokens, checked for contrast against each other. Hatching carries the same meaning without colour.

A unit with no part to draw shows no picture: the page opens with its values by role and the 24 hour trend, as every other class does.

## On the page

- **Two drawings, one place.** A switch offers 3D and flat, kept as a personal preference. 3D opens first on a device where it runs well, by the results of the tablet test. Until the test says so, a phone opens the flat drawing first.
- **The list.** Under the picture stands every part with every value, in air order, in the page itself. It is the text alternative, the keyboard path and the print. Selecting a part in the list marks it in the picture, and the other way round.
- **Labels are page text.** A value beside a part is an element of the page, not paint in the scene, so it can be read, enlarged and copied. When labels do not fit, the picture keeps the one that matters most for each part and the list keeps them all.
- **Motion.** A "Pause motion" button stands on the picture, because motion that starts by itself and runs on must be stoppable (WCAG 2.2, 2.2.2). A person whose system asks for less motion gets a still picture; states are then told by pose, colour and words.
- **Turning the view.** A person may turn and zoom the 3D view with pointer, touch or keyboard; one button brings it back. The page still scrolls when a finger drags across the picture: two fingers turn it.
- **Links, not acts.** A part links to its points and to its open case. A write starts from the command dialog, as everywhere.
- **While the page is open.** A new site revision that adds, removes or moves a part rebuilds the picture; the view a person turned to stays.

## Without 3D

The flat drawing stands in, with one line that says why, when any of these holds:

- the browser has no WebGL 2, or refuses it;
- the browser drops the picture. It is asked for once more, and after a second loss in the same visit the flat drawing stays;
- the 3D code or the kit fails to load, or takes more than 10 seconds;
- the high contrast theme is on, until the 3D view has been checked in it.

None of these is an error to the person, and none hides a value.

## How the 3D view is built

| Piece | Choice | Why |
| --- | --- | --- |
| Scene | React Three Fiber 9 on Three.js, both MIT | One React component per part, in the application the workspace already is. Version 10 is a beta with breaking changes |
| Shapes | One binary glTF file, the part kit | Drawn once, reused by name |
| Casings, ducts, air, gauges | Made in code | Their size depends on which parts a unit has |
| Drawing | On demand: a frame only when something moves or changes | A still unit costs nothing |

A viewer that only plays animations stored in the model file cannot be driven by live values, and a second engine beside React adds size and nothing the view needs.

**Browser safety.** The view keeps the content security policy as it is: no inline script, no `eval`, and no `wasm-unsafe-eval`. So the kit uses no mesh compression that needs a WebAssembly decoder; the node's ordinary compression does the work. The code and the kit come from the node. The view opens no connection of its own and reads values only from the page's stream.

### The part kit

The kit is a file in the repository, not something a node or a browser makes. The node never needs a drawing tool, the internet or an AI to show a part.

- **Pieces.** One named mesh per piece, in metres, each with its own origin. A piece that moves turns or slides about that origin. A piece carries geometry only: no texture, no animation, no text.
- **Sources.** Each piece is drawn in a computer-aided design tool that keeps the part as text. The repository holds that text, the script that turns the tool's exports into the kit, and the kit. The exports, about 10 MB, are not kept; their digests are.
- **The record.** For every piece: name, source file, digest of the export, bounds, triangles, who drew it, with which tool and version, on what date, and its licence.
- **Origin and licence.** Shapes are generic and drawn for Kelva under its own licence, `MIT OR Apache-2.0`. A manufacturer's model, or a shape traced from one, is not taken. The owner confirms the licence line before the first build that ships the kit (AIO-1061).
- **The check.** The gate refuses a kit that does not match its record, a part definition that names a piece the kit lacks, and a file over a limit.

### Limits

| What | Limit | Seen in the prototype |
| --- | --- | --- |
| Part kit, compressed | 300 KB | 121 KB, 23 pieces |
| 3D code, compressed, loaded only with a picture | 300 KB | 269 KB |
| Triangles in one unit | 100,000 | The kit's 23 pieces hold 16,066 together |
| Draw calls in one unit | 200 | About 119 |
| Pixels | Twice the page's at most, and lowered while frames are late | Not tuned |

Both files sit outside the workspace's budget for the first load. The limits are the design lead's guesses, and the tablet test corrects them.

## The tablet test

AIO-776, in v0.7 Diagnose, answers one question before the view is built: does it run well enough on the devices people hold? A throwaway page draws an air handler and a fan powered box with values that change once a second, and measures itself. A person runs it on a 10 inch tablet at least three years old, a mid-range phone, and a base target box ([performance-budget.md](performance-budget.md)) with its own screen. A desktop browser or an emulated device does not count.

| Measure | Pass |
| --- | --- |
| Moving, over 60 seconds | 95 of 100 frames within 33 ms |
| First open on site Wi-Fi, page to picture | Within 3 seconds |
| Nothing moving | No frame drawn |
| Left open 30 minutes with values changing | No reload, no lost picture, memory not still climbing |
| Switching units 20 times | The picture returns every time |

- **The tablet passes:** the 3D view goes ahead in v0.10.
- **The tablet misses:** one round of cuts (fewer pixels, no shadows, simpler pieces) and the test again. A second miss stops it. v0.10 then ships the flat drawing alone, and AIO-1061 and AIO-1063 leave the release.
- **The phone or the box misses:** that device opens the flat drawing first. It does not stop the 3D view.

A change to a mark after the numbers are in is the owner's. The results are written here.

## Work and releases

| Issue | What it delivers | Release |
| --- | --- | --- |
| AIO-776 | The tablet test and its results | v0.7 Diagnose |
| AIO-242 | Part definitions, the air path, the drawing state, the flat drawing and the list | v0.10 Sequences |
| AIO-1061 | The part kit, its record and its check | v0.10 Sequences |
| AIO-1063 | The live 3D view | v0.10 Sequences |
| AIO-1062 | A site's own scanned or supplied model of a unit | After the first release, not scheduled |

AIO-242 does not wait for the test: the flat drawing ships either way.

## What this asks of others

Nothing blocks v0.10. Two things would make the picture richer, and are asked in their own repositories:

- **Ontology:** a class for a fan powered box, and one for its series and parallel arrangement.
- **Library:** point dictionaries that name coils and filters as parts, as they already do for fans, dampers and valves.

## What was checked

On 2026-12-22:

- The kit was made and drawn in a throwaway page: an air handler and a fan powered box from one file, the second using 11 pieces of the first and 3 of its own. The page also drew the flat version and the list.
- In a test browser with software graphics, at 1,440 and 390 pixels wide, light and dark: running, stale, missing and faulted states; no WebGL; reduced motion. No frame was drawn while nothing moved.
- npm: three 0.188.0, @react-three/fiber 9.8.2 and @react-three/drei 10.7.9, all MIT.
- Brick 1.5.0 as the ontology pins it, and the library's fan powered box dictionary, for the classes and gaps named above.

Not checked: any real tablet, phone or box; frame rate; memory over time; the high contrast theme; a screen reader; the "Pause motion" button, which the prototype does not have.
