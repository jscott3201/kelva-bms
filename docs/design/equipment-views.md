# Kelva design note: live equipment views

Status: written 2026-12-22 from the owner's decision of that day: live 3D equipment views arrive in v0.10 Sequences, the flat drawing stays as the fallback, and a tablet test in v0.7 Diagnose comes first and can still stop the 3D view (AIO-776, AIO-242). The other rules and figures below are the design lead's calls, open to review; the build lead's three reviews of the same day are worked in. A prototype was drawn and measured in a test browser ("What was checked"); nothing is built in `web/`. Amended 2026-12-23: the parts come in several kits, the first two are in the repository ahead of the view, each part has its flat symbol beside its shape, the kinds of part and the way each one turns are listed, and the owner confirmed the licence ("One part, two drawings", "The part kit"). Amended again that day: rooftop units, heat pumps and the water plant are drawn, a unit stands in a casing of sheet metal that opens toward the viewer, and selecting a part zooms in on it, which the owner asked for after trying it ("Looking inside", "On the page").

## Summary

The equipment page opens with a picture of the unit whose parts do what the readings say: a fan turns when it runs, a damper stands at its position, air takes the colour of its measured temperature. A person sees the leaking valve before reading a number.

1. **One part, two drawings.** A fan is defined once, keyed by its Brick class. A flat symbol and a 3D shape are two drawings of that one definition.
2. **The site model decides what a unit has.** The picture is assembled from the unit's own parts. An air handler and a fan powered box use the same fan.
3. **Only a reading moves a part.** A command alone, an old value and a guess never do. What is not known is grey, hatched and says so, and never looks like "off".
4. **Every value is also in a list.** The page loses nothing without 3D, without a pointer or with motion turned off.
5. **The picture never writes.** It has no command control.

It replaces the decision of 2026-12-20 that kept generated flat drawings as the only picture until after the first release.

## One part, two drawings

A **part definition** is checked data that ships with the node, beside the page templates. It is Kelva's own: presentation is not the library's business.

| Field | What it holds |
| --- | --- |
| Kind | `fan`, `damper`, `filter`, `coil`, `electric_heater`, `heat_wheel`, `plate_exchanger`, `valve`, `drive`, `flow_pickup`, `sensor`; and, drawn but not used by a page yet, `compressor`, `outdoor_coil`, `reversing_valve`, `expansion_valve`, `chiller`, `cooling_tower`, `basin_heater`, `boiler`, `pump`, `water_exchanger` |
| Classes | The Brick classes that pick the kind. `Fan`, `Supply_Fan`, `Return_Fan` and `Exhaust_Fan` all pick the fan. The most specific match wins, so `Heating_Coil` picks the coil with its heating marks. A unit's part with several accepted classes that pick different definitions gets the definition of their nearest common class. In a kit's `parts.json` the list is empty for a part that no class is enough to pick |
| Point classes | The Brick point classes that each effect reads. This note calls such a point class a **role**; the site model stores no other role |
| Flat symbol | The SVG symbol, with the places its values stand |
| Shape | The names of its pieces in the part kit, the axis each moving piece turns or slides on, and the quiet material tone of each: `painted`, `bare`, `copper`, `brass`, `dark`, `motor`, `wheel`, `paper` or `light`. Both drawings give a piece the same tone |

**One kind, several drawings.** Brick does not name every difference that a technician sees, so for some kinds the unit decides which drawing stands for the part. The effects of a reading are those of the kind, whichever drawing is used.

| Kind | Drawing | When |
| --- | --- | --- |
| Fan | `blower` | In a terminal unit or a fan coil |
| | `exhaust_fan` | An `Exhaust_Fan` that belongs to no other unit |
| | `outdoor_fan` | The fan of an outdoor coil. Brick has no class for it, so AIO-242 settles what says so. Until then such a fan is listed and has no drawing |
| | `tower_fan` | A `Cooling_Tower_Fan` |
| | `fan` | Any other, an exhaust fan inside an air handler too |
| Damper | `round_damper` | In a terminal unit |
| | `damper` | Any other |
| Coil | `heating_coil`, `cooling_coil`, `dx_coil` | By its class. The last is a coil with refrigerant in it |
| | `gas_heat` | Only when something says that the heat is gas. `Rooftop_Unit_Heater` of the Open Control Ontology does not: it covers electric, hot water and steam heat too. Until then the part is drawn as a coil. AIO-242 settles where a person says so |
| Electric heater | `electric_heater` | Only when something says that the heat is electric. No Brick class does, and a missing valve does not: the part is then drawn as a coil. AIO-242 settles where a person says so |
| Energy recovery | `heat_wheel` | Only when the class is a heat wheel |
| | `plate_exchanger` | Only when the class says plates (`Plate_Heat_Exchanger`) and the exchanger stands in moving air. `Energy_Recovery_Device` says neither: it is the active component, such as a wheel's drive, a runaround pump or a bypass damper. Such a row is listed and has no drawing |
| Plate exchanger in water | `water_exchanger` | Only when something says that the exchanger stands between two water circuits. `Plate_Heat_Exchanger` does not. AIO-242 settles what does |
| Valve | `valve` | A control valve |
| | `isolation_valve` | An `Isolation_Valve` |
| Sensor | `temperature_sensor`, `pressure_sensor`, `pressure_drop_sensor`, `room_sensor`, `pipe_temperature_sensor`, `flow_meter`, `water_temperature_sensor`, `water_pressure_sensor` | By its class |
| | `refrigerant_pressure_sensor` | Brick has only the general `Pressure_Sensor`, which is not enough to pick it. AIO-242 settles what says so |

