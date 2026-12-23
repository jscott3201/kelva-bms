// Written by kit.mjs. A name that is not here does not compile.
export const pieces = {
  drive: {},
  pressure_drop_sensor: {},
  pressure_sensor: {},
  room_sensor: {},
  temperature_sensor: {},
  valve_actuator: {},
  valve_body: {},
} as const;
export type Piece = keyof typeof pieces;
