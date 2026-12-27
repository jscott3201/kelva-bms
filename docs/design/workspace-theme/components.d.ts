import type * as React from 'react';

export type Theme = 'light' | 'dark' | 'contrast';
export type Priority = 'critical' | 'high' | 'medium' | 'low';
export type Quality = 'ok' | 'stale' | 'fault' | 'down' | 'disabled' | 'never-read' | 'device-override' | 'out-of-service';
/** What is in control of a point's priority array (operator-workspace.md, "The point display"). `field-schedule` is a schedule object in the device holding a slot;
 * `default` is the relinquish default (the configured value act sets it, so there is no separate "configured" level); `left-at` is an empty array with no relinquish default. */
export type ControlLevel = 'emergency' | 'operator' | 'demand' | 'agent' | 'request' | 'sequence' | 'schedule' | 'field-schedule' | 'outside' | 'default' | 'left-at';
export type Tone = 'ok' | 'warn' | 'danger' | 'info' | 'agent' | 'auto' | 'neutral' | 'quiet';
export type PortType = 'real' | 'integer' | 'boolean';

/** Any name in `Icon.names`: the Lucide subset, the Kelva equipment glyphs, or a priority shape (`shape-square`, `shape-triangle`, `shape-diamond`, `shape-circle`, `shape-dot`). */
export interface IconProps extends React.SVGProps<SVGSVGElement> { name: string; size?: number; title?: string; strokeWidth?: number }

/** shadcn Button variants and sizes; `touch` is the 44px phone size. */
export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'default' | 'secondary' | 'outline' | 'ghost' | 'destructive' | 'link';
  size?: 'default' | 'sm' | 'lg' | 'icon' | 'touch';
}
/** shadcn Badge variants, or a Kelva status `tone` (which wins). */
export interface BadgeProps extends React.HTMLAttributes<HTMLSpanElement> {
  variant?: 'default' | 'secondary' | 'outline' | 'destructive';
  tone?: Tone;
}
/** Text or numeric input with an optional unit suffix, hint and error. */
export interface InputProps extends React.InputHTMLAttributes<HTMLInputElement> {
  unit?: string; numeric?: boolean; invalid?: boolean; hint?: React.ReactNode; error?: React.ReactNode;
}
export interface CardProps extends React.HTMLAttributes<HTMLDivElement> {}
export interface TabsProps { defaultValue?: string; value?: string; onValueChange?: (v: string) => void; idBase?: string; className?: string; children?: React.ReactNode }

export interface PriorityTagProps { priority?: Priority }
export interface QualityTagProps { quality?: Quality }
/** Who is in control of a commandable point. */
export interface ControlBadgeProps {
  level?: ControlLevel;
  /** Slot number; shown only for `outside` on a device array. Leave it out over a virtual array, where the badge reads "Outside". */
  priority?: number;
  /** For `field-schedule`: true when the node manages the schedule, false when it only observes it. */
  managed?: boolean;
  /** For `default`: true on a shared point whose relinquish default follows the other writer. */
  following?: boolean;
  /** For `left-at`: the value the device was left at, with its unit ("21.0 °C"). */
  value?: string;
  /** End time of an override, in site time ("13:00"). */
  until?: string;
  /** Number of weaker claims this one shadows. */
  shadowing?: number;
  /** Writer name: person, agent or tenant app. */
  writer?: string;
}
export interface StatusBandProps { kind?: 'not-live' | 'agents-stopped' | 'automation-stopped'; extra?: React.ReactNode; children?: React.ReactNode }
export interface StopSwitchProps { kind?: 'agents' | 'automation'; tripped?: boolean; touch?: boolean; onClick?: () => void }

/** One point display: value, unit, quality, age, who is in control. */
export interface PointDisplayProps {
  size?: 'cell' | 'tile' | 'full';
  name?: string;
  value?: number | string;
  unit?: string;
  precision?: number;
  /** Device state text for multistate points; rendered as plain text. */
  stateText?: string;
  quality?: Quality;
  /** "4 min"; shown when not live or quality is not ok. */
  age?: string;
  /** False when the event stream is not confirmed: greys and hatches the value. */
  live?: boolean;
  control?: ControlBadgeProps;
  /** A write is waiting for the device read-back. */
  pending?: boolean;
}
export interface FloorPlanMarkerProps { value: number; unit?: string; precision?: number; band?: 'cold' | 'in' | 'warm'; label?: string; stale?: boolean; age?: string }

