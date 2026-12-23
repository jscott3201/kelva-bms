# The equipment parts

Generic parts of heating, ventilation and air conditioning equipment, each drawn twice: a 3D shape and a
flat symbol. A fan in an air handler and a fan in any other unit are the same part.
[equipment-views.md](../../docs/design/equipment-views.md) says how a page uses them and what they may show.

Nothing in the workspace draws them yet. The parts arrive ahead of the view, in batches, as assets.

## The kits

| Kit            | Holds                                                                                                | State                   |
| -------------- | ---------------------------------------------------------------------------------------------------- | ----------------------- |
| `air/`         | What air passes through: air handlers, terminal units, fan coils, energy recovery, roof exhaust fans | 12 parts from 36 pieces |
| `controls/`    | What measures and moves: a valve with its actuator, sensors, a variable speed drive                  | 6 parts from 7 pieces   |
| `refrigerant/` | Rooftop units and heat pumps: compressor, condenser, gas heat                                        | Not drawn               |
| `water/`       | The plant: chillers, boilers, pumps, heat exchangers, cooling towers                                 | Not drawn               |

Each kit is a folder that stands alone, so a page loads only the kits its unit needs and a new batch
leaves the finished kits untouched.

| File                | What it is                                                                                  | Written by |
| ------------------- | ------------------------------------------------------------------------------------------- | ---------- |
| `parts/*.part.txt`  | The source of each piece: a drawing as text, in millimetres                                 | Hand       |
| `symbols/*.svg`     | The flat symbol of each part                                                                | Hand       |
| `parts.json`        | Each part: its classes, its pieces, the tone of each piece, and where it stands in the part | Hand       |
| `pieces.json`       | Each piece: its drawing, who drew it, its size and the axis it turns about                  | Hand       |
| `tool.json`         | Which version of the drawing tool made the kit. The tool itself is not here                 | Hand       |
| `kit.glb`           | The 3D pieces, in metres                                                                    | The build  |
| `pieces.ts`         | The names and axes for TypeScript                                                           | The build  |
| `neutral/*.step.gz` | The same pieces in STEP, for any CAD program                                                | The build  |
| `record.json`       | What the build measured, and a digest of every file above except `pieces.ts`                | The build  |

Never edit a file the build writes, and never change one of the others without renewing the record after it:

- A drawing, or a piece in `pieces.json`, needs `build`, which runs only where the drawing tool is.
- `parts.json` and the symbols need `record`. It checks the kit, renews the digests of those files in
  `record.json`, and needs no drawing tool. So the part definitions (AIO-242) can change `parts.json` anywhere.

Both commands, the check and the guide are not in this repository yet: they arrive with AIO-1061. Until then a
change to a kit goes through the design lead, who runs them.

The digest of the kit and that of the drawing tool are a whole SHA-256; every other one in `record.json` is the
first 16 characters. `export` is that of the drawing tool's STL file, `step` that of the packed STEP copy, and
those under `files` and `symbols` are of the files as they stand here. `drawing` is that of a JSON list: the text
without comments and without the blank lines and spaces before them, the sizes, and the digest of the tool. So a
comment may change without a build. The check compares `pieces.ts` letter for letter.

## Drawing a part in 3D

- Millimetres in `parts.json`, metres in `kit.glb`. In both, Z is up and air flows along +X. Three.js has Y up, so
  turn the whole unit by -90 degrees about X once.
- `at_mm` lists every place a piece stands, such as the six blades of a damper. Without it the piece stands at
  the origin of the part.
- A piece with `turns` in `pieces.ts` turns about that axis through its own origin. A positive angle follows the
  right hand rule.
- Parts in a duct share its centre line. Scale a whole part evenly to fit a smaller unit; never stretch it.
- A tone is a name, not a colour: `painted`, `bare`, `copper`, `brass`, `dark`, `motor`, `wheel`, `paper`,
  `light`. The theme gives the colours.
- A piece that stands still has no handle, scale or mark that points. One that never turns would seem to say
  open or shut, on or off. So an actuator has a plain round boss, and the drive and the electric heater a
  plain cover over their switches.
- Some covers are cut open so that a person sees what turns: the round inlet, the blower housing and the hood of
  the roof fan. The real ones are closed. Each drawing says so in a comment that starts with `why:`.

## What turns, and which way

Both drawings take the same angle, in degrees. The flat symbol shows a positive angle clockwise.

| Piece                               | 0 is                | The angle                                                  |
| ----------------------------------- | ------------------- | ---------------------------------------------------------- |
| `damper_blade`, `round_blade`       | Open, along the air | 90 is shut. A position of `p` percent open is `90 - 0.9 p` |
| `fan_wheel`, `exhaust_wheel`        | Any place           | Runs toward negative angles, so that its blades lean back  |
| `blower_wheel`                      | Any place           | Runs toward positive angles, into its scroll               |
| `heat_wheel` and `heat_wheel_media` | Any place           | Either way. Turn the two together                          |

