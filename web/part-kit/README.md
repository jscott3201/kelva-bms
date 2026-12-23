# The equipment parts

Generic parts of heating, ventilation and air conditioning equipment, each drawn twice: a 3D shape and a
flat symbol. A fan in an air handler and a fan in any other unit are the same part.
[equipment-views.md](../../docs/design/equipment-views.md) says how a page uses them and what they may show.

Nothing in the workspace draws them yet. The parts arrive ahead of the view, in batches, as assets.

## The kits

| Kit            | Holds                                                                                                             | State                   |
| -------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------- |
| `air/`         | What air passes through or is measured by: air handlers, terminal units, fan coils, energy recovery, exhaust fans | 16 parts from 37 pieces |
| `refrigerant/` | Rooftop units and heat pumps: compressor, condenser, gas and electric heat                                        | Not drawn               |
| `water/`       | The plant: chillers, boilers, pumps, heat exchangers, cooling towers                                              | Not drawn               |

Each kit is a folder that stands alone, so a page loads only the kits its unit needs and a new batch
leaves the finished kits untouched.

| File                | What it is                                                                                   |
| ------------------- | -------------------------------------------------------------------------------------------- |
| `parts/*.part.txt`  | The source of each piece: a drawing as text, in millimetres                                  |
| `kit.glb`           | The 3D pieces, in metres. Written by the build                                               |
| `symbols/*.svg`     | The flat symbol of each part                                                                 |
| `parts.json`        | Each part: its classes, its pieces, the tone of each piece, and where it stands in the part  |
| `pieces.json`       | Each piece: its drawing, its size, and the axis it turns about                               |
| `pieces.ts`         | The names and axes for TypeScript. Written by the build                                      |
| `neutral/*.step.gz` | The same pieces in STEP, for any CAD program. Written by the build                           |
| `record.json`       | What the build measured, and the digest of every file it wrote or read. Written by the build |
| `tool.json`         | Which version of the drawing tool made the kit. The tool itself is not here                  |

Never edit a file the build writes. The build, its check and its guide are not in this repository yet: they
arrive with AIO-1061. Until then a change goes through the design lead.

## Drawing a part in 3D

- Millimetres in `parts.json`, metres in `kit.glb`. Z is up and air flows along +X. Three.js has Y up, so turn
  the whole unit by -90 degrees about X once.
- `at_mm` lists every place a piece stands, such as the six blades of a damper. Without it the piece stands at
  the origin of the part.
- A piece with `turns` in `pieces.ts` turns about that axis through its own origin. A damper blade is open at 0
  degrees and shut at 90; a round blade is the other way round, shut at 0. The needle of the filter gauge points up at 0 and its scale runs 120 degrees to
  each side.
- Parts in a duct share its centre line. Scale a whole part evenly to fit a smaller unit; never stretch it.
- A tone is a name, not a colour: `painted`, `bare`, `copper`, `brass`, `dark`, `motor`, `wheel`, `paper`,
  `light`. The theme gives the colours.

## Drawing a part flat

- One plain SVG for each part, seen from the side with air from left to right. A part that fills a duct is 160
  high with the duct from 20 to 140, so such parts line up. What hangs on a duct has a size of its own.
- Wheels are drawn face on, although air enters them from the side, so that a person can see them turn.
- A symbol stands alone: it has its own colours, a title and a description, and it reads on a light and on a
  dark ground. It holds no script, style sheet, outside address or word.
- To colour it from the theme, put the SVG in the page and set `fill` on `.tone-dark` and the other tones. The
  tones are the same names as in 3D. `.part-line` is every line. A `.part-pipe` is a line too, so set its
  `stroke` and leave its `fill`.
- Each group names its piece in `data-piece`. A group with `data-pivot` turns about that point. The file shows
  dampers half open; at 0 degrees every blade is open, the round one too.
- Three shapes are clear until a page gives them opacity: `.part-tint` on coils, `.part-load` on filters, and
  `.part-gauge` on the valve, which fills from below.

## From fault rule to part

The first list follows the fault rules of the Open Control Library, so that a case has something to point at. It
is a guide to what was drawn. Which part a case is about is settled with the part definitions (AIO-242).

| Part                            | Classes it draws                   | Rules it helps to show                                                                       |
| ------------------------------- | ---------------------------------- | -------------------------------------------------------------------------------------------- |
| `damper`                        | Damper                             | AHU-0006, 0017, 0020, 0021, 0026, 0028, 0030, 0034, 0037                                     |
| `round_damper`                  | Damper of a terminal unit          | VAV-0005                                                                                     |
| `air_flow`                      | Air flow sensor                    | VAV-0001, 0004, 0007; FPB-0002, 0005; ERV-0005                                               |
| `filter`                        | Filter                             | None watches a filter by itself yet                                                          |
| `heating_coil`                  | Heating coil                       | AHU-0005, 0007, 0015, 0016, 0025; VAV-0003, 0006, 0009; FPB-0003, 0006; FCU-0002, 0005, 0007 |
| `cooling_coil`                  | Cooling coil                       | AHU-0012, 0013, 0014, 0016, 0025, 0038; FCU-0003, 0004, 0007                                 |
| `valve`                         | Valve                              | AHU-0016, 0038; VAV-0003, 0009; FPB-0003; FCU-0004, 0005, 0007                               |
| `fan`                           | Fan of an air handler              | AHU-0001, 0031, 0039                                                                         |
| `blower`                        | Fan of a terminal unit or fan coil | FPB-0001, 0004; FCU-0006                                                                     |
| `exhaust_fan`                   | Exhaust fan                        | SYS-0004, 0008                                                                               |
| `heat_wheel`, `plate_exchanger` | Heat wheel; energy recovery device | ERV-0001 to 0005                                                                             |
| `drive`                         | Variable frequency drive           | VFD-0001 to 0005                                                                             |
| `temperature_sensor`            | Air temperature sensor             | AHU-0002, 0003, 0008, 0019, 0022, 0023, 0032, 0033; SYS-0005, 0009, 0010                     |
| `pressure_sensor`               | Static pressure sensor             | AHU-0001, 0024, 0031, 0036                                                                   |
| `room_sensor`                   | Zone air temperature sensor        | VAV-0008, 0010                                                                               |

## Origin and licence

`MIT OR Apache-2.0`, as the rest of the repository, Copyright Aionforge Labs Inc. (owner, 2026-12-23). Every shape
and symbol is generic and drawn for this project. None is a maker's model, or traced from a maker's drawing or
picture. Sizes are typical, not those of a product.