export interface AttentionRow {
  id: string; kind?: 'alarm' | 'case'; priority: Priority; subject: string; place: string; condition: string;
  point?: PointDisplayProps; limit?: string; since: string; acked?: boolean; rollup?: number;
}
export interface AttentionListProps {
  rows: AttentionRow[];
  counts: { shelved: number; suppressed: number; outOfService: number };
  /** Rows hidden by the current filter; always announced. */
  hidden?: number;
  onAcknowledge?: (id: string) => void;
  /** Row shown in the side panel. */
  selected?: string;
  onSelect?: (id: string) => void;
  /** Side panel open: condition folds under the subject, row actions move to the panel. */
  compact?: boolean;
}
export interface AssistantNoteProps {
  confidence?: 'low' | 'medium' | 'high';
  citations?: { label: string; href?: string }[];
  /** The manual tool that answers the same question. */
  manual?: { label: string; href?: string };
  children?: React.ReactNode;
}
export interface ProposalDiffProps {
  title: string; proposer: string; sponsor?: string; target: string;
  current: string; proposed: string; unit?: string; bound: string; expires: string; outcome: React.ReactNode;
  /** The proposer's own words; rendered as untrusted plain text. */
  note?: string;
  /** False when the viewer made the proposal or lacks the right. */
  canApprove?: boolean;
}
export interface AppHeaderProps {
  site: string; nodeState?: string; counts?: { critical?: number; high?: number; medium?: number };
  time: string; zone: string; person: string; role: string;
  agentsTripped?: boolean; automationTripped?: boolean;
  /** False on a site with AI off: no Stop agents switch. */
  showAgents?: boolean;
  /** The mode switch beside the site name: the modes the person's rights reach. Hidden when there is one. */
  modes?: Mode[];
  mode?: Mode;
  /** In both modes: the draft the person has open and its count of changes. */
  draft?: { name: string; changes: number };
  /** In both modes, at every width: Toolbox write mode is on, with the act that turns it off. The mode switch never changes it. */
  toolboxWrite?: { onTurnOff: () => void };
}
export interface StageCellProps { state?: 'done' | 'active' | 'blocked' | 'waived' | 'todo'; detail?: string }
export interface ReadinessBoardProps { rows: { name: string; cells: StageCellProps[] }[] }

/** A connector. Boundary inputs carry the bound point's quality; internal outputs carry value and unit only, since the engine has no quality. */
export interface Port { name: string; type: PortType; value?: number | boolean | string; unit?: string; quality?: string }
/** The four modes of the shared program canvas (graph-views.md), of which only `edit` changes anything, and only a
 *  program draft; and `readonly`, no mode of a program, which draws a generated graph (networks, lineage, relations)
 *  with no values and no edits. */
export type GraphMode = 'readonly' | 'edit' | 'live' | 'diff' | 'replay';
/** Where a block's class comes from: CDL, or the engine's own set beyond CDL (never an FMU-backed extension block). Until the engine serves an origin field every block shows `cdl`. */
export type BlockOrigin = 'cdl' | 'engine';
export interface GraphBlockProps {
  name: string; cls: string; origin?: BlockOrigin; inputs?: Port[]; outputs?: Port[]; selected?: boolean;
  /** Validator finding code and text, e.g. "E-TYPE-02 unconnected input u_s". Edit mode. */
  finding?: string;
  /** The status line: held input, refused frame, warm-up or an engine warning; a word plus an icon. Live and replay. */
  status?: { text: string; icon?: string; tone?: 'warn' | 'danger' };
  /** Diff mode. A move is no change, since positions are not in a revision. */
  diff?: 'added' | 'removed' | 'retuned';
  /** On the path that drove a fault output true, in the case "Why" tab. */
  onPath?: boolean;
  /** Far shows name, origin and status only; near adds connectors and values. */
  zoom?: 'far' | 'near';
  live?: boolean; x?: number; y?: number; isStatic?: boolean;
}
/** A named frame from the layout record, with an optional note; folded draws it as one box, as a view only. */
export interface GraphFrame { name: string; note?: string; folded?: boolean; x: number; y: number; w: number; h: number }
export interface GraphCanvasProps {
  mode?: GraphMode;
  nodes: (GraphBlockProps & { id: string; x: number; y: number })[];
  edges: { from: string; fromPort: string; to: string; toPort: string; type: PortType; value?: boolean; onPath?: boolean; substituted?: boolean;
    /** Replay: an input a person forced inside this run. A word and an icon, never colour alone. */
    forced?: boolean;
    /** Shadow and replay: the field value beside the program's, on an output wire. */
    fieldValue?: string }[];
  frames?: GraphFrame[];
  /** Replay: the instant shown, as an RFC 3339 time, and the change the scrub bar asks for. */
  at?: string; onScrub?: (at: string) => void;
  height?: number; caption?: string;
}