**Which part a fault case is about** is checked data beside the part definitions, also Kelva's own, with at most one entry for each rule: the rule's card id and the part classes it is about, or the case's own point where the rule is about a sensor. A rule that a site wrote has none; a library rule with a site's own parameters keeps its entry. A rule's card lists its points and gives its conditions in prose, so nothing else says which of them is wrong.

One function returns the **drawing state**. It takes the unit's parts, accepted points, live values with their quality and device flags, `pairing` rows, open cases, active alarms, and whether the page is live. The state holds every effect in "What a reading does", and for each its quality, its age and its words; it also holds the air stretches, the outlines, the turning rate, the cases and the alarms. Both drawings read that state and nothing else. Neither reads a point, judges quality or knows a fault, so the two cannot tell different stories, and the state is tested without a graphics card.

## What the picture shows

**Which parts.** A part is drawn when one of these holds, and never because units of that kind usually have one:

- the published site model has an equipment row under the unit, at any depth, whose class picks a definition ([site-model.md](site-model.md), `equipment.parent`), so a valve under its coil counts;
- an accepted point that the unit itself owns has a class that picks one kind and one place, such as a fan status held on a terminal unit, which has one fan place. The unit must have at most one row for that place; the point then joins that row's part, or makes the part when there is no row.

**What counts as a place.** A place counts return and exhaust fans and dampers, drawn or not. A class that does not say which fan or damper joins nothing on an air handler, and is listed, until the point is held by the row of its fan or damper. This holds for a status, a speed, a start command and a damper position alike. A terminal unit has one fan place, whatever its class: a point whose class names a fan (`Fan_On_Off_Status`, `Fan_Status`, `Fan_Speed_Command`) makes or joins it. A speed or start command of a general class joins a fan that is a row, and makes none. The library's dictionaries have one class for a fan's status, `Fan_On_Off_Status`, and say "supply" with a part. So an air handler with all its points on the unit shows no moving fan until its fans are rows that hold their points.

A point that could belong to two parts belongs to none. Two valve commands of one class on an air handler do not say which valve is which, so they are listed and drawn on nothing until each valve is a row of its own. A proposed fact draws nothing until a person accepts it.

**In what order.** The page template of an equipment kind gains an **air path**: the ordered places supply air passes, each naming a part kind or class, some optional. The order is stored nowhere else today. A site that copies a page template may change the order in its copy (AIO-297, v0.10). Return and exhaust fans and their dampers are not on that path: v0.10 draws the supply path only and lists the rest as "not placed in the picture", as it does any part that fits no place.

**More than one.** Two parts for one place are drawn side by side, up to four. Past four, parts with an open case or an active alarm, then not known, then off come first, and the rest is one line: "and 3 more: 1 off, 1 not known". The list holds them all.

**Fan powered boxes.** Brick has no class for one, so a terminal unit is drawn with a fan when it has a fan part. Whether the fan stands in the primary air (series) or beside it (parallel) is recorded nowhere today. Until it is, every such fan is drawn apart from the air path with the words "arrangement not recorded", and no air is drawn through it.

**What is only drawing.** Casing, ducts, drain pan and actuators carry no reading. They are drawn in the quiet tones and never change. A person who asks for the list does not see them there.

**Looking inside.** A unit stands in its casing, so that a person sees at once what it is. The casing opens, because the parts are what the page is about:

- **Cut open** is how the page starts. The walls that face the viewer are taken away, and others when the view is turned. Corner posts, base and roof edges stay. A button closes the unit and opens it again. Selecting a part opens a closed casing, because the view would otherwise zoom in on a wall; going back to the whole unit closes it again.
- **The casing hides nothing that is known.** Closing it hides parts, so every word, value, case and alarm mark stands on the closed casing too, at the place of its part. A part that is not known says so there as well.
- A door, a panel or a latch never shows a state. No reading says whether a door is open.

The first kinds are air handlers and terminal units (`vav`, `fpb`, `fcu`). A new kind needs its air path and its missing pieces, and no change to the drawings. The pieces of rooftop units, heat pumps and the water plant are drawn ahead of that. No page uses a kind of part until "What a reading does" says what its readings do, since a compressor drawn still would otherwise read as one that is off. A plant also needs to know what is piped to what (AIO-1132).

## What a reading does

Quality belongs to each reading, not to the part. Every value beside a part and in the list is the workspace's point display: value, unit, quality, age, who is in control, and the device's flags.

