import * as React from 'react';
import { Icon, cx, Button, Badge, Input, Label } from './primitives.jsx';
import { PointDisplay } from './point.jsx';
import { AgentChip, ControlBadge } from './status.jsx';
import { Select } from './config.jsx';

const Tag = ({ tone = 'quiet', icon, children, dashed }) => (
  <span className={cx('kv-tag', 'kv-tone--' + tone, dashed && 'kv-tag--dashed')}>{icon ? <Icon name={icon} size={12} /> : null}{children}</span>
);
const Bar = ({ value, max, label, text }) => (
  <div className="kv-prog">
    <div className="kv-prog__head"><span>{label}</span><span className="kv-num">{text}</span></div>
    <div className="kv-prog__track" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={max} aria-valuenow={value}>
      <span className="kv-prog__fill" style={{ width: Math.min(100, (value / max) * 100) + '%' }} />
    </div>
  </div>
);

// ---------- fault case parts ----------
const ANSWER = { fault: { word: 'Fault', tone: 'danger', icon: 'triangle-alert' }, clear: { word: 'Clear', tone: 'ok', icon: 'circle-check' }, 'not-evaluated': { word: 'Not evaluated', tone: 'quiet', icon: 'circle-dashed' } };
export function RuleAnswer({ answer = 'clear', reason, rule, at }) {
  const a = ANSWER[answer];
  return <span className="kv-alst"><Tag tone={a.tone} icon={a.icon}>{a.word}</Tag>{reason ? <span className="kv-ctl__until">{reason}</span> : null}{rule ? <code className="code kv-ctl__until">{rule}</code> : null}{at ? <span className="kv-ctl__until kv-num">{at}</span> : null}</span>;
}
const COVER = {
  'does-not-apply': { word: 'Does not apply', tone: 'quiet', icon: 'minus' },
  'cannot-bind': { word: 'Cannot bind', tone: 'warn', icon: 'circle-alert' },
  'bound-no-gate': { word: 'Bound, no gate', tone: 'warn', icon: 'circle-minus' },
  ready: { word: 'Ready', tone: 'neutral', icon: 'circle-dashed' },
  'in-trial': { word: 'In trial', tone: 'info', icon: 'flask-conical', dashed: true },
  live: { word: 'Live', tone: 'ok', icon: 'circle-check' },
  paused: { word: 'Paused', tone: 'quiet', icon: 'circle-pause' },
};
export function CoverageTag({ state = 'ready', detail }) {
  const c = COVER[state];
  return <span className="kv-alst"><Tag tone={c.tone} icon={c.icon} dashed={c.dashed}>{c.word}</Tag>{detail ? <span className="kv-ctl__until">{detail}</span> : null}</span>;
}
// A rule goes live only after 7 days AND 1,000 evaluated frames in trial.
export function TrialProgress({ days = 0, frames = 0, needDays = 7, needFrames = 1000, faults = 0 }) {
  const done = days >= needDays && frames >= needFrames;
  return (
    <div className="kv-trial">
      <Bar label="Days in trial" value={days} max={needDays} text={`${days} of ${needDays}`} />
      <Bar label="Evaluated frames" value={frames} max={needFrames} text={`${frames.toLocaleString()} of ${needFrames.toLocaleString()}`} />
      <p className="kv-trial__note">{done ? 'Both met: ready to promote.' : `Needs both. ${faults} would-be fault${faults === 1 ? '' : 's'} so far, none raised.`}</p>
    </div>
  );
}
// Impact always says what it rests on: a measurement, or the rule card's range.
export function ImpactLine({ value, low, high, unit, period, basis = 'measured', source }) {
  const fig = basis === 'measured' ? `${value} ${unit}` : `${low}–${high} ${unit}`;
  return (
    <div className="kv-impact">
      <span className="kv-impact__fig kv-num">{fig}</span><span className="kv-impact__per">{period}</span>
      <span className="kv-impact__basis">{basis === 'measured' ? `Measured: ${source}` : `Estimate from the rule card's range, not measured here${source ? ` (${source})` : ''}`}</span>
    </div>
  );
}

