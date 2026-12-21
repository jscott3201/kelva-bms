import * as React from 'react';
import { Icon, cx } from './primitives.jsx';

const PRIORITY = {
  critical: { word: 'Critical', shape: 'shape-square' },
  high: { word: 'High', shape: 'shape-triangle' },
  medium: { word: 'Medium', shape: 'shape-diamond' },
  low: { word: 'Low', shape: 'shape-circle' },
};
// compact: shape only, with the word for screen readers. For trees, summaries and counters, never for the attention list.
export function PriorityTag({ priority = 'medium', compact = false, className }) {
  const p = PRIORITY[priority];
  if (compact) return <span className={cx('kv-prio', 'kv-prio--compact', 'kv-prio--c-' + priority, className)} title={p.word}><Icon name={p.shape} size={12} /><span className="kv-sr">{p.word}</span></span>;
  return <span className={cx('kv-prio', 'kv-prio--' + priority, className)}><Icon name={p.shape} size={12} />{p.word}</span>;
}

const QUALITY = {
  stale: { word: 'stale', icon: 'clock', tone: 'warn' },
  fault: { word: 'fault', icon: 'alert', tone: 'danger' },
  down: { word: 'down', icon: 'ban', tone: 'danger' },
  disabled: { word: 'disabled', icon: 'minus', tone: 'quiet' },
  'never-read': { word: 'never read', icon: 'dashed', tone: 'quiet' },
  'device-override': { word: 'overridden at device', icon: 'chip', tone: 'warn' },
  'out-of-service': { word: 'out of service', icon: 'wrench', tone: 'quiet' },
};
export function QualityTag({ quality }) {
  if (!quality || quality === 'ok') return null;
  const q = QUALITY[quality];
  return <span className={cx('kv-tag', 'kv-tone--' + q.tone)}><Icon name={q.icon} size={12} />{q.word}</span>;
}

const LEVELS = {
  emergency: { word: 'Emergency', tone: 'danger' },
  operator: { word: 'Operator', tone: 'person', icon: 'hand' },
  demand: { word: 'Demand', tone: 'warn' },
  agent: { word: 'Agent', tone: 'agent' },
  request: { word: 'Request', tone: 'neutral' },
  sequence: { word: 'Sequence', tone: 'auto' },
  schedule: { word: 'Schedule', tone: 'auto' },
  'field-schedule': { word: 'Field schedule', tone: 'auto' },
  outside: { word: 'Outside', tone: 'outside' },
  default: { word: 'Default', tone: 'quiet' },
  'left-at': { word: 'Left at', tone: 'warn' },
};
// Who is in control of a commandable point. Level names are the node's, never BACnet numbers;
// a slot number appears only for another writer's slot on a device array; over a virtual array it reads "Outside".
// A field schedule says whether the node manages or only observes it; the relinquish default is "Default", marked
// following on a shared point; an empty array with no relinquish default reads "Left at" the value the device holds.
// kind: 'override' (dated, in the override register) or 'setpoint' (a standing Operator setpoint on a point no automation writes: no end date).
export function ControlBadge({ level = 'default', priority, until, shadowing = 0, writer, kind = 'override', managed = false, following = false, value }) {
  const l = LEVELS[level];
  const word = level === 'outside' && priority ? `Outside at ${priority}`
    : level === 'operator' && kind === 'setpoint' ? 'Operator setpoint'
    : level === 'field-schedule' ? `Field schedule, ${managed ? 'managed' : 'observed'}`
    : level === 'default' && following ? 'Default, following'
    : level === 'left-at' && value ? `Left at ${value}`
    : l.word;
  const label = [word, writer && `(${writer})`, until && `until ${until}`, shadowing ? `shadows ${shadowing} weaker claim${shadowing > 1 ? 's' : ''}` : ''].filter(Boolean).join(' ');
  return (
    <span className={cx('kv-tag', 'kv-tone--' + l.tone)} title={label} aria-label={label}>
      {level === 'agent' ? <Icon name="spark" size={12} /> : l.icon ? <Icon name={l.icon} size={12} /> : null}
      {word}
      {until ? <span className="kv-ctl__until">· until {until}</span> : null}
      {shadowing ? <span className="kv-ctl__shadow" aria-hidden="true">+{shadowing}</span> : null}
    </span>
  );
}

// Write outcomes. The value beside it is always the device's read-back.
const OUTCOME = {
  pending: { word: 'Pending', icon: 'clock', tone: 'info' },
  applied: { word: 'Applied', icon: 'circle-check', tone: 'ok' },
  shadowed: { word: 'Shadowed', icon: 'layers', tone: 'warn' },
  refused: { word: 'Refused', icon: 'octagon-alert', tone: 'danger' },
  failed: { word: 'Failed', icon: 'triangle-alert', tone: 'danger' },
  unknown: { word: 'Outcome unknown', icon: 'circle-alert', tone: 'warn' },
};
export function OutcomeTag({ outcome = 'pending', level, detail }) {
  const o = OUTCOME[outcome];
  const extra = outcome === 'shadowed' && level ? ` by ${LEVELS[level] ? LEVELS[level].word : level}`
    : outcome === 'unknown' ? ' · not resent' : '';
  return <span className={cx('kv-tag', 'kv-tone--' + o.tone)} role="status"><Icon name={o.icon} size={12} />{o.word}{extra}{detail ? <span className="kv-ctl__until">· {detail}</span> : null}</span>;
}