| Part | Reading | Effect |
| --- | --- | --- |
| Fan | Run status | Decides whether the fan is running, off or not known |
| Fan | Measured speed | Sets how fast a running wheel turns. Without an ok speed it turns at one fixed slow rate and says "speed not measured" or "speed stale" |
| Damper | Measured position | Sets the blade angle |
| Damper, valve, isolation valve | Command | An outline where it was asked to be, while it differs from the measured position by more than 5 % of full travel. It needs a `pairing` row and both values ok |
| Valve | Measured position | Fills the gauge on the valve |
| Isolation valve | Measured position | Sets the angle of the disc. It has no gauge |
| Isolation valve | An open or shut status, with no measured position | Its words stand beside the valve. The disc stays in its rest pose, hatched, because no record says yet which state means open |
| Coil, electric heater | Air temperature directly before and after | Tints the part by the measured change, with the number ("Air and coils") |
| Filter | Pressure drop, against the high limit of an alarm rule on that point | Darkens the filter as it nears the limit. With no such rule it shows the number alone |
| Air | A temperature sensor in that stretch | Colours that stretch, and no other |
| Air | Measured airflow | Moves the marks in the air. Without a measured airflow no marks are drawn |
| Any part | An open fault case about it, or an active alarm on one of its points | "Cases and alarms" |

### Whether a fan runs

A fan is **running**, **off** or **not known**, and the word stands beside it in both drawings, at every size, with motion on, paused or reduced, and in print. A label that does not fit drops the number before the word.

- **Running** needs every run status of the fan to be ok and to say running. When two disagree, or one is not ok, the fan is not known.
- **Not known** is grey and hatched whatever the reason. A fan with only a command is not known: "commanded on, not confirmed" or "commanded off, not confirmed".
- **Several states.** No record says yet which states of a multi-state status mean running, so such a fan is not known, with its state text beside it.
- **Against the command.** Commanded on with a status of off reads "commanded on, not running". Commanded off with a status of running reads "commanded off, still running". Both stand in the picture as words; judging them is a fault rule's work. Only an ok command is put into words.
- **Status and speed disagree.** Status on with an ok speed at or under 5 % of its range (exactly 0 without one) reads "running by status, speed 0 %"; status off with an ok speed above that reads "off by status, speed 40 %". Where the speed disagrees, its words stand and the command follows them: "off by status, speed 40 %, commanded on". The wheel is drawn still, neither label is ever shortened, and neither fan counts as moving air through a coil.
- **No status point at all.** Only then may a measurement turn the wheel: the fan's own ok speed above 5 % of its range (a guess). The words name the source: "running, by its speed". At or under that, or without a range, the fan is not known: a measurement never says off.
- **Airflow turns no wheel.** No record holds a fan's design flow, and a unit's design airflow is another figure. Until a record holds one, a fan's own airflow is shown as a number only. The unit's supply or primary airflow never turns a fan, because it can come from another one.
- **The turning is a sign, not a measurement.** The wheel turns between 0.2 and 1 turn a second whatever the real speed (guesses). Nothing flashes. A paused picture says "motion paused".

### Position

A position that is not ok is drawn at its last good value, grey and hatched, with its age. Where the node holds none, the part stands in its rest pose, hatched, with "position not measured". A rest pose is half way and is never drawn, or named, as open or closed.

### Air and coils

- **An `electric_heater`, a `gas_heat` and a `dx_coil` count as coils** in every rule of this section, both when one is the part that is tinted and when it is the other coil that stands between. The two heaters only heat. An `outdoor_coil` is none of them: outside air passes through it. A `dx_coil` that its class says only cools, or only heats, is held to that; one with both classes, as in a heat pump, may be tinted either way.
- **A coil is tinted only when the difference is its own.** An ok temperature stands directly before it and directly after it, with no other coil and no fan between; air is known to move through the coil; and the two differ by at least 2 K (a guess). Otherwise the coil is neutral and shows no number. A coil that only heats is never tinted cool, nor one that only cools warm; it stays neutral and the number shows. An air handler with only a mixed and a supply air temperature therefore tints neither of its coils.
- **Air is known to move** through a coil when the unit's own fan in that air is running or, on a unit with no fan part, when its measured supply airflow is ok and above 5 % of that point's range (a guess; without a range it is not known, so a box whose airflow point declares none shows no tint). On a terminal unit with a fan part only its running fan counts, whatever the arrangement.
- **A stretch of air without an ok sensor has no fill at all.** It never takes the neutral colour, which means air at a normal temperature.
- **The colours.** Air at 10 °C or below, near 21 °C, and at 38 °C or above has the tokens `air-cool`, `air-neutral` and `air-warm`, with even steps between (guesses). `tokens.json` has none of them yet; AIO-242 adds them for all three themes. They differ from the priority colours, so a warm coil never reads as a faulted one.
- **Whose sensor counts.** The unit's own. Where the site has exactly one outside air sensor, it may colour the air before the outside damper, and says "site sensor". The page of a terminal unit may colour its entering air from the supply air sensor of the air handler that feeds it, and names that air handler: by an accepted `feeds` relation of the medium air from exactly one air handler that has one supply air temperature. With none or two, the entering air has no fill. A borrowed sensor colours the entering air only while the box's measured supply airflow is above the floor under "Air is known to move".
- **A borrowed sensor before a coil.** On a unit classed as a variable air volume box that has no fan part, the borrowed supply air sensor counts as the temperature before the first coil, so a leaking reheat valve shows. Air warms on its way through the duct, so the difference must then be at least 3 K (a guess), and the number names the air handler. On a unit with a fan it does not count, because the fan mixes in air from the ceiling or the room. The outside air sensor never counts for a coil.

### Cases and alarms