// ---------- commissioning ----------
// In maintenance: on equipment, an end time (4 h by default, at most 7 days); its alarms are suppressed, its fault rules excluded,
// optionally with an override group. Plainly not a lockout.
export function MaintenanceBanner({ equipment, ends, by, reason, held = { alarms: 0, rules: 0 }, overrides }) {
  return (
    <div className="kv-combanner" role="status">
      <Icon name="wrench" size={16} />
      <span><b>{equipment} is in maintenance</b> until {ends}{by ? ` · ${by}` : ''}{reason ? ` · ${reason}` : ''}. Alarms suppressed ({held.alarms}), fault rules excluded ({held.rules}){overrides ? `, ${overrides} points overridden as one group` : ''}. <b>This is not a lockout:</b> isolate the equipment at the unit.</span>
      <span className="kv-hdr__spacer" /><Button size="sm" variant="ghost">End now…</Button><Button size="sm" variant="outline">Extend…</Button>
    </div>
  );
}
export function CommissioningBanner({ equipment, until, daysLeft, by, held = { alarms: 0, rules: 0 } }) {
  return (
    <div className="kv-combanner" role="status">
      <Icon name="wrench" size={16} />
      <span><b>{equipment} is in commissioning</b> until {until} ({daysLeft} days left){by ? ` · set by ${by}` : ''}. Its alarms are out of service ({held.alarms}) and its fault rules stay in trial ({held.rules}) until then.</span>
      <span className="kv-hdr__spacer" /><Button size="sm" variant="ghost">End now…</Button><Button size="sm" variant="outline">Extend…</Button>
    </div>
  );
}

const CHECK = { judging: { word: 'Judging', tone: 'info', icon: 'clock', dashed: true }, pass: { word: 'Pass', tone: 'ok', icon: 'circle-check' }, fail: { word: 'Fail', tone: 'danger', icon: 'triangle-alert' },
  attested: { word: 'Attested', tone: 'neutral', icon: 'pencil' }, waiting: { word: 'Not run', tone: 'quiet', icon: 'circle-dashed' } };
// One checkout step: send a command, watch for the expected feedback within the judging window.
// The node judges pass or fail from the feedback. A person never presses Pass: they retest, or attest with a reason when the feedback itself is in doubt.
export function CheckoutRow({ point, command, expected, feedback, windowLeft, windowTotal = 60, result = 'waiting', touch = false, feedbackInDoubt = false }) {
  const r = CHECK[result];
  const size = touch ? 'touch' : 'sm';
  return (
    <div className={cx('kv-chk', touch && 'kv-chk--touch')}>
      <div className="kv-chk__what"><b>{point}</b><span className="kv-att__place">Command <span className="kv-num">{command}</span> · expect {expected}</span>
        {feedback ? <span className="kv-chk__fb">Feedback <PointDisplay size="cell" {...feedback} /></span> : null}</div>
      {result === 'judging' ? <div className="kv-chk__clock" aria-live="polite"><span className="kv-num">{windowLeft}</span><span>s left of {windowTotal} · node judging</span></div> : <Tag tone={r.tone} icon={r.icon} dashed={r.dashed}>{r.word}</Tag>}
      <div className="kv-chk__acts">
        {result === 'waiting' ? <Button size={size}>Send command</Button> : null}
        {result === 'fail' ? <><Button size={size} variant="outline">Retest</Button>{feedbackInDoubt ? <Button size={size} variant="outline">Attest…</Button> : null}</> : null}
        {result === 'waiting' && feedbackInDoubt ? <Button size={size} variant="outline">Attest…</Button> : null}
      </div>
    </div>
  );
}
export const ATTEST_REASONS = ['Observed at the equipment', 'Feedback point not installed', 'Verified with a handheld meter', 'Verified by the controls vendor'];
export function AttestForm({ point, reason = ATTEST_REASONS[0], touch = false }) {
  const [r, setR] = React.useState(reason);
  return (
    <section className={cx('kv-card', 'kv-attest', touch && 'kv-attest--touch')} aria-label={`Attest ${point}`}>
      <header className="kv-card__header"><h3 className="kv-card__title">Attest {point}</h3><p className="kv-card__desc">You are signing that this works. Your name goes on the record.</p></header>
      <div className="kv-card__content kv-ovr__body">
        <fieldset className="kv-ovr__reasons"><legend className="kv-label">How you know</legend>
          {ATTEST_REASONS.map((x) => <label key={x} className={cx('kv-chip', r === x && 'kv-chip--on')}><input type="radio" name="att" checked={r === x} onChange={() => setR(x)} />{x}</label>)}</fieldset>
        <div><Label htmlFor="att-n">Note</Label><Input id="att-n" placeholder="Damper strokes fully, end switch made" /></div>
        <div className="kv-photo"><Icon name="plus" size={16} /><span>Add a photo</span><span className="kv-att__place">Optional · stays on the node</span></div>
      </div>
      <footer className="kv-card__footer"><Button variant="ghost">Cancel</Button><Button>Attest</Button></footer>
    </section>
  );
}
// A remote engineer's test write needs an on-site witness; both names go on the record.
// Shown only where the site requires a witness for remote test writes (a site setting an administrator can change).
export function WitnessStrip({ engineer, witness, state = 'joined', required = true }) {
  if (!required) return null;
  return (
    <div className={cx('kv-witness', 'kv-witness--' + state)} role="status">
      <Icon name={state === 'joined' ? 'user' : state === 'waiting' ? 'clock' : 'octagon-alert'} size={16} />
      {state === 'joined' ? <span><b>{witness}</b> is witnessing on site. Test writes by {engineer} record both names.</span>
        : state === 'waiting' ? <span>Waiting for an on-site witness. Test writes are held until someone at the site joins.</span>
        : <span><b>Refused:</b> no witness has joined. Remote test writes need a named person on site (rule CK-02).</span>}
    </div>
  );
}