export declare function Icon(props: IconProps): React.ReactElement;
export declare function Button(props: ButtonProps): React.ReactElement;
export declare function Badge(props: BadgeProps): React.ReactElement;
export declare function Label(props: React.LabelHTMLAttributes<HTMLLabelElement>): React.ReactElement;
export declare function Input(props: InputProps): React.ReactElement;
export declare function Card(props: CardProps): React.ReactElement;
export declare function CardHeader(props: CardProps): React.ReactElement;
export declare function CardTitle(props: React.HTMLAttributes<HTMLHeadingElement>): React.ReactElement;
export declare function CardDescription(props: React.HTMLAttributes<HTMLParagraphElement>): React.ReactElement;
export declare function CardContent(props: CardProps): React.ReactElement;
export declare function CardFooter(props: CardProps): React.ReactElement;
export declare function Tabs(props: TabsProps): React.ReactElement;
export declare function TabsList(props: { label?: string; children?: React.ReactNode }): React.ReactElement;
export declare function TabsTrigger(props: { value: string; children?: React.ReactNode }): React.ReactElement;
export declare function TabsContent(props: { value: string; children?: React.ReactNode }): React.ReactElement | null;
export declare function PriorityTag(props: PriorityTagProps): React.ReactElement;
export declare function QualityTag(props: QualityTagProps): React.ReactElement | null;
export declare function ControlBadge(props: ControlBadgeProps): React.ReactElement;
export declare function StatusBand(props: StatusBandProps): React.ReactElement;
export declare function StopSwitch(props: StopSwitchProps): React.ReactElement;
export declare function PointDisplay(props: PointDisplayProps): React.ReactElement;
export declare function FloorPlanMarker(props: FloorPlanMarkerProps): React.ReactElement;
export declare function AttentionList(props: AttentionListProps): React.ReactElement;
export declare function AssistantNote(props: AssistantNoteProps): React.ReactElement;
export declare function ProposalDiff(props: ProposalDiffProps): React.ReactElement;
export declare function AppHeader(props: AppHeaderProps): React.ReactElement;
export declare function StageCell(props: StageCellProps): React.ReactElement;
export declare function ReadinessBoard(props: ReadinessBoardProps): React.ReactElement;
export declare function GraphBlock(props: GraphBlockProps): React.ReactElement;
export declare function GraphCanvas(props: GraphCanvasProps): React.ReactElement;
export declare const ORIGINS: Record<BlockOrigin, string>;
export declare function PortLegend(): React.ReactElement;