- **An open case** is one that is neither closed nor dismissed; a snoozed case is open. A trial case colours nothing.
- **Which part it colours** is what the rule's entry says ("One part, two drawings"). A case that colours no drawn part, for want of an entry or of the part, is named above the picture. Reading a point only as a condition, such as "supply fan running", does not put its part in an entry.
- **Two cases on one part:** the colour of the more severe, with the count. Each case is a line in the list.
- **An active alarm** on a part's point puts the alarm mark and its priority beside the part, as everywhere in the workspace. It does not recolour the part.
- **When cases or alarms cannot be asked,** the picture says "cases not known" or "alarms not known" above itself. A neutral part never stands for "healthy".
- **Quiet when normal.** Parts are neutral. Severity colours are kept for faults, as [workspace-theme.md](workspace-theme.md) has them.

## When a value is not known

| The value is | What it did in the picture | The words |
| --- | --- | --- |
| Stale, bad, down or disabled | No longer does it. The fan is not known; a position stays at its last good value; an outline, a tint or a fill goes. Grey and hatched | The value, the quality word and its age |
| Ok, but the device says fault or out of service | It moves and colours nothing. The fan is not known; a position has no last good value to stand at, so it stands in its rest pose. Hatched | The value and the device's word |
| Ok, and overridden at the device | Used as measured | The value and "overridden at device" |
| Never read, or the point is missing | Not known, or the rest pose. Hatched | "Never read" or "not measured" |
| Read, but the page is not live | Everything stops and greys, as every value on the page does ([operator-workspace.md](operator-workspace.md), "Live data and the “not live” rule") | The page's band |
| From a point whose meaning is only proposed | Nothing | Listed with "not confirmed" |

A page back from hidden or from sleep is not live until it has taken a new snapshot, whether or not its stream was ended meanwhile ([api-agent-interface.md](api-agent-interface.md)): over HTTP/2 a hidden tab keeps its stream.

The grey of "not known" and the neutral colour of air are different tokens, checked for contrast against each other. Hatching carries the same meaning without colour.

A unit with no part to draw shows no picture: the page opens with its values by role and the 24 hour trend, as every other class does.

## On the page

- **Two drawings, one place.** A switch offers 3D and flat. Until a person chooses, a window at least 1100 CSS pixels wide opens 3D and a narrower one opens flat; the tablet test may lower that width. Width says nothing about the graphics chip, so on a box model that misses the tablet test a person sets the switch to flat at installation, and the guide says so. The choice is kept in this browser and does not follow the person at v0.8.1 as other display choices do, because it is about the device.
- **The flat drawing** runs left to right in air order, and stacks top to bottom on a phone.
- **The list.** Under the picture, above the tabs, stands every part with every value, in air order, then every other point of the unit and of its parts. It is the text alternative, the keyboard path and the print. Selecting a part in the list marks it in the picture, and the other way round.
- **Selecting a part zooms in on it** (owner, 2026-12-23). The view moves to the part and the rest of the unit fades. Beside the picture stand its name, its values, its open cases and alarms, and its links. "Whole unit" and Escape go back, and so does selecting nothing. In the flat drawing the part is outlined and the rest fades. It also brings the part into view where the drawing does not fit its place, as on a phone.
  - **A faded part keeps its words and marks at full strength.** Hatching, outlines and the colour of a case do not fade either, so a faded part never passes for a neutral one. Fading is not the grey and hatching of "not known", and the two are told apart without colour. While one part is in view, a line names the others that have an open case or an active alarm, and leads to them.
  - **With less motion asked for,** the view changes in one step. The move otherwise takes under half a second (a guess), and a second selection takes over from where it is.
  - **The address of the page names the selected part,** so a link and the back button work. A part is named by its equipment id, or by its place on the air path when it has no row. An address that names a part which this page does not show this person opens the whole unit, with the same line whatever the reason. A part that a new site revision removes does the same.
- **Labels are page text.** A value beside a part is an element of the page, not paint in the scene, so it can be read, enlarged and copied. When labels do not fit, the picture keeps the word that matters most for each part and the list keeps them all.
- **Motion.** A "Pause motion" button stands on the picture, because motion that starts by itself and runs on must be stoppable (WCAG 2.2, 2.2.2). A person whose system asks for less motion gets a still picture; states are then told by pose, colour and words.
- **Turning the view.** Buttons turn it left and right, zoom in and out, and bring it back, so no drag and no second finger is needed (WCAG 2.2, 2.5.1 and 2.5.7). Pointer, touch and keys do the same. The page still scrolls when a finger drags across the picture: two fingers turn it.
- **Links, not acts.** A part links to its points and to its open case. A write starts from the command dialog, as everywhere.
- **While the page is open.** A new site revision that adds, removes or moves a part rebuilds the picture; the view a person turned to stays.

## Without 3D

The flat drawing stands in, with one line that says why, when any of these holds:

- the browser has no WebGL 2, or refuses it;
- the browser drops the picture. It is asked for once more, and after a second loss the flat drawing stays until the page is loaded again;
- the 3D code or a kit fails to load, or is not there 10 seconds after the picture was asked for (a guess);
- the high contrast theme or the system's forced colours are on, until the 3D view has been checked in them.

None of these is an error to the person, and none hides a value.

## How the 3D view is built