// ---------- overrides ----------
// group: an override placed on a selection in one act ({ count, points: [names] }); the row releases them all or opens to release one by one.
export function OverrideRow({ point, value, by, reason, since, ends, pastReview, expiringSoon, canTakeOver = false, mine = false, group }) {
  const [open, setOpen] = React.useState(false);
  return (
    <div className="kv-ovrrow-wrap">
      <div className="kv-ovrrow">
        <span className="kv-tone-text--quiet"><Icon name="hand" size={16} /></span>
        <div className="kv-ovrrow__main">
          <span>{group ? <><b>{group.count} points</b> · {point}</> : <b>{point}</b>} held at <span className="kv-num">{value}</span></span>
          <span className="kv-att__place">{by} · {reason} · since {since} · {ends}</span>
          {group ? <button type="button" className="kv-att__foldbtn kv-ovrrow__fold" aria-expanded={open} onClick={() => setOpen(!open)}><Icon name={open ? 'chevron-down' : 'chevron-right'} size={14} />{open ? 'Hide' : 'Show'} the {group.count} points</button> : null}
        </div>
        <div className="kv-ovrrow__flags">
          {pastReview ? <Tag tone="warn" icon="triangle-alert">Review date passed</Tag> : null}
          {expiringSoon ? <Tag tone="quiet" icon="clock">Ends within 8 h</Tag> : null}
        </div>
        <div className="kv-ovrrow__acts">
          {mine || canTakeOver ? <Button size="sm" variant="destructive">{group ? 'Release all…' : 'Release…'}</Button> : null}
          {mine ? <Button size="sm" variant="ghost">Extend…</Button> : null}
          {!mine && canTakeOver ? <Button size="sm" variant="ghost">Take over…</Button> : null}
        </div>
      </div>
      {group && open ? <ul className="kv-ovrrow__list">{group.points.map((p) => <li key={p}><span>{p}</span>{mine || canTakeOver ? <Button size="sm" variant="ghost">Release…</Button> : null}</li>)}</ul> : null}
    </div>
  );
}

