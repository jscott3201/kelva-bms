// Written by kit.mjs. A name that is not here does not compile.
export const pieces = {
  base_rail: { stretches: ["x"] },
  box_control: {},
  box_hanger: {},
  box_panel: { stretches: ["x", "z"] },
  door_hinge: {},
  door_latch: {},
  door_leaf: { stretches: ["x", "z"] },
  door_window: {},
  duct: { stretches: ["x", "y", "z"] },
  frame_corner: {},
  frame_post: { stretches: ["z"] },
  rain_hood: { stretches: ["y"] },
  rating_plate: {},
  roof_curb: { stretches: ["x", "y"] },
  roof_sheet: { stretches: ["x", "y"] },
  vent_louvre: {},
  wall_panel: { stretches: ["x", "z"] },
} as const;
export type Piece = keyof typeof pieces;