// ---------- Charts and data ----------
export type Slot = 1 | 2 | 3 | 4 | 5;
export interface TrendSeries { name: string; slot: Slot; values: (number | null)[]; min?: (number | null)[]; max?: (number | null)[] }
export interface TrendPane {
  id: string; unit: string; series: TrendSeries[];
  height?: number; precision?: number; tickPrecision?: number; yRange?: [number, number];
  /** Reference lines: limits, design values. */
  refs?: { label: string; value: number; precision?: number }[];
  /** Draw alarm onsets, override labels and gap reasons in this pane. */
  alarmLane?: boolean;
}
export interface TrendOverlays {
  overrides?: { from: number; to: number; label: string }[];
  alarms?: { t: number; priority: Priority }[];
  occupied?: { from: number; to: number }[];
  gaps?: { from: number; to: number; reason: string }[];
}
/** Stacked uPlot panes on one time axis, with overlays and a table view. Times are Unix seconds. */
export interface TrendChartProps { title: string; subtitle?: string; x: number[]; panes: TrendPane[]; tz?: string; zone?: string; overlays?: TrendOverlays; notLiveSince?: number; actions?: boolean }
export interface SparklineProps { values: (number | null)[]; width?: number; height?: number; band?: [number, number]; label?: string; precision?: number; unit?: string }
export interface StatTileProps {
  label: string; value?: number | string; unit?: string; precision?: number; period?: string; basis?: string;
  delta?: { value: number; unit?: string; precision?: number; vs: string; good: boolean };
  trend?: number[]; notMeasured?: boolean;
}
export interface HeatmapProps {
  title: string; rows: { label: string; values: (number | null)[] }[]; columns: string[];
  scale?: 'diverging' | 'sequential'; thresholds?: [number, number, number, number]; unit?: string; precision?: number; rowLabel?: string;
  describe?: (v: number) => string;
}
export interface ReportColumn { key: string; label: string; type?: 'text' | 'number' | 'link'; unit?: string; precision?: number; total?: boolean }
export interface ReportTableData { id: string; title: string; columns: ReportColumn[]; rows: Record<string, unknown>[] }
export interface ReportViewProps { title: string; kind: string; generated: string; nodeVersion?: string; revision?: string; params?: string; basis?: string; tables: ReportTableData[]; notes?: string[] }
export interface TimeRangePickerProps { value?: string; zone?: string; presets?: string[]; open?: boolean; onChange?: (preset: string) => void }
export interface QueryBarProps { mode?: 'search' | 'filter'; value?: string; result?: React.ReactNode; error?: React.ReactNode; onRun?: (q: string, mode: 'search' | 'filter') => void }

export declare function TrendChart(props: TrendChartProps): React.ReactElement;
export declare function Sparkline(props: SparklineProps): React.ReactElement;
export declare function StatTile(props: StatTileProps): React.ReactElement;
export declare function Heatmap(props: HeatmapProps): React.ReactElement;
export declare function ReportView(props: ReportViewProps): React.ReactElement;
export declare function TimeRangePicker(props: TimeRangePickerProps): React.ReactElement;
export declare function QueryBar(props: QueryBarProps): React.ReactElement;

// ---------- Menus and configuration ----------
export interface SelectProps { id: string; label?: string; options: (string | { value: string; label: string })[]; value?: string; defaultValue?: string; onChange?: React.ChangeEventHandler<HTMLSelectElement>; hint?: React.ReactNode; disabled?: boolean; className?: string }
export interface SwitchProps { id?: string; label: string; checked?: boolean; defaultChecked?: boolean; onCheckedChange?: (on: boolean) => void; disabled?: boolean }
export interface CheckboxProps { id: string; label: React.ReactNode; description?: React.ReactNode; checked?: boolean; defaultChecked?: boolean; onChange?: React.ChangeEventHandler<HTMLInputElement>; disabled?: boolean }
export interface FieldRowProps { label: string; htmlFor?: string; description?: React.ReactNode; locked?: React.ReactNode; children?: React.ReactNode }
export type MenuItem = { label: string; icon?: string; shortcut?: string; onSelect?: () => void; destructive?: boolean; disabled?: boolean; reason?: string } | { separator: true } | { heading: string };
export interface DropdownMenuProps { label?: string; icon?: string; items: MenuItem[]; open?: boolean; align?: 'start' | 'end' }
export interface CommandMenuProps { groups: { heading: string; items: { label: string; hint?: string; icon?: string; shortcut?: string }[] }[]; placeholder?: string; defaultQuery?: string }
export interface DraftBarProps { state?: 'editing' | 'validating' | 'refused' | 'published'; changes?: number; area?: string; findings?: number; revision?: string; by?: string; at?: string; onReview?: () => void; onDiscard?: () => void }
export interface PlanReviewProps {
  draft: string; revision: string;
  classes: { name: 'Presentation' | 'Meaning' | 'Command' | string; count: number; note?: string }[];
  effects: { tone: 'info' | 'warn' | 'danger'; text: string }[];
  findings: { code: string; text: string }[];
  /** Active sequences reading changed points; the publisher picks hold or run for each. */
  sequences?: { name: string; default?: 'hold' | 'run' }[];
}
export interface ConfigDiffProps { file: string; from: string; to: string; lines: { op: ' ' | '+' | '-'; text: string; a?: number; b?: number }[]; canRollBack?: boolean }
/** `nav`: the settings groups. In the built frame they stand in the left rail; the column of their own that the pictures show is not built. */
export interface SettingsLayoutProps { nav: { heading: string; items: { label: string; icon: string; badge?: string }[] }[]; current: string; title: string; description?: React.ReactNode; draft?: React.ReactNode; children?: React.ReactNode }
export interface SettingsSectionProps { title: string; description?: React.ReactNode; children?: React.ReactNode }