// ---------- schedule timeline ----------
export function ScheduleTimeline({ title, lanes = [], now = 9.83, quality = 'ok', qualityNote, hourCycle = 24 }) {
  // lanes: { name, kind: 'schedule'|'override'|'demand'|'sequence', bars: [{ from, to, label }] } with hours 0..48 (today, tomorrow)
  const pct = (h) => (h / 48) * 100;
  const ticks = [0, 6, 12, 18, 24, 30, 36, 42, 48];
  const lab = (h) => { const x = h % 24; return hourCycle === 12 ? `${x % 12 || 12}${x < 12 ? 'a' : 'p'}` : String(x).padStart(2, '0'); };
  return (
    <section className="kv-card kv-sch" aria-label={title}>
      <header className="kv-card__header"><h3 className="kv-card__title">{title}</h3>
        {quality !== 'ok' ? <p className="kv-sch__bad"><Icon name="circle-alert" size={14} />{qualityNote}</p> : <p className="kv-card__desc">Today and tomorrow, site time</p>}</header>
      <div className={cx('kv-card__content', quality !== 'ok' && 'kv-sch--bad')}>
        <div className="kv-sch__axis"><span /><div className="kv-sch__ticks">{ticks.map((t) => <span key={t} style={{ left: pct(t) + '%' }}>{t === 24 ? 'Tomorrow' : lab(t)}</span>)}</div></div>
        {lanes.map((l) => (
          <div key={l.name} className="kv-sch__row"><span className="kv-sch__name">{l.name}</span>
            <div className="kv-sch__lane">
              {l.bars.map((b) => <span key={b.label} className={'kv-sch__bar kv-tl__bar--' + l.kind} style={{ left: pct(b.from) + '%', width: pct(b.to - b.from) + '%' }} title={b.label}><span>{b.label}</span></span>)}
              <span className="kv-tl__now" style={{ left: pct(now) + '%' }} aria-hidden="true" />
              <span className="kv-sch__midnight" style={{ left: '50%' }} aria-hidden="true" />
            </div></div>
        ))}
        <ul className="kv-sr">{lanes.flatMap((l) => l.bars.map((b) => <li key={l.name + b.label}>{l.name}: {b.label}</li>))}</ul>
      </div>
    </section>
  );
}

// ---------- audit reader ----------
export function ChainCheck({ intact = true, checked, entries, brokenAt }) {
  return (
    <div className={cx('kv-chain', !intact && 'kv-chain--broken')} role="status">
      <Icon name={intact ? 'shield-check' : 'octagon-alert'} size={18} />
      {intact ? <span><b>Chain intact.</b> {entries.toLocaleString()} entries checked at {checked}.</span>
        : <span><b>Chain broken at entry {brokenAt.toLocaleString()}.</b> Entries before it are verified; from it on they cannot be trusted. Checked {checked}.</span>}
    </div>
  );
}
// origin uses the node's words: 'on site', or 'routed' (a remote session through the site link).
export function AuditEntry({ seq, at, principal, kind = 'person', role, sponsor, issuedBy, origin = 'on site', action, target, broken }) {
  return (
    <div className={cx('kv-audit', broken && 'kv-audit--broken')}>
      <span className="kv-num kv-audit__seq">#{seq}</span>
      <span className="kv-num kv-audit__at">{at}</span>
      <span className="kv-audit__who">{kind === 'agent' ? <AgentChip name={principal} sponsor={sponsor} issuedBy={issuedBy} /> : <><b>{principal}</b>{role ? <span className="kv-ctl__until"> · {role}</span> : null}</>}</span>
      <span className="kv-audit__what">{action} <span className="kv-att__place">{target}</span></span>
      <span className="kv-audit__origin"><Icon name={origin === 'on site' ? 'map-pin' : 'network'} size={12} />{origin === 'on site' ? 'on site' : 'routed (remote)'}</span>
    </div>
  );
}

// ---------- deployments and the sequence editor ----------
const MODE = { shadow: { word: 'Shadow', tone: 'info', icon: 'eye', dashed: true }, live: { word: 'Live', tone: 'auto', icon: 'play' }, held: { word: 'Held', tone: 'warn', icon: 'pause' },
  'rolled-back': { word: 'Rolled back', tone: 'quiet', icon: 'rotate-ccw' }, parked: { word: 'Parked', tone: 'quiet', icon: 'circle-minus' } };