A symbol file shows its dampers at 45, which is the rest pose. The rest pose is never drawn, or named, as open, as
closed or as half way.

## Drawing a part flat

- One plain SVG for each part, seen from the side with air from left to right. A part that fills a duct is 160
  high with the duct from 20 to 140, so such parts line up. What hangs on a duct has a size of its own.
- Four things are not seen from the side. Wheels are drawn face on, although air enters them from the side, so
  that a person can see them turn. `room_sensor`, `pressure_drop_sensor` and `drive` are drawn from the front. An
  actuator stands above its damper, where it covers no blade, and hangs beside it in 3D.
- A symbol stands alone: it has its own colours, a title and a description, and it reads on a light and on a
  dark ground. It holds no script, style sheet, outside address or word.
- Allowed elements: `svg`, `title`, `desc`, `g`, `rect`, `circle`, `path`. Every coloured shape stands in the group
  of its piece, and the first shape there that has a tone has the one that `parts.json` gives the piece. The disc
  with a plus or a minus above a coil or a heater is the exception: it belongs to no piece and stands in no group.
- To colour it from the theme, put the SVG in the page and style these classes:

| Class                            | On                                | Set                                         |
| -------------------------------- | --------------------------------- | ------------------------------------------- |
| `.tone-dark` and the other eight | A shape in that tone              | `fill`                                      |
| `.part-pipe`                     | A pipe or wire drawn as one line  | `stroke`, and leave its `fill`              |
| `.part-line`                     | Every outline                     | `stroke`                                    |
| `.part-tint`                     | A coil or an electric heater      | `fill` and `fill-opacity`: clear until then |
| `.part-load`                     | A filter, from below              | `fill-opacity`: clear until then            |
| `.part-gauge`                    | The window of a valve, from below | `fill-opacity` and height: clear until then |
| `.part-heating`, `.part-cooling` | The disc above a coil or a heater | `fill`                                      |
| `.part-sign`                     | The plus or minus in that disc    | `stroke`                                    |

- Each group names its piece in `data-piece`. A group with `data-pivot` turns about that point.

## From fault rule to part

The first list follows the fault rules of the Open Control Library, so that a case has something to point at. It
is a guide to what was drawn. Which part a case is about is settled with the part definitions (AIO-242).

| Part                            | What it draws                               | Rules it helps to show                                                                                 |
| ------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `damper`                        | A damper of an air handler                  | AHU-0006, 0017, 0020, 0021, 0026, 0028, 0029, 0030, 0034, 0037                                         |
| `round_damper`                  | The damper of a terminal unit               | VAV-0005                                                                                               |
| `air_flow`                      | An air flow sensor                          | VAV-0004, 0007; FPB-0002, 0005; ERV-0005                                                               |
| `filter`                        | A filter                                    | None watches a filter by itself yet                                                                    |
| `heating_coil`                  | A hot water coil                            | AHU-0005, 0007, 0015, 0016, 0025; VAV-0003, 0006, 0009; FPB-0003, 0006; FCU-0002, 0005, 0007; SYS-0007 |
| `electric_heater`               | An electric duct heater                     | VAV-0003, 0006, 0009, where the box heats with electricity                                             |
| `cooling_coil`                  | A chilled water coil                        | AHU-0012, 0013, 0014, 0016, 0025, 0038; FCU-0003, 0004, 0007                                           |
| `fan`                           | A fan of an air handler                     | AHU-0001, 0018, 0031, 0039                                                                             |
| `blower`                        | The fan of a terminal unit or fan coil      | FPB-0001, 0004; FCU-0006                                                                               |
| `exhaust_fan`                   | A roof exhaust fan                          | SYS-0004, 0008                                                                                         |
| `heat_wheel`, `plate_exchanger` | A heat wheel; plates between two airstreams | ERV-0001 to 0005                                                                                       |
| `valve`                         | A control valve                             | AHU-0016, 0020, 0029, 0038; VAV-0003, 0009; FPB-0003; FCU-0004, 0005, 0007; SYS-0007                   |
| `drive`                         | A variable frequency drive                  | VFD-0001 to 0005                                                                                       |
| `temperature_sensor`            | An air temperature sensor                   | AHU-0002, 0003, 0008, 0022, 0032, 0033; SYS-0005, 0009, 0010                                           |
| `pressure_sensor`               | A static pressure sensor                    | AHU-0001, 0031                                                                                         |
| `pressure_drop_sensor`          | A pressure drop sensor of a filter          | None yet                                                                                               |
| `room_sensor`                   | A zone air temperature sensor               | VAV-0008, 0010                                                                                         |

## Origin and licence

`MIT OR Apache-2.0`, as the rest of the repository, Copyright Aionforge Labs Inc. (owner, 2026-12-23). Every shape
and symbol is generic and drawn for this project. None is a maker's model, or traced from a maker's drawing or
picture. Sizes are typical, not those of a product.