| Piece | Choice | Why |
| --- | --- | --- |
| Scene | React Three Fiber 9 on Three.js, both MIT | One React component per part, in the application the workspace already is. Version 10 is a beta with breaking changes |
| Shapes | The part kits, one binary glTF file each | Drawn once, reused by name |
| Casings, ducts | Placed and lengthened in code, from the pieces of the kit `cabinet/` | Their size depends on which parts a unit has, and a plain box gave the eye nothing to hold on to |
| Air | Made in code | It follows the ducts and the readings |
| Gauges and pointers | Made in code | A needle in the kit would stand somewhere before anything is measured, and be read. So no piece has a dial or a needle, and a piece that stands still has no handle, scale or mark that points, such as the grip on a valve's actuator or on the switch of an electric heater |
| Drawing | On demand: a frame only when something moves or changes | A still unit costs nothing |

A viewer that only plays animations stored in the model file cannot be driven by live values, and a second engine beside React adds size and nothing the view needs.

**Browser safety.** The view keeps the content security policy as it is: no inline script, no `eval`, and no `wasm-unsafe-eval`. So a kit uses no mesh compression that needs a WebAssembly decoder. The build stores the 3D code and the kit compressed beside the plain files, and the node serves that copy; nothing does so today, and AIO-1063 adds it. The code and the kit come from the node. The view opens no connection of its own and reads values only from the page's stream.

## The part kit

A kit is a folder in the repository, not something a node or a browser makes. The node never needs a drawing tool, the internet or an AI to show a part. The kits live in `web/part-kit/`.

**Several kits.** There is one folder for each group of parts: `air/` for what air passes through, `controls/` for what measures and moves, such as valves, sensors and drives, `refrigerant/` for rooftop units and heat pumps, `cooling/` and `water/` for the plant, `cabinet/` for the sheet metal round all of them. Each holds every file of the table below and stands alone. A page loads the kits its unit needs, and a new batch of parts leaves the finished kits untouched, so the repository does not store one growing binary file again and again.

| File | What it is | Who writes it |
| --- | --- | --- |
| `parts/*.part.txt` | One drawing a piece, as text with named sizes. This is the source | A person or an agent |
| `pieces.json` | Per piece: its drawing (`source`), who drew it (`drawn_by`), its sizes where they differ from the drawing's (`sizes`), the point of the drawing that becomes its origin (`origin`), the axis it turns or slides on (`moves`), the axes it grows along (`stretches`, "Pieces that grow"), the size it is meant to have (`size_mm`), how many separate bodies it is made of when that is not one (`bodies`), and a limit of its own for how far it may stray (`stray_mm`, "How light is light enough"). For the kit: its licence, its limits and who drew the symbols | A person or an agent |
| `parts.json` | Per part: its classes, its pieces, the tone of each piece, and every place the piece stands in the part, in millimetres. AIO-242 makes it the part definition | A person or an agent |
| `symbols/*.svg` | One flat symbol a part ("Flat symbols") | A person or an agent |
| `tool.json` | The name and digest of the drawing tool's command line. The tool itself is never in the repository | Whoever moves to a new version |
| `kit.glb` | One binary glTF file: a named mesh per piece, in metres, about its own origin, with Z up and air along +X. The glTF format expects Y up, so a page turns the whole unit once. Geometry only: no texture, animation or lettering | The build |
| `neutral/*.step.gz` | The same pieces in STEP, an open exchange format any CAD program reads, so the shapes outlive the tool. The build writes each header with no path, no person's name and one fixed time, and packs without a time stamp | The build |
| `record.json` | Per piece: digests of the drawing, the export and the STEP copy, size, triangles, how far the light copy strays, who drew it, and the centre of volume of a turning piece. For the kit: digest, tool, licence, and digests of `parts.json`, `pieces.json`, `tool.json` and of each symbol. The kit's README says how each digest is made | The build |
| `pieces.ts` | The names and axes as TypeScript, so a wrong name does not compile | The build |

**Pieces that grow.** A wall panel is as long as its unit, so a piece of the casing is drawn once, at its smallest, in one corner. Code lengthens it by moving every point past its middle, so the folds, seams and screws at its edges keep their shape, which scaling would spoil. A piece is never made shorter than it is drawn: a wall that is too short for its panel is refused where the casing is worked out, not drawn wrong. In `cabinet/`, `parts.json` gives the tones and the classes are empty: Brick has no class for a casing, and nothing in the site model picks one.

**The build is one command** and runs only where the drawing tool is, on the machine of whoever changes a piece. It draws each changed piece from its text, joins the corners, removes triangles nobody can see, checks everything, and writes nothing when a check refuses. The same text gives the same bytes. The tool states no licence for itself, so it is not committed and no CI job runs it.

**Where it is now.** Six kits are in the repository since 2026-12-23: 147 pieces and 41 symbols, as assets that nothing loads. The build, the check, their tests, a guide and the code that puts a casing round a unit are one folder outside this repository. The design lead refines them with each batch and hands them over when AIO-1061 is made Ready, and that issue starts from them. The drawing tool is the command line that comes with Claude's 3D Builds, one JavaScript file that runs on Node 22. It carries no version number, so its SHA-256 stands for one: `6c43510c525fbbec6264faab872fbe1518d652451ae888f4a99a0d426fcc42f8`, taken 2026-12-23. It drew the trial's 26 pieces to the same bytes as the version before it.