export function ModeTag({ mode = 'shadow', evidence }) {
  const m = MODE[mode];
  return <span className="kv-alst"><Tag tone={m.tone} icon={m.icon} dashed={m.dashed}>{m.word}</Tag>{evidence ? <span className="kv-ctl__until">evidence: {evidence}</span> : null}</span>;
}
export function PromotionChecklist({ items = [], revision }) {
  const blocking = items.filter((i) => !i.done && i.blocking).length;
  return (
    <section className="kv-card kv-promo" aria-label="Promotion checklist">
      <header className="kv-card__header"><h3 className="kv-card__title">Promote {revision} to live</h3>
        <p className="kv-card__desc">{blocking ? `${blocking} item${blocking > 1 ? 's' : ''} block promotion.` : 'Nothing blocks promotion.'}</p></header>
      <ul className="kv-card__content kv-promo__list">{items.map((i) => (
        <li key={i.text} className={cx(!i.done && i.blocking && 'kv-promo--block')}>
          <span className={'kv-tone-text--' + (i.done ? 'ok' : i.blocking ? 'danger' : 'quiet')}><Icon name={i.done ? 'circle-check' : i.blocking ? 'octagon-alert' : 'circle-dashed'} size={16} /></span>
          <span>{i.text}{i.detail ? <span className="kv-att__place">{i.detail}</span> : null}</span>
          <span className="kv-att__place">{i.done ? 'done' : i.blocking ? 'blocks' : 'advised'}</span>
        </li>))}</ul>
      <footer className="kv-card__footer"><Button variant="ghost">Keep in shadow</Button><Button disabled={blocking > 0}>Promote {revision}…</Button></footer>
    </section>
  );
}
// Text form of a sequence, findings in the gutter by stable code.
export function SequenceText({ lines = [], findings = {} }) {
  return (
    <div className="kv-seqtext" role="region" aria-label="Sequence text">
      {lines.map((l, i) => { const f = findings[i + 1]; return (
        <div key={i} className={cx('kv-seqtext__line', f && 'kv-seqtext__line--f')}>
          <span className="kv-seqtext__gutter">{f ? <span className="kv-tone-text--danger" title={f.text}><Icon name="octagon-alert" size={12} /></span> : null}<span className="kv-num">{i + 1}</span></span>
          <code>{l}</code>{f ? <span className="kv-seqtext__f"><code className="code">{f.code}</code> {f.text}</span> : null}
        </div>); })}
    </div>
  );
}
export function BlockPalette({ groups = [] }) {
  return (
    <nav className="kv-palette" aria-label="Blocks">
      <Input aria-label="Find a block" placeholder="Find a block" />
      {groups.map((g) => <div key={g.name}><div className="kv-menu__head">{g.name}</div>
        {g.blocks.map((b) => <button key={b} type="button" className="kv-palette__item"><Icon name="grip-vertical" size={14} />{b}</button>)}</div>)}
    </nav>
  );
}

