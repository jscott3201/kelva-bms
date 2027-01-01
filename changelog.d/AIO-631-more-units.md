---
section: Added
---
- **More units:** A point can be in any of 25 units instead of degrees Celsius alone: °C, °F and K, Pa, kPa, psi and inches of
  water, m³/s, m³/h, L/s, cfm and gpm, m/s and ft/min, W, kW, Btu/h and tons of refrigeration, kWh and therms, m³ and US
  gallons, and a number without a unit, percent and ppm. The configuration file and the API take their names, such as `DEG_F`
  and `FT3-PER-MIN`. A device may also give relative humidity for a point in percent, or the unit of a difference for a point
  that is one: the node reads it and refuses a command to it with `device_unit_differs` (AIO-631).
