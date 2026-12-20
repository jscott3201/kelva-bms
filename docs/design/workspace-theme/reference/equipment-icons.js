// Kelva's equipment glyphs, and the stop-switch mark (Lucide's octagon, ISC, with a square), drawn on
// Lucide's 24px grid with a 2px round stroke. Copied from the design tool's export of
// 2026-12-19; the Lucide icons the parts use are named in ICON_GROUPS and come from the
// lucide-react package, not from this file.
export const KELVA_ICON_NODES = {
  "ahu": [["rect",{"x":"2","y":"6","width":"20","height":"12","rx":"2"}],["path",{"d":"M6 6v12"}],["circle",{"cx":"15","cy":"12","r":"3"}],["path",{"d":"M15 9v-.01"}]],
  "boiler": [["rect",{"x":"5","y":"2","width":"14","height":"20","rx":"2"}],["path",{"d":"M12 8c1.7 2 2.6 3.3 2.6 4.8a2.6 2.6 0 0 1-5.2 0C9.4 11.3 10.3 10 12 8z"}],["path",{"d":"M8 18h8"}]],
  "chiller": [["rect",{"x":"3","y":"4","width":"18","height":"16","rx":"2"}],["path",{"d":"M12 8v8"}],["path",{"d":"m8.5 10 7 4"}],["path",{"d":"m15.5 10-7 4"}]],
  "coil": [["rect",{"x":"3","y":"5","width":"18","height":"14","rx":"2"}],["path",{"d":"M6 16 18 8"}]],
  "controller": [["rect",{"x":"3","y":"4","width":"18","height":"13","rx":"2"}],["path",{"d":"M7 8h5"}],["path",{"d":"M7 12h3"}],["path",{"d":"M16 8v5"}],["path",{"d":"M6 17v3"}],["path",{"d":"M10 17v3"}],["path",{"d":"M14 17v3"}],["path",{"d":"M18 17v3"}]],
  "cooling-tower": [["path",{"d":"M7 21c1.2-4 1.2-8-1-12h12c-2.2 4-2.2 8-1 12z"}],["path",{"d":"M5 9h14"}],["path",{"d":"M10 3v3"}],["path",{"d":"M14 3v3"}]],
  "damper": [["rect",{"x":"3","y":"3","width":"18","height":"18","rx":"2"}],["path",{"d":"m7 7 10 2.5"}],["path",{"d":"m7 11.25 10 2.5"}],["path",{"d":"m7 15.5 10 2.5"}]],
  "meter": [["rect",{"x":"3","y":"3","width":"18","height":"18","rx":"2"}],["rect",{"x":"6","y":"6","width":"12","height":"6","rx":"1"}],["path",{"d":"M8 16h.01"}],["path",{"d":"M12 16h.01"}],["path",{"d":"M16 16h.01"}]],
  "pump": [["circle",{"cx":"12","cy":"12","r":"9"}],["path",{"d":"m9 7.5 8 4.5-8 4.5z"}]],
  "space-sensor": [["rect",{"x":"6","y":"2","width":"12","height":"20","rx":"3"}],["circle",{"cx":"12","cy":"8","r":"2"}],["path",{"d":"M9 14h6"}],["path",{"d":"M9 17h6"}]],
  "stop-switch": [["path",{"d":"M7.9 2h8.2L22 7.9v8.2L16.1 22H7.9L2 16.1V7.9Z"}],["rect",{"x":"9","y":"9","width":"6","height":"6"}]],
  "valve": [["path",{"d":"M3 8v8l9-4z"}],["path",{"d":"M21 8v8l-9-4z"}],["path",{"d":"M12 12V5"}],["path",{"d":"M9 5h6"}]],
  "vav-box": [["path",{"d":"M2 9h11l7-3v12l-7-3H2z"}],["path",{"d":"M7 8l3 8"}]],
};

export const ICON_GROUPS = [
  ["Shell and navigation", ["search", "menu", "panel-left", "panel-right", "chevron-down", "chevron-right", "x", "command", "settings", "bell", "user", "log-out", "ellipsis", "external-link", "plus", "minus"]],
  ["Places and systems", ["building-2", "layers", "map", "map-pin", "door-open", "network"]],
  ["Quantities", ["thermometer", "gauge", "droplets", "flame", "snowflake", "wind", "zap", "sun", "lightbulb", "fan"]],
  ["Devices", ["cpu", "router", "server"]],
  ["Status and quality", ["check", "circle-check", "info", "circle-alert", "triangle-alert", "octagon-alert", "ban", "clock", "circle-dashed", "circle-minus", "circle-pause", "wrench", "shield-check"]],
  ["Data and trends", ["chart-line", "chart-column", "chart-area", "table", "activity", "history", "calendar", "calendar-clock", "filter", "download", "file-down", "zoom-in", "maximize-2"]],
  ["Control and changes", ["hand", "pencil", "copy", "undo-2", "rotate-ccw", "git-compare", "git-branch", "upload", "play", "pause", "square", "octagon", "lock", "key-round", "list-checks", "sliders-horizontal", "trash-2", "eye", "grip-vertical", "arrow-right", "arrow-up", "arrow-down"]],
  ["Agents", ["sparkles"]],
  ["Kelva equipment", ["ahu", "boiler", "chiller", "coil", "controller", "cooling-tower", "damper", "meter", "pump", "space-sensor", "stop-switch", "valve", "vav-box"]],
];