// ---------- functional test run ----------
const STEP = { set: 'hand', release: 'undo-2', wait: 'clock', expect: 'search', conform: 'list-checks', observe: 'eye' };
const SSTATE = { pass: ['ok', 'circle-check', 'Pass'], fail: ['danger', 'triangle-alert', 'Fail'], running: ['info', 'clock', 'Running'], waiting: ['quiet', 'circle-dashed', 'Not started'], skipped: ['quiet', 'minus', 'Skipped'] };
export function TestRun({ name, steps = [], maxDuration, elapsed, unattended = false, state = 'running' }) {
  return (
    <section className="kv-card kv-run" aria-label={name}>
      <header className="kv-card__header kv-run__head">
        <div><h3 className="kv-card__title">{name}</h3><p className="kv-card__desc">Elapsed <span className="kv-num">{elapsed}</span> of at most <span className="kv-num">{maxDuration}</span>{unattended ? ' · unattended' : ''}</p></div>
        <span className="kv-alst">{unattended ? <Tag tone="warn" icon="user">Unattended run</Tag> : null}{state === 'running' ? <Button variant="outline" size="sm">Abort and release…</Button> : null}</span>
      </header>
      <ol className="kv-card__content kv-run__steps">{steps.map((s, i) => { const [tone, icon, word] = SSTATE[s.state]; return (
        <li key={i} className={cx(s.state === 'running' && 'kv-run__step--on')}>
          <span className="kv-num kv-run__n">{i + 1}</span>
          <span className="kv-run__kind"><Icon name={STEP[s.kind]} size={14} />{s.kind}</span>
          <span className="kv-run__text">{s.text}{s.result ? <span className="kv-att__place">{s.result}</span> : null}</span>
          <Tag tone={tone} icon={icon} dashed={s.state === 'running'}>{word}</Tag>
        </li>); })}</ol>
    </section>
  );
}
// CSV import or bulk edit: proposed meanings land as proposals to accept or reject, never as edits.
export function ImportPreview({ file, rows = [] }) {
  const [d, setD] = React.useState(() => Object.fromEntries(rows.map((r) => [r.id, r.decision || null])));
  const confirmedOpen = rows.filter((r) => r.meaning && r.confirmed && !d[r.id]);
  return (
    <section className="kv-card" aria-label={`Import preview ${file}`}>
      <header className="kv-card__header kv-run__head"><div><h3 className="kv-card__title">Import preview · <code className="code">{file}</code></h3>
        <p className="kv-card__desc">{rows.length} rows. Names and units go into the draft; proposed meanings wait for you. Meanings a template confirmed can be accepted together; provisional ones one by one.</p></div>
        {confirmedOpen.length ? <Button size="sm" variant="outline" onClick={() => setD({ ...d, ...Object.fromEntries(confirmedOpen.map((r) => [r.id, 'accept'])) })}>Accept all confirmed ({confirmedOpen.length})</Button> : null}</header>
      <table className="kv-table"><thead><tr><th>Row</th><th>Point</th><th>Change</th><th>Proposed meaning</th><th><span className="kv-sr">Decision</span></th></tr></thead>
        <tbody>{rows.map((r) => (
          <tr key={r.id}><td className="kv-num">{r.id}</td><td><code className="code">{r.point}</code></td><td>{r.change}</td>
            <td>{r.meaning ? <span className="kv-alst">{r.confirmed ? <Tag tone="neutral" icon="list-checks">Confirmed by template</Tag> : <Tag tone="info" icon="circle-dashed" dashed>Provisional</Tag>}{r.meaning}</span> : <span className="kv-att__place">none</span>}</td>
            <td>{r.meaning ? (d[r.id] ? <span className={'kv-tone-text--' + (d[r.id] === 'accept' ? 'ok' : 'quiet')}>{d[r.id] === 'accept' ? 'Accepted' : 'Rejected'}</span>
              : <span className="kv-alst"><Button size="sm" variant="outline" onClick={() => setD({ ...d, [r.id]: 'accept' })}>Accept</Button><Button size="sm" variant="ghost" onClick={() => setD({ ...d, [r.id]: 'reject' })}>Reject</Button></span>) : null}</td></tr>))}</tbody></table>
    </section>
  );
}

// ---------- agent activity ----------
// Autonomy levels (AIO-18, AIO-157): set per kind of action, not one level per agent. A level is a ceiling on top of grants, never a grant.
export const AUTONOMY = ['Off', 'Observe', 'Propose', 'Act within bounds', 'Author'];
export function AgentCard({ name, sponsor, issuedBy, role, levels = [], budgets = [], dropped, recordExpires, claims = [], refusals = [], acts = [], creatorDisabled }) {
  return (
    <section className={cx('kv-card', 'kv-agentcard', dropped && 'kv-agentcard--susp')} aria-label={name}>
      <header className="kv-card__header kv-run__head">
        <div><AgentChip name={name} sponsor={sponsor} issuedBy={issuedBy} /><p className="kv-card__desc">{role}{recordExpires ? ` · record expires ${recordExpires}` : ''}</p></div>
        {dropped ? <Button size="sm" variant="outline">Restore levels…</Button> : <Button size="sm" variant="outline">Suspend…</Button>}
      </header>
      <div className="kv-card__content kv-ovr__body">
        {dropped ? <p className="kv-agentcard__why"><Icon name="pause" size={14} />Dropped to Observe for every kind of action: {dropped}. It stays at Observe until a person restores its levels.</p> : null}
        {creatorDisabled ? <p className="kv-agentcard__why"><Icon name="circle-alert" size={14} />The administrator who issued it has been disabled. It keeps running; review who should own it.</p> : null}
        <table className="kv-table kv-agentcard__levels"><caption className="kv-sr">Autonomy by kind of action</caption>
          <thead><tr><th>Kind of action</th><th>Level</th></tr></thead>
          <tbody>{levels.map((l) => <tr key={l.kind}><td>{l.kind}</td><td className={dropped && l.level > 1 ? 'kv-agentcard__was' : undefined}>
            {dropped && l.level > 1 ? <><span className="kv-num">1</span> Observe <span className="kv-att__place">(was {l.level} · {AUTONOMY[l.level]})</span></> : <><span className="kv-num">{l.level}</span> {AUTONOMY[l.level]}</>}</td></tr>)}</tbody></table>
        <div className="kv-agentcard__budgets">{budgets.map((b) => <Bar key={b.label} label={b.label + ' this hour'} value={b.used} max={b.of} text={`${b.used} of ${b.of}`} />)}</div>
        {claims.length ? <div><div className="overline kv-plan__h">Claims it holds</div>{claims.map((c) => <div key={c.point} className="kv-agentcard__row"><span>{c.point} <span className="kv-num">{c.value}</span></span><span className="kv-att__place">lease ends in <span className="kv-num">{c.left}</span></span><Button size="sm" variant="ghost">Undo</Button></div>)}</div> : null}
        {acts.length ? <div><div className="overline kv-plan__h">Recent acts</div>{acts.map((a) => <div key={a.text} className="kv-agentcard__row"><span>{a.text}</span><span className="kv-att__place kv-num">{a.at}</span>{a.undo ? <Button size="sm" variant="ghost">Undo</Button> : <span />}</div>)}</div> : null}
        {refusals.length ? <div><div className="overline kv-plan__h">Refused</div>{refusals.map((r) => <div key={r.text} className="kv-agentcard__row"><span><code className="code">{r.code}</code> {r.text}</span><span className="kv-att__place kv-num">{r.at}</span><span /></div>)}</div> : null}
      </div>
    </section>
  );
}