export declare function Select(props: SelectProps): React.ReactElement;
export declare function Switch(props: SwitchProps): React.ReactElement;
export declare function Checkbox(props: CheckboxProps): React.ReactElement;
export declare function FieldRow(props: FieldRowProps): React.ReactElement;
export declare function DropdownMenu(props: DropdownMenuProps): React.ReactElement;
export declare function CommandMenu(props: CommandMenuProps): React.ReactElement;
export declare function DraftBar(props: DraftBarProps): React.ReactElement;
export declare function PlanReview(props: PlanReviewProps): React.ReactElement;
export declare function ConfigDiff(props: ConfigDiffProps): React.ReactElement;
export declare function SettingsLayout(props: SettingsLayoutProps): React.ReactElement;
export declare function SettingsSection(props: SettingsSectionProps): React.ReactElement;

// ---------- Shell and screen pieces ----------
export interface PlaceRailItem { id: string; label: string; icon: string; depth: number; open?: boolean; attention?: { priority: Priority; count: number } }
export interface PlaceRailProps { items: PlaceRailItem[]; current?: string; view?: 'places' | 'systems' }
export interface AppShellProps {
  header: AppHeaderProps; band?: React.ReactNode; rail: PlaceRailProps; scope?: string;
  /** The open page of the mode (operator-workspace.md, "Where each page lives"). */
  page?: WorkspacePage;
  /** The mode shown; the header's switch lists those the person can use. */
  mode?: Mode;
  /** AI on for this site: adds Agents and the Stop agents switch. Proposals is there with AI on or off. */
  ai?: boolean; panel?: React.ReactNode; panelTitle?: string; onClosePanel?: () => void;
  /** Text for the dashed “Early prototype” strip. */
  prototype?: React.ReactNode; children?: React.ReactNode;
}
export interface SinceRow { priority?: Priority; icon?: string; subject: string; text: string; time: string; href?: string }
export interface SinceSummaryProps { since: string; sections: Partial<Record<'Changed in control' | 'Equipment and devices' | 'Schedules' | 'Configuration' | 'Agents', SinceRow[]>>; ai?: boolean; shiftNote?: { by: string; at: string; text: string }; onMarkSeen?: () => void }
/** Superseded for air handlers and terminal units by the equipment picture and its drawing state (equipment-views.md, AIO-242). Kept as the look of a stage and its values, not as the contract. */
export interface SchematicStripProps { label?: string; stages: { label: string; icon: string; points: (PointDisplayProps & { name: string })[] }[] }
export interface AlarmDetailProps {
  alarm: { priority: Priority; cls: string; acked?: boolean; subject: string; place: string; condition: string; point: PointDisplayProps; limit: string; since: string; occurrences: string;
    steps: string[]; notes: { by: string; at: string; text: string; agent?: boolean }[]; deviceText?: string; rule: { text: string; history: string[] } };
  chart?: React.ReactNode;
}
export declare function PlaceRail(props: PlaceRailProps): React.ReactElement;
export declare function AppShell(props: AppShellProps): React.ReactElement;
export declare function SinceSummary(props: SinceSummaryProps): React.ReactElement;
export declare function SchematicStrip(props: SchematicStripProps): React.ReactElement;
export declare function AlarmDetail(props: AlarmDetailProps): React.ReactElement;