**How light is light enough.** A piece may stray 2 mm from its drawing, or 0.4 % of its largest side where that is less, measured both ways between the surfaces. At 1,200 pixels wide, with the whole unit in view, 2 mm is under a pixel on a unit longer than 2.4 m. On a terminal unit about a metre long the share holds, and a piece strays two and a half pixels at most. A piece may name its own limit: a tighter one, as the sheet metal does, or, because a view zooms in on a part and not on a piece, up to 0.4 % of the largest side of the part as `parts.json` places it, still 2 mm at most; the build refuses a `stray_mm` above that. Zoomed in on a part, a piece may then stray about five pixels of 1,200. Six pieces in `refrigerant/` use this and stray 0.84 mm at most, on a part 543 mm long. The simplifier's own error figure is only an estimate: asked for 1 mm it strayed up to 4. So the build measures every try and tightens until it holds. It measures everywhere, not only at corners: two copies can agree at every corner and be 9 mm apart in the middle of an edge, as a fan wheel was. Each triangle is cut in two until what is left cannot hold a larger distance than the one found, so the figure is right to 0.02 mm. It measures against the drawing tool's own fine mesh, which cuts a curve into short straight steps, so on a round edge the true distance can be a little larger than the record says. On 2026-12-23 a second program compared all six kits with 361 points on every edge of their STEP copies: no piece is over 2 mm, and the most above its record is 0.06 mm, on the ring of the tower's fan.

**What was tried**, on the same 23 pieces, compressed with gzip:

| Way | Triangles | Size | Taken |
| --- | --- | --- | --- |
| The tool's export | 202,958 | 1,514 KB | |
| Unseen triangles removed, to a measured limit | 13,936 | 104 KB | Yes |
| The same, corners as whole numbers (`KHR_mesh_quantization`) | | About 15 % less | No: it puts a hidden scale on each piece, and a shape reused by name then has the wrong size and origin |
| The same, `EXT_meshopt_compression` | | About 60 % less | No: its decoder needs WebAssembly |

Edges and smooth shading are worked out in the browser, for the pieces a unit uses. For the whole kit that took about 0.3 seconds with the processor slowed six times, less than the larger file would cost.

**The check** needs no drawing tool and runs in the gate. It refuses:

- a drawing, a size, a definition, a symbol or a tool that changed without a build, and a kit, record, STEP copy or `pieces.ts` that do not match;
- a piece no part definition draws, and a definition that names a missing piece. Until AIO-242 lands, `parts.json` is a draft of the definitions: it holds what the drawings need and decides nothing about readings. AIO-242 takes it over and may change it;
- in the kit, anything but the named meshes: an outside address, a picture, a material, an animation, a camera, a light or an extension; an index out of range; a number that is not finite;
- a STEP copy that does not open or whose text fails the scan of tracked files, which cannot see inside a packed file;
- a piece that is off the size it is meant to have by more than 1 %, or 2 mm where that is more, which catches a wrong unit;
- a turning piece whose centre of volume is more than 1 mm off its axis, measured by the build before triangles are removed and held in the record, which holds for nine blades as for ten;
- a drawing that takes in another file or carries lettering;
- a piece that grows and is not straight across its middle;
- a symbol that breaks a rule of "Flat symbols", a part without one, a tone outside the list, and a piece whose symbol has another tone than its shape;
- a file or a piece over its limit.

The build also refuses a surface that is not closed, loose bodies that nobody declared, and a light copy that strays too far. The classes of a definition are checked with the definitions (AIO-242), against the pinned vocabulary pack ([site-model.md](site-model.md)).

**What the check cannot show.** It proves that the files agree with each other, not where they came from. Only the person who builds vouches that the kit came from the drawings; anyone with the tool can build again and compare the bytes.

**A whole unit.** The tests of `web/` run without a browser, so a test of AIO-1063 builds the scene of the largest unit each template allows and counts its triangles and meshes against the limits below. The renderer's own figures are read in a browser test of AIO-1063.

**By eye.** A second command draws every changed piece as the workspace draws it: before, after, from behind, and turned about its origin. Whoever changes a piece looks at that picture, and the pull request says what they saw. No check knows whether a pump looks like a pump.

**Origin and licence.** Shapes are generic and drawn for Kelva under its own licence, `MIT OR Apache-2.0`. A manufacturer's model, or a shape traced from one, is not taken. The owner confirmed that licence for the shapes and the symbols on 2026-12-23, with Aionforge Labs Inc. as the holder. Two facts behind it, read 2026-12-22. The tool's terms give its output to whoever made it (Anthropic, Consumer Terms of Service, effective 8 October 2025, and Commercial Terms of Service, effective 17 June 2025). In the United States a work made by prompts alone may carry no copyright (U.S. Copyright Office, Copyright and Artificial Intelligence, Part 2: Copyrightability), so the licence may protect less than it does for code.

**How much detail.** Enough that a technician names the part at a glance: a fan has blades, a hub and a motor, a coil has fins and copper return bends, a filter has pleats. The larger bolts, clips, hinges and glands are drawn, because they are what makes a shape look real; threads, labels and wiring are not. Repeats are fewer and thicker than in life, such as the fins of a coil, and each drawing says so. The round inlet, the blower housing and the hood of the roof fan are cut open, so that a person sees the blade or the wheel inside; the real ones are closed. The README lists every such piece. The unit is drawn open, from the front at a three-quarter angle, the same for every unit.