// An alarm's three separate facts: is the condition there, has a person acknowledged it, and how it is presented.
const PRESENT = { normal: null, shelved: { word: 'Shelved', icon: 'clock' }, suppressed: { word: 'Suppressed', icon: 'eye-off' }, 'out-of-service': { word: 'Out of service', icon: 'ban' } };
export function AlarmStateTag({ active = true, acked = false, presentation = 'normal', until }) {
  const p = PRESENT[presentation];
  return (
    <span className="kv-alst">
      <span className={cx('kv-tag', active ? 'kv-tone--danger' : 'kv-tone--quiet')}><Icon name={active ? 'circle-alert' : 'circle-check'} size={12} />{active ? 'Active' : 'Cleared'}</span>
      <span className={cx('kv-tag', acked ? 'kv-tone--quiet' : 'kv-tone--neutral')}><Icon name={acked ? 'check' : 'bell'} size={12} />{acked ? 'Acknowledged' : 'Not acknowledged'}</span>
      {p ? <span className="kv-tag kv-tone--warn"><Icon name={p.icon} size={12} />{p.word}{until ? <span className="kv-ctl__until">until {until}</span> : null}</span> : null}
    </span>
  );
}
// A fault case: its own lifecycle, separate from alarms. Severity 1 is worst.
const CASE = {
  new: { word: 'New', tone: 'neutral', icon: 'circle-dashed' },
  acknowledged: { word: 'Acknowledged', tone: 'quiet', icon: 'check' },
  diagnosed: { word: 'Diagnosed', tone: 'quiet', icon: 'search' },
  'in-work': { word: 'In work', tone: 'neutral', icon: 'wrench' },
  'fix-claimed': { word: 'Fix claimed', tone: 'info', icon: 'circle-check' },
  retest: { word: 'Re-test', tone: 'info', icon: 'rotate-ccw' },
  'closed-verified': { word: 'Closed verified', tone: 'ok', icon: 'circle-check' },
  'closed-unverified': { word: 'Closed unverified', tone: 'warn', icon: 'circle-minus' },
  dismissed: { word: 'Dismissed', tone: 'quiet', icon: 'x' },
  snoozed: { word: 'Snoozed', tone: 'warn', icon: 'clock' },
};
export const CASE_STATES = Object.keys(CASE);
export function CaseStateTag({ state = 'new', severity, until, by, byAgent }) {
  const c = CASE[state];
  return (
    <span className="kv-alst">
      {severity ? <span className="kv-tag kv-tone--quiet kv-num">Severity {severity}</span> : null}
      <span className={cx('kv-tag', 'kv-tone--' + c.tone)}><Icon name={c.icon} size={12} />{c.word}{state === 'snoozed' && until ? <span className="kv-ctl__until">until {until}</span> : null}</span>
      {by ? <span className="kv-ctl__until">by {byAgent ? <span className="kv-tone-text--agent"><Icon name="sparkles" size={12} /> {by}</span> : by}</span> : null}
    </span>
  );
}

// Who an agent is: sponsored (acts for a person) or standalone (issued by an administrator, its own grants).
export function AgentChip({ name, sponsor, issuedBy }) {
  return (
    <span className="kv-agent">
      <span className="kv-tag kv-tone--agent"><Icon name="sparkles" size={12} />{name}</span>
      <span className="kv-agent__who">{sponsor ? `for ${sponsor}` : `standalone · issued by ${issuedBy || 'an administrator'}`}</span>
    </span>
  );
}

// Several bands at once stack in a fixed order: not live, automation stopped, agents stopped.
export function BandStack({ bands = [] }) {
  const order = { 'not-live': 0, 'automation-stopped': 1, 'agents-stopped': 2 };
  const sorted = [...bands].sort((a, b) => order[a.kind] - order[b.kind]);
  return <div className={cx('kv-bands', sorted.length > 1 && 'kv-bands--many')} data-more={sorted.length > 1 ? `+${sorted.length - 1} more` : undefined}>
    {sorted.map((b) => <StatusBand key={b.kind} kind={b.kind} extra={b.extra}>{b.text}</StatusBand>)}
  </div>;
}

export function StatusBand({ kind = 'not-live', children, extra }) {
  const icon = kind === 'not-live' ? 'pause' : kind === 'unreachable' ? 'unplug' : 'stop';
  return <div className="kv-band" role="status"><Icon name={icon} size={16} />{children}{extra ? <span className="kv-band__extra">{extra}</span> : null}</div>;
}

export function StopSwitch({ kind = 'agents', tripped = false, touch = false, short = false, onClick }) {
  const word = kind === 'agents' ? 'agents' : 'automation';
  return (
    <button type="button" className={cx('kv-stop', tripped && 'kv-stop--tripped', touch && 'kv-stop--touch')} onClick={onClick} aria-haspopup="dialog" aria-label={tripped ? undefined : `Stop ${word}`}>
      <Icon name="stop" size={16} />{tripped ? `${word[0].toUpperCase() + word.slice(1)} stopped` : short ? (kind === 'agents' ? 'Agents' : 'Automation') : `Stop ${word}`}
    </button>
  );
}