// ---- v0.5 parts, review fixes and the Simple / Detailed view ----
export type View = 'simple' | 'detailed';
export declare function ViewProvider(props: { view?: View; children?: React.ReactNode }): React.ReactElement;
export declare function ViewSwitch(props: { value?: View; onChange?: (v: View) => void }): React.ReactElement;
export declare function useView(): View;
export declare const NORMAL_LEVELS: string[];
export type WriteOutcome = 'pending' | 'applied' | 'shadowed' | 'refused' | 'failed' | 'unknown';
export declare function OutcomeTag(props: { outcome?: WriteOutcome; level?: string; detail?: string }): React.ReactElement;
export declare function AgentChip(props: { name: string; sponsor?: string; issuedBy?: string }): React.ReactElement;
export declare function BandStack(props: { bands: { kind: 'not-live' | 'unreachable' | 'automation-stopped' | 'agents-stopped'; text: React.ReactNode; extra?: React.ReactNode }[] }): React.ReactElement;
export declare function AlarmStateTag(props: { active?: boolean; acked?: boolean; presentation?: 'normal' | 'shelved' | 'suppressed' | 'out-of-service'; until?: string }): React.ReactElement;
export declare function CaseStateTag(props: { state?: 'open' | 'snoozed' | 'acknowledged' | 'dismissed' | 'resolved'; severity?: 1 | 2 | 3 | 4; by?: string; byAgent?: boolean }): React.ReactElement;
export declare function Rollup(props: { count: number; kind: string; parts?: { n: number; word: string; tone?: string; icon?: string }[]; href?: string }): React.ReactElement;
export declare function LiveEditBar(props: { state?: 'dirty' | 'saved'; record?: string; revision?: number; by?: string; at?: string; reason?: string; onSave?: () => void }): React.ReactElement;
export declare const CHANGE_CLASSES: { key: 'label' | 'additive' | 'read' | 'binding' | 'control' | 'authority' | 'reachability'; name: string; note: string; who: string }[];
/** One entry of the Lineage tab (v0.8, AIO-880): where the value comes from, who reads it, who writes it in slot order. Cached records only. */
export interface LineageEntry { kind: string; name: string; /** The entry's own page; absent where the reader may not open it. */ href?: string; detail?: string; inControl?: boolean; broken?: boolean }
export declare function WhyPanel(props: { point: any; claims?: any[]; outside?: { priority: number; value: string; firstSeen: string }[]; /** One entry per fault rule or program that reads or writes the point. */ logic?: any[]; timeline?: any;
  lineage?: { source: LineageEntry[]; readers: LineageEntry[]; writers: LineageEntry[] };
  source?: { device: string; object: string; poll: string; last: string; bindings: string; rules: string } }): React.ReactElement;
export declare const OVERRIDE_REASONS: string[];
export declare function OverrideDialog(props: { pointName: string; point: any; unit?: string; value?: string; deviceUnit?: string; reason?: string; ends?: string[]; canUntilReleased?: boolean;
  plan?: { outcome: WriteOutcome; level?: string; expected: string; limits: string; resulting: string }; planMoved?: string }): React.ReactElement;
export declare function LiveAnnouncer(props: { message?: string }): React.ReactElement;
/* Added props on existing components:
   PointDisplay: outcome, outcomeLevel, outcomeDetail, marks, loading, onOpen, showControl (live=false always shows age)
   PriorityTag: compact · AttentionList: stacked, groups (Simple view folds acknowledged rows) · AppHeader: narrow, nodeReachable, lastHeard
   StopSwitch: short · ProposalDiff: proposerKind, role, issuedBy, state · ReadinessBoard: narrow · AppShell: narrow, view, showViewSwitch
   DraftBar states: applying, confirm (confirmBy), reverted (revertedAt, revertReason 'not_confirmed' | 'restarted' | 'asked') · SettingsLayout: pattern · TrendChart: clock '24' | '12'
   ReportView column type 'point' */

// ---- remaining review parts and workspaces ----
/** The two modes of the workspace (operator-workspace.md, "The shell"). An address never names the mode. */
export type Mode = 'building' | 'engineering';
export type BuildingPage =
  | 'Now' | 'Attention' | 'Cases' | 'Occupants' | 'Overrides' | 'Schedules' | 'My visit'
  | 'Trends' | 'Site summary' | 'Energy' | 'Reports' | 'Proposals' | 'Agents';