// ---------- alarm dialogs ----------
export function AlarmActionDialog({ kind = 'acknowledge', subject, count = 1, noteRequired = false, onConfirm }) {
  const title = kind === 'acknowledge' ? (count > 1 ? `Acknowledge ${count} alarms` : `Acknowledge ${subject}`) : kind === 'shelve' ? `Shelve ${subject}` : `Take ${subject} out of service`;
  return (
    <section className="kv-card kv-ovr" role="dialog" aria-label={title}>
      <header className="kv-card__header"><h3 className="kv-card__title">{title}</h3>
        <p className="kv-card__desc">{kind === 'acknowledge' ? (count > 1 ? 'Each alarm gets its own journal entry with your name.' : 'Says a person has seen it. The alarm stays active until its condition clears.')
          : kind === 'shelve' ? 'Hides it from the attention list until the end time. It still records and counts as shelved.'
          : 'Stops it alarming while equipment is out of use. Needs its own right and a review date.'}</p></header>
      <div className="kv-card__content kv-ovr__body">
        {kind === 'shelve' ? <><Select id="sh-r" label="Reason" options={['Known issue, work booked', 'Nuisance, rule under review', 'Equipment being worked on', 'Other']} />
          <Select id="sh-e" label="Ends" options={['8 h · ends 17:50 EST', '24 h', '3 days', '7 days (most allowed)']} hint="Default 8 h, at most 7 days." /></> : null}
        {kind === 'out-of-service' ? <><Select id="os-r" label="Reason" options={['Equipment shut down', 'Being replaced', 'Seasonal', 'Other']} />
          <div><Label htmlFor="os-d">Review date</Label><Input id="os-d" defaultValue="Fri 15 Jan 2027" hint="Required. You'll be reminded on the day." /></div></> : null}
        <div><Label htmlFor="al-n">Note{noteRequired || kind !== 'acknowledge' ? '' : ' (optional)'}</Label><Input id="al-n" placeholder={kind === 'acknowledge' ? 'Called the teacher; tech booked for 11:00' : 'What and why'} hint={noteRequired ? 'This alarm class needs a note.' : null} /></div>
      </div>
      <footer className="kv-card__footer"><Button variant="ghost">Cancel</Button><Button onClick={onConfirm}>{kind === 'acknowledge' ? (count > 1 ? `Acknowledge ${count}` : 'Acknowledge') : kind === 'shelve' ? 'Shelve' : 'Take out of service'}</Button></footer>
    </section>
  );
}