**What is drawn, and what comes next.** The library's fault rules choose the parts, so that a case has something to point at; the list is in `web/part-kit/README.md`. The air side and its controls, the refrigerant side, the water plant and the sheet metal are drawn. Bypass dampers, three-way valves and sensors for humidity, carbon dioxide and smoke are not drawn yet.

**Which way a part turns.** Both drawings take the same angle. A damper blade is open at 0 degrees, along the air, and shut at 90, the round one too. A positive angle follows the right hand rule about the axis, which is clockwise in the flat symbol. A plenum fan and a roof fan run toward negative angles, so that their blades lean back, and a housed blower runs toward positive ones, into its scroll. The kit's README has the table.

### Flat symbols

One plain SVG file a part. It is used as it is, or put into the page and coloured from the theme.

- Seen from the side, cut open, with air from left to right. A part that fills a duct is 160 high with the duct from 20 to 140, so parts line up at one scale. What hangs on a duct has its own size.
- Five things depart from the side view. A wheel, a propeller, an impeller and the rotor of a compressor are drawn face on, so that a person sees them turn. A room sensor, a pressure drop sensor and a drive are drawn from the front. The disc of an isolation valve is drawn as seen along its stem. A damper's actuator stands above it, so that it covers no blade.
- It stands alone: plain colours that read on a light and on a dark ground, a title and a description. A document outside the workspace, such as a card that explains a fault rule, can show the same file.
- Its classes name the same tones as the 3D pieces, so one set of theme colours serves both drawings.
- Each group names its piece. A piece that turns carries its pivot. A damper blade and the disc of an isolation valve are stored at 45 degrees, which is the rest pose.
- The places for a coil's tint, a filter's load and a valve's gauge are in the file and clear until a page fills them. The discs that mark heating and cooling have classes of their own.
- No script, style sheet, outside address, lettering or number. The check allows these and refuses the rest: the elements `svg`, `title`, `desc`, `g`, `rect`, `circle` and `path`; on them their own geometry, `fill`, `fill-opacity`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-dasharray`, `class`, `role`, `transform` for a turn about the pivot, and `data-piece`, `data-pivot`, `data-fill` and `data-tint`; and the classes that the kit's README lists.

### Limits

| What | Limit | Seen in the prototype |
| --- | --- | --- |
| One part kit, compressed | 300 KB | 143 KB, 26 pieces. On 2026-12-23: `air/` 294 KB, 36 pieces; `controls/` 53 KB, 7; `refrigerant/` 266 KB, 39; `cooling/` 138 KB, 18; `water/` 188 KB, 30; `cabinet/` 22 KB, 17 |
| All kits that one page loads, compressed | 700 KB | An air handler: 369 KB (`air/`, `controls/`, `cabinet/`). One with a DX coil: 635 KB, with `refrigerant/`, which is why the limit rose from 500 KB on 2026-12-23. A rooftop unit needs the same four. A water plant: 326 KB |
| One kit | 60,000 triangles | `air/` 48,810; `controls/` 8,350; `refrigerant/` 43,476; `cooling/` 23,682; `water/` 32,734; `cabinet/` 3,910 |
| One piece | 3,000 triangles | 2,892, a heat recovery wheel. On 2026-12-23: 2,996, the frame of a heat recovery wheel |
| 3D code, compressed, loaded only with a picture | 300 KB | 269 KB |
| Triangles in one unit | 100,000 | The trial's 26 pieces hold 19,710 together. On 2026-12-23, in the preview's units, casing included: an air handler 48,140, a heat pump's outdoor unit 42,006, a chilled water plant 48,140 and a hot water plant 48,860 without their pipes, and a rooftop unit with two compressors 99,746. That leaves no room: before a page draws a rooftop unit, its pieces are made lighter or this limit is measured again |
| Draw calls in one unit | 200 | About 119 |
| Pixels | Two device pixels for each CSS pixel, on each axis. When more than 5 of the last 100 intervals were over 34 ms, it goes down a step, to 1.5 and then to 1, starting the count again at each step, and stays there until the page is opened again | Not tuned |

**A frame interval** is the time between two frames in one unbroken run of movement, so the first frame after a still picture, a hidden page or "Pause motion" has none. The tablet test uses the same definition.

The 3D code and the kits sit outside the workspace's budget for the first load. The limits are the design lead's guesses, and the tablet test corrects them. A KB here is 1,000 bytes, and "compressed" is what the build measures: gzip at level 9, by the zlib that Node 22 carries. The command `gzip -9` makes the same file about 5 % smaller. The kit `air/` is full: a part that would take it over its limit goes into another kit.

## The tablet test

AIO-776, in v0.7 Diagnose, answers one question before the view is built: does it run well enough on the devices people hold? A throwaway page draws an air handler and a fan powered box with values that change once a second, and measures itself. It lives in its own folder outside `web/` and `guide/`, with its own lockfile and its own copy of the kits `air/`, `controls/`, `refrigerant/` and `cabinet/`, and is in no build. The air handler has a DX coil, so that the page loads as much as any page of v0.10. It stands cut open in its casing, and in the minute that measures movement one of its parts is zoomed in on and left again. Those pieces hold more triangles than the trial's of 2026-12-22, and they are what v0.10 will draw. A person runs it on a 10 inch tablet at least three years old, a mid-range phone, and a base target box ([performance-budget.md](performance-budget.md)) with its own screen. A desktop browser or an emulated device does not count.

| Measure | Pass |
| --- | --- |
| Moving, over 60 seconds: the frame intervals ("Limits") | 95 of 100 within 34 ms |
| First open on site Wi-Fi with an empty cache, from the start of navigation to the first picture | Within 3 seconds |
| Nothing moving, for 60 seconds | No frame drawn |
| Left open 30 minutes with values changing | No reload, no lost picture, and memory at 30 minutes at most 10 % above that at 10 minutes, read with the browser's own tools |
| Switching units 20 times | The picture returns every time |

A device passes when it meets every mark, with its own graphics chip and never with software graphics.

- **The tablet passes:** the 3D view goes ahead in v0.10.
- **The tablet misses:** one round of cuts (fewer pixels, no shadows, simpler pieces) and the test again. A second miss stops it. v0.10 then ships the flat drawing alone, and AIO-1061 and AIO-1063 leave the release.
- **The phone or the box misses:** it does not stop the 3D view. A phone opens flat by its width. On a box model that misses, a person sets the switch to flat at installation, and the guide says so.

A change to a mark after the numbers are in is the owner's. The results are written here.

## Work and releases

| Issue | What it delivers | Release |
| --- | --- | --- |
| AIO-776 | The tablet test and its results | v0.7 Diagnose |
| AIO-242 | Part definitions, which parts each rule's case is about, the air path, the drawing state, the flat drawing and the list | v0.10 Sequences |
| AIO-1061 | The part kit, its record and its check | v0.10 Sequences |
| AIO-1063 | The live 3D view | v0.10 Sequences |
| AIO-1062 | A site's own scanned or supplied model of a unit | After the first release, not scheduled |
| AIO-1132 | A water plant as one picture, with its pipes | Not scheduled |

AIO-242 does not wait for the test: the flat drawing ships either way.

## What this asks of others

Nothing blocks v0.10. Two things would make the picture richer, and are asked in their own repositories:

- **Ontology:** a class for a fan powered box, and one for its series and parallel arrangement. Agreed on 2026-12-23: one class with the two arrangements below it, by their estimate in the `core` release after 0.2.0; the library and the engine take it up after that.
- **Library:** point dictionaries that name coils and filters as parts, as they already do for fans, dampers and valves. Agreed on 2026-12-23, scope for library #312, not yet on the issue: the coil or filter gets a field of its own with the same shape as `component` (ontology, class name, relation), because filling the present `component` would rename inputs of two fault rules. The part definitions then read both fields.

## What was checked

On 2026-12-22:

- The part kit's build, its check and its review picture, as a trial outside this repository: 23 pieces rebuilt from their text twice with the same bytes, a heat recovery wheel and a pump added, a fan wheel changed from 9 blades to 11. One changed piece took 3 seconds, the whole kit about 20. After the reviews its check also reads what the kit holds, the text inside the STEP copies, `pieces.ts`, who drew each piece and the centre of a turning piece. Its 38 tests plant faults one at a time and see each refused; it also refused two mistakes in the new pump that nobody had planted. An open-source CAD kernel read all 26 STEP copies at the right sizes.
- The kit was made and drawn in a throwaway page: an air handler and a fan powered box from one file, the second using 11 pieces of the first and 3 of its own. The page also drew the flat version and the list.
- In a test browser with software graphics, at 1,440 and 390 pixels wide, light and dark: running, stale, missing and faulted states; no WebGL; reduced motion. No frame was drawn while nothing moved.
- npm: three 0.188.0 and @react-three/fiber 9.8.2, which the view uses, and @gltf-transform/core 4.5.1, meshoptimizer 1.3.0 and three-mesh-bvh 0.8.3, which only the kit's build and check use. All MIT.
- Brick 1.5.0 as the ontology pins it, and the library's fan powered box dictionary, for the classes and gaps named above.

On 2026-12-23:

- Every piece and symbol was redrawn after the owner's review, with pictures and data of real equipment looked at for how each part is put together. None was traced, given to the drawing tool or kept.
- The build and the check passed for `air/` and `controls/`, with 64 tests. An open-source CAD kernel read all 43 STEP copies as valid solids at the recorded sizes.
- Both kits were drawn in a throwaway React Three Fiber page under this repository's content security policy: an air handler with 38 meshes, 38 draw calls without outlines, its wheel turning.
- Every piece and seven whole units were looked at in 3D, and every symbol on a light and a dark ground and at a small size. A preview page at 1,240 and 390 pixels wide moved a damper blade in both drawings to the same angle with one slider.

- The kits `refrigerant/`, `cooling/`, `water/` and `cabinet/`: built and checked, with 77 tests of the build and 6 of the casing. The same CAD kernel read their 104 STEP copies.
- The preview page then drew eleven units, eight of them in a casing or a small box, cut open, with doors open, seen through and closed, turned to several sides, with one part zoomed in on, at desktop and phone width and on a dark ground.

Not checked: any real tablet, phone or box; frame rate; memory over time; the high contrast theme; a screen reader; the "Pause motion" button, which the prototype does not have.