export type EngineeringPage =
  | 'Open work' | 'Readiness' | 'Tests' | 'Handover' | 'Model'
  | 'Node' | 'Settings' | 'Diagnostics' | 'Stop switches' | 'Security' | 'Updates and backups' | 'Certificates'
  | 'People and roles' | 'Sessions and access windows' | 'Drafts' | 'Audit' | 'Drivers' | 'Sequences';
export type WorkspacePage = BuildingPage | EngineeringPage;
/** How Engineering's one tree is arranged. */
export type TreeArrangement = 'building' | 'network' | 'logic';
export type BuiltInRole = 'Viewer' | 'Analyst' | 'Owner' | 'Operator' | 'Technician' | 'Engineer' | 'Administrator' | 'Auditor' | 'Security administrator';
/** The pages of each mode in the order of the rail, or of the views of the site in Engineering, in named groups. */
export declare const MODES: Record<Mode, { label: string; groups: { label: string; pages: WorkspacePage[] }[]; landing: WorkspacePage[] }>;
/** The first pages of a role, in order, for a person whose only role beside Viewer is that one and who has made no landing choice. A page is skipped until it has arrived and while the person may not use it; then the `landing` of the mode applies. Everyone else signs in to Now. The form that gives the Analyst role for energy sets the person's own choice to Energy. */
export declare const FIRST_PAGES: Partial<Record<BuiltInRole, WorkspacePage[]>>;
export declare const CASE_STATES: string[];
export declare function RuleAnswer(props: { answer?: 'fault' | 'clear' | 'not-evaluated'; reason?: string; rule?: string; at?: string }): React.ReactElement;
export declare function CoverageTag(props: { state?: 'does-not-apply' | 'cannot-bind' | 'bound-no-gate' | 'ready' | 'in-trial' | 'live' | 'paused'; detail?: string }): React.ReactElement;
export declare function TrialProgress(props: { days?: number; frames?: number; needDays?: number; needFrames?: number; faults?: number }): React.ReactElement;
export declare function ImpactLine(props: { value?: string; low?: string; high?: string; unit: string; period: string; basis?: 'measured' | 'card'; source?: string }): React.ReactElement;
export declare function CommissioningBanner(props: { equipment: string; until: string; daysLeft: number; by?: string; held?: { alarms: number; rules: number } }): React.ReactElement;
export declare function CheckoutRow(props: { point: string; command: string; expected: string; feedback?: any; windowLeft?: number; windowTotal?: number; result?: 'waiting' | 'judging' | 'pass' | 'fail' | 'attested'; touch?: boolean }): React.ReactElement;
export declare const ATTEST_REASONS: string[];
export declare function AttestForm(props: { point: string; reason?: string; touch?: boolean }): React.ReactElement;
export declare function WitnessStrip(props: { engineer?: string; witness?: string; state?: 'joined' | 'waiting' | 'refused' }): React.ReactElement;
export declare function OverrideRow(props: { point: string; value: string; by: string; reason: string; since: string; ends: string; pastReview?: boolean; expiringSoon?: boolean; canTakeOver?: boolean; mine?: boolean }): React.ReactElement;
export declare function ScheduleTimeline(props: { title: string; lanes: { name: string; kind: 'schedule' | 'override' | 'demand' | 'sequence'; bars: { from: number; to: number; label: string }[] }[]; now?: number; quality?: 'ok' | 'bad'; qualityNote?: string; hourCycle?: 12 | 24 }): React.ReactElement;
export declare function ChainCheck(props: { intact?: boolean; checked: string; entries?: number; brokenAt?: number }): React.ReactElement;
export declare function AuditEntry(props: { seq: number; at: string; principal: string; kind?: 'person' | 'agent'; role?: string; sponsor?: string; issuedBy?: string; origin?: 'on site' | 'site link'; action: string; target?: string; broken?: boolean }): React.ReactElement;
export declare function ModeTag(props: { mode?: 'shadow' | 'live' | 'held' | 'rolled-back' | 'parked'; evidence?: string }): React.ReactElement;
export declare function PromotionChecklist(props: { revision: string; items: { text: string; done?: boolean; blocking?: boolean; detail?: string }[] }): React.ReactElement;
export declare function SequenceText(props: { lines: string[]; findings?: Record<number, { code: string; text: string }> }): React.ReactElement;
export declare function BlockPalette(props: { groups: { name: string; blocks: string[] }[] }): React.ReactElement;
export declare function TestRun(props: { name: string; steps: { kind: 'set' | 'release' | 'wait' | 'expect' | 'conform' | 'observe'; text: string; state: 'waiting' | 'running' | 'pass' | 'fail' | 'skipped'; result?: string }[]; maxDuration: string; elapsed: string; unattended?: boolean; state?: string }): React.ReactElement;
export declare function ImportPreview(props: { file: string; rows: { id: number; point: string; change: string; meaning?: string | null; decision?: 'accept' | 'reject' }[] }): React.ReactElement;
export declare function AgentCard(props: { name: string; sponsor?: string; issuedBy?: string; role?: string; levels?: { kind: string; level: 0 | 1 | 2 | 3 | 4 }[]; budgets?: { label: string; used: number; of: number }[]; dropped?: string; recordExpires?: string; claims?: { point: string; value: string; left: string }[]; refusals?: { code: string; text: string; at: string }[]; acts?: { text: string; at: string; undo?: boolean }[]; creatorDisabled?: boolean }): React.ReactElement;
export declare function AlarmActionDialog(props: { kind?: 'acknowledge' | 'shelve' | 'out-of-service'; subject?: string; count?: number; noteRequired?: boolean; onConfirm?: () => void }): React.ReactElement;
/* Also: ViewSwitch workspaceDefault, page, onMakeDefault, onReset · AppShell workspaceView, rail null · AppHeader canStopAgents, canStopAutomation, attention
   ProposalDiff expiresIn, rejectReason, decidedBy · GraphBlock live, port quality (boundary inputs only) · CaseStateTag until, review states */