// ---------- comfort calls ----------
export function ComfortCall({ kind, source, callerText, at, snapshot = [], acts = [], followUp }) {
  return (
    <section className="kv-card kv-comfort" aria-label={`Comfort call: ${kind}`}>
      <header className="kv-card__header kv-run__head"><div><h3 className="kv-card__title">{kind}</h3><p className="kv-card__desc">{source} · {at}</p></div>
        {followUp ? <Tag tone={followUp.done ? 'ok' : 'neutral'} icon={followUp.done ? 'circle-check' : 'calendar-clock'}>{followUp.text}</Tag> : null}</header>
      <div className="kv-card__content kv-ovr__body">
        <div className="kv-untrusted"><div className="kv-untrusted__label">Caller's words · untrusted</div><p className="kv-untrusted__text">{callerText}</p></div>
        <div><div className="overline kv-plan__h">The space when the call came in</div><div className="kv-comfort__snap">{snapshot.map((p) => <PointDisplay key={p.name} size="tile" {...p} />)}</div></div>
        {acts.length ? <div><div className="overline kv-plan__h">What was done</div><ul className="kv-list">{acts.map((a) => <li key={a.text}><span className="kv-tone-text--quiet"><Icon name={a.icon || 'hand'} size={16} /></span><span className="kv-list__main"><a className="kv-link" href="#">{a.text}</a><span className="kv-list__sub">{a.by} · {a.at}</span></span></li>)}</ul></div> : null}
      </div>
    </section>
  );
}

// ---------- people ----------
export function PersonRow({ name, role, issuer, outside = false, accessEnds, lastSignIn }) {
  return (
    <div className="kv-person">
      <span className="kv-tone-text--quiet"><Icon name="user" size={16} /></span>
      <span className="kv-person__who"><b>{name}</b><span className="kv-att__place">{role}</span></span>
      <span className="kv-person__issuer">{outside ? <Tag tone="neutral" icon="key-round">Signs in with {issuer}</Tag> : <span className="kv-att__place">Signs in with {issuer}</span>}</span>
      <span className="kv-att__place kv-num">{accessEnds ? `access ends ${accessEnds}` : 'no end date'}</span>
      <span className="kv-att__place">{lastSignIn}</span>
    </div>
  );
}

// ---------- device diagnostics (read only) ----------
export function DeviceCounters({ device, since, counters = [] }) {
  return (
    <section className="kv-card" aria-label={`Diagnostics for ${device}`}>
      <header className="kv-card__header"><h3 className="kv-card__title">Diagnostics · {device}</h3><p className="kv-card__desc">Counters since {since}. Reading these sends nothing to the device.</p></header>
      <table className="kv-table"><thead><tr><th>Counter</th><th className="kv-num-col">Last hour</th><th className="kv-num-col">Since {since}</th><th>Note</th></tr></thead>
        <tbody>{counters.map((c) => <tr key={c.name}><td>{c.name}</td><td className="kv-num kv-num-col">{c.hour}</td><td className="kv-num kv-num-col">{c.total}</td><td className={c.warn ? 'kv-tone-text--warn' : 'kv-att__place'}>{c.note || ''}</td></tr>)}</tbody></table>
    </section>
  );
}

// ---------- manual readings (rounds, v0.10.2) ----------
export function ReadingRound({ title, readings = [] }) {
  return (
    <section className="kv-card kv-round" aria-label={title}>
      <header className="kv-card__header"><h3 className="kv-card__title">{title}</h3><p className="kv-card__desc">Entered by hand. Each reading records who entered it and when. Agents never enter readings.</p></header>
      <ul className="kv-card__content kv-round__list">{readings.map((r) => (
        <li key={r.name} className={cx(r.outOfRange && 'kv-round--oor')}>
          <span className="kv-round__name"><b>{r.name}</b><span className="kv-att__place">{r.place} · expected {r.range}</span></span>
          <Input aria-label={r.name} numeric unit={r.unit} defaultValue={r.value} className="kv-round__input" />
          {r.outOfRange ? <span className="kv-round__confirm"><Icon name="triangle-alert" size={14} />Outside {r.range}. Check and confirm. <Button size="touch" variant="outline">Confirm {r.value} {r.unit}</Button></span>
            : r.done ? <span className="kv-tone-text--ok kv-alst"><Icon name="circle-check" size={14} />Saved {r.done}</span> : null}
        </li>))}</ul>
    </section>
  );
}
