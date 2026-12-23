// Written by kit.mjs. A name that is not here does not compile.
export const pieces = {
  basin_heater_element: {},
  basin_heater_head: {},
  chiller_compressor: {},
  chiller_impeller: { turns: "x" },
  chiller_panel: {},
  chiller_pipes: {},
  chiller_shells: {},
  chiller_tubes: {},
  chiller_water_boxes: {},
  tower_basin: {},
  tower_casing: {},
  tower_fan_blade: { turns: "z" },
  tower_fan_drive: {},
  tower_fan_ring: {},
  tower_fill: {},
  tower_louvres: {},
  tower_rail: {},
  tower_water_pipe: {},
} as const;
export type Piece = keyof typeof pieces;