// ---- third pass and owner decisions of 19 December ----
export declare const BREAKPOINTS: { narrow: number; compact: number; search: number; wide: number };
export declare function useNarrow(): boolean;
export declare function PlanOutcome(props: { plan: { outcome: 'applied' | 'shadowed' | 'refused'; level?: string; rule?: string } }): React.ReactElement;
export declare const TRACE_STEPS: string[];
export declare function StaleTrace(props: { brokenAt?: number | null; verdict?: string; evidence?: string; next?: string; checks?: Record<string, string>; checkedAt?: string }): React.ReactElement;
export declare const AUTONOMY: string[];
export declare function MaintenanceBanner(props: { equipment: string; ends: string; by?: string; reason?: string; held?: { alarms: number; rules: number }; overrides?: number }): React.ReactElement;
export declare function ComfortCall(props: { kind: string; source: string; callerText: string; at: string; snapshot?: any[]; acts?: { text: string; by: string; at: string; icon?: string }[]; followUp?: { text: string; done?: boolean } }): React.ReactElement;
export declare function PersonRow(props: { name: string; role: string; issuer: string; outside?: boolean; accessEnds?: string | null; lastSignIn?: string }): React.ReactElement;
export declare function DeviceCounters(props: { device: string; since: string; counters: { name: string; hour: string; total: string; note?: string; warn?: boolean }[] }): React.ReactElement;
export declare function ReadingRound(props: { title: string; readings: { name: string; place: string; range: string; unit: string; value?: string; outOfRange?: boolean; done?: string }[] }): React.ReactElement;
/* Changed: ControlBadge levels 'field-schedule', 'default' and 'left-at' replace 'device' and 'configured', with managed, following and value; kind 'override' | 'setpoint' · PointDisplay outOfUse { review }, manual { by, at }
   OverrideDialog selection { count, label, points, more, max } and plan.summary · OverrideRow group { count, points }
   PlanReview classes[].publishers and publish { you, text } (CHANGE_CLASSES has no role) · CheckoutRow feedbackInDoubt (no Pass button)
   WitnessStrip required · AuditEntry origin 'on site' | 'routed' · ImportPreview rows[].confirmed · AgentCard autonomy 0–4, budgets[], suspended, recordExpires, creatorDisabled
   AttentionList rows[].ackState 'pending' | 'unreachable' · AppHeader live, asOf · AppShell narrow defaults to useNarrow() · WhyPanel trace
   AlarmDetail alarm.active, presentation, until; notes[].sponsor, issuedBy */
declare global { interface Window { Kelva: typeof import('./index') } }
