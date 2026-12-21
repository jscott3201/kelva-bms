import * as React from 'react';
import { Icon, cx, Button, Badge, Card, CardHeader, CardTitle, CardDescription, CardContent, CardFooter } from './primitives.jsx';
import { PriorityTag, StopSwitch, AgentChip } from './status.jsx';
import { useView } from './view.jsx';
import { PointDisplay } from './point.jsx';

// The operator's working list over alarms and fault cases, in the node's order. The counts strip never scrolls away.
const GROUPS = { 'active-unacked': 'Active, not acknowledged', 'active-acked': 'Active, acknowledged', 'cleared-unacked': 'Cleared, not acknowledged' };
export function AttentionList({ rows = [], counts = { shelved: 0, suppressed: 0, outOfService: 0 }, hidden = 0, onAcknowledge, selected, onSelect, compact = false, groups = true, stacked = false }) {
  const [picked, setPicked] = React.useState([]);
  const [showAcked, setShowAcked] = React.useState(false);
  const detailed = useView() === 'detailed';
  if (!detailed) compact = true;
  const ackedCount = rows.filter((r) => (r.group || (r.acked ? 'active-acked' : 'active-unacked')) === 'active-acked').length;
  const shownRows = detailed || showAcked ? rows : rows.filter((r) => (r.group || (r.acked ? 'active-acked' : 'active-unacked')) !== 'active-acked');
  const countParts = [['Shelved', counts.shelved], ['Suppressed', counts.suppressed], ['Out of service', counts.outOfService]].filter(([, n]) => detailed || n);
  if (stacked) return (
    <div className="kv-att">
      <div className="kv-att__counts" aria-label="Alarms kept out of this list">{countParts.length ? countParts.map(([w, n]) => <span key={w}>{w} <b>{n}</b></span>) : <span>Nothing shelved, suppressed or out of service</span>}</div>
      <ul className="kv-attstack" aria-label="Attention list">
        {rows.map((r) => <li key={r.id}>
          <PriorityTag priority={r.priority} />
          <button type="button" className="kv-att__open kv-attstack__subj" onClick={() => onSelect && onSelect(r.id)}>{r.subject}</button>
          <span className="kv-attstack__meta">{r.condition}{r.kind === 'case' ? ' · case' : ''}</span>
          <span className="kv-attstack__meta">{r.point ? <PointDisplay size="cell" {...r.point} /> : null}<span>since <span className="kv-num">{r.since}</span></span>{r.acked ? <span>Acknowledged</span> : null}</span>
          {!r.acked ? <span className="kv-attstack__act">
            {r.ackState === 'pending' ? <span className="kv-tag kv-tone--info kv-tag--dashed"><Icon name="clock" size={12} />Acknowledging · pending</span>
              : r.ackState === 'unreachable' ? <span className="kv-attstack__err"><Icon name="unplug" size={14} />Not sent: the node cannot be reached. Try again when it is back.</span> : null}
            <Button size="touch" variant="outline" disabled={r.ackState === 'pending'} onClick={() => onAcknowledge && onAcknowledge(r.id)}>Acknowledge</Button>
          </span> : null}
        </li>)}
      </ul>
    </div>
  );
  const toggle = (id) => setPicked(picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id]);
  const cols = (compact ? 6 : 8) - (detailed ? 0 : 1);
  let last = null;
  return (
    <div className="kv-att">
      <div className="kv-att__counts" aria-label="Alarms kept out of this list">
        {countParts.length ? countParts.map(([w, n]) => <span key={w}>{w} <b>{n}</b></span>) : <span>Nothing shelved, suppressed or out of service</span>}
        {hidden ? <span className="kv-att__hidden">Filter hides {hidden}</span> : null}
        {picked.length ? <span className="kv-att__bulk"><b>{picked.length}</b> selected <Button size="sm" variant="outline">Acknowledge {picked.length}…</Button></span> : null}
      </div>
      <table>
        <caption className="kv-sr">Attention list: alarms and fault cases, most urgent first</caption>
        <thead><tr>{detailed ? <th><span className="kv-sr">Select</span></th> : null}<th>Priority</th><th>Subject</th>{compact ? null : <th>Condition</th>}<th>Value</th><th>Since</th><th>State</th>{compact ? null : <th><span className="kv-sr">Actions</span></th>}</tr></thead>
        <tbody>
          {shownRows.map((r) => {
            const g = r.group || (r.acked ? 'active-acked' : 'active-unacked');
            const head = groups && g !== last ? <tr key={'g-' + g} className="kv-att__group"><th colSpan={cols} scope="colgroup">{GROUPS[g]}</th></tr> : null;
            last = g;
            return (
              <React.Fragment key={r.id}>
                {head}
                <tr className={r.id === selected ? 'kv-att__row--sel' : undefined} aria-selected={r.id === selected || undefined}>
                  {detailed ? <td className="kv-att__pick">{r.acked ? null : <input type="checkbox" aria-label={`Select ${r.subject}`} checked={picked.includes(r.id)} onChange={() => toggle(r.id)} />}</td> : null}
                  <td><PriorityTag priority={r.priority} /></td>
                  <th scope="row" className="kv-att__subjcell">
                    <button type="button" className="kv-att__open" onClick={() => onSelect && onSelect(r.id)} aria-expanded={r.id === selected}>{r.subject}</button>
                    {detailed ? <span className="kv-att__place">{r.place}</span> : null}
                    {compact ? <span className="kv-att__cond">{r.condition}{r.kind === 'case' ? ' · case' : ''}</span> : null}
                    {r.rollup && detailed ? <span className="kv-att__roll">Rolls up {r.rollup} point alarms</span> : null}
                  </th>
                  {compact ? null : <td>{r.condition}{r.kind === 'case' ? <> <Badge variant="outline">Case</Badge></> : null}</td>}
                  <td>{r.point ? <PointDisplay size="cell" {...r.point} /> : '—'}{r.limit ? <span className="kv-att__place">limit {r.limit}</span> : null}</td>
                  <td className="kv-num">{r.since}</td>
                  <td>{r.acked ? <span className="kv-att__place">Acknowledged{r.ackBy ? ' by ' + r.ackBy : ''}</span> : detailed ? <b style={{ whiteSpace: 'nowrap' }}>Not acknowledged</b>
                    : <Button size="sm" variant="outline" onClick={() => onAcknowledge && onAcknowledge(r.id)}>Acknowledge</Button>}</td>
                  {compact ? null : <td>{!r.acked ? <Button size="sm" variant="outline" onClick={() => onAcknowledge && onAcknowledge(r.id)}>Acknowledge</Button> : null}</td>}
                </tr>
              </React.Fragment>
            );
          })}
          {!detailed && ackedCount ? <tr className="kv-att__fold"><td colSpan={cols}>
            <button type="button" className="kv-att__foldbtn" aria-expanded={showAcked} onClick={() => setShowAcked(!showAcked)}>
              <Icon name={showAcked ? 'chevron-down' : 'chevron-right'} size={14} />{showAcked ? 'Hide' : 'Show'} {ackedCount} acknowledged, still active</button></td></tr> : null}
        </tbody>
      </table>
    </div>
  );
}

// Output written by the assistant: always labelled, cites records, states confidence, links the manual tool.
export function AssistantNote({ children, confidence = 'medium', citations = [], manual }) {
  return (
    <aside className="kv-ai" aria-label="Assistant note">
      <div className="kv-ai__head"><Icon name="spark" size={14} />Assistant<span className="kv-ai__conf">Confidence: {confidence}</span></div>
      <div>{children}</div>
      {citations.length ? <ul className="kv-ai__cites" aria-label="Records cited">{citations.map((c) => <li key={c.label}><a href={c.href || '#'}>{c.label}</a></li>)}</ul> : null}
      {manual ? <div className="kv-ai__foot">Check it yourself: <a href={manual.href || '#'}>{manual.label}</a></div> : null}
    </aside>
  );
}

const PSTATE = { waiting: 'Waiting for approval', approved: 'Approved', rejected: 'Rejected', expired: 'Expired', 'plan-moved': 'Plan moved: rebuild before approving' };
// A proposal from an agent or a person, shown as the node's diff. People approve; agents never do.
export function ProposalDiff({ title, proposer, proposerKind = 'agent', sponsor, issuedBy, role, target, current, proposed, unit, bound, expires, outcome, note, canApprove = true, state = 'waiting', expiresIn, rejectReason, decidedBy }) {
  return (
    <Card className="kv-diff">
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        <CardDescription>
          Proposed by {proposerKind === 'agent' ? <AgentChip name={proposer} sponsor={sponsor} issuedBy={issuedBy} /> : <span className="kv-diff__person">{proposer}{role ? <span className="kv-ctl__until"> · {role}</span> : null}</span>}
          <span className="kv-diff__state">{PSTATE[state]}{state === 'waiting' && expiresIn ? <> · expires in <span className="kv-num">{expiresIn}</span></> : null}{decidedBy && (state === 'approved' || state === 'rejected') ? ` by ${decidedBy}` : ''}</span>
        </CardDescription>
      </CardHeader>
      <CardContent>
        <dl>
          <dt>Target</dt><dd>{target}</dd>
          <dt>Change</dt><dd><span className="kv-diff__old">{current} {unit}</span><span className="kv-diff__arrow" aria-label="to">→</span><span className="kv-diff__new">{proposed} {unit}</span></dd>
          <dt>Allowed range</dt><dd className="kv-num">{bound}</dd>
          <dt>Expires</dt><dd>{expires}</dd>
          <dt>Predicted outcome</dt><dd>{outcome}</dd>
        </dl>
        {note ? <div className="kv-untrusted"><div className="kv-untrusted__label">Proposer’s note · untrusted text</div><p className="kv-untrusted__text">{note}</p></div> : null}
      </CardContent>
      {state === 'rejected' && rejectReason ? <div className="kv-diff__reason"><Icon name="x" size={14} />Rejected: {rejectReason}</div> : null}
      {state === 'waiting' || state === 'plan-moved' ? <CardFooter>
        <Button variant="ghost">Reject…</Button>
        <Button variant="outline">Edit as my plan</Button>
        {canApprove && state === 'waiting' ? <Button>Approve</Button> : null}
      </CardFooter> : null}
    </Card>
  );
}

// The shell header: site and node state, search, attention counter, both stop switches, site time, person.
export function AppHeader({ site, nodeState = 'Node ok', nodeReachable = true, lastHeard, counts = {}, time, zone, person, role, agentsTripped, automationTripped, showAgents = true, narrow = false, canStopAgents = true, canStopAutomation = true, attention = true, live = true, asOf }) {
  const total = (counts.critical || 0) + (counts.high || 0) + (counts.medium || 0) + (counts.low || 0);
  const top = counts.critical ? 'critical' : counts.high ? 'high' : counts.medium ? 'medium' : 'low';
  const view = useView();
  const stamp = !live || !nodeReachable ? <span className="kv-hdr__asof">as of {asOf || lastHeard}</span> : null;
  const node = !nodeReachable ? <span className="kv-hdr__node kv-hdr__node--down"><Icon name="unplug" size={12} />Node unreachable{lastHeard ? ` · last heard ${lastHeard}` : ''}</span> : !live
    ? <span className="kv-hdr__node kv-hdr__node--stale"><Icon name="circle-pause" size={12} />Not live{asOf ? ` since ${asOf}` : ''}</span>
    : nodeReachable
    ? <span className="kv-hdr__node"><Icon name="circle-check" size={12} />{nodeState}</span>
    : <span className="kv-hdr__node kv-hdr__node--down"><Icon name="unplug" size={12} />Node unreachable{lastHeard ? ` · last heard ${lastHeard}` : ''}</span>;
  if (narrow) return (
    <header className="kv-hdr kv-hdr--narrow">
      <button type="button" className="kv-hdr__menu" aria-label="Menu: places, search, time, account"><Icon name="menu" size={20} /></button>
      <div className="kv-hdr__site"><b>{site}</b>{node}</div>
      <span className="kv-hdr__spacer" />
      <button type="button" className="kv-hdr__att" aria-label={`Attention: ${total} need a person${counts.critical ? `, ${counts.critical} critical` : ''}`}><Icon name="bell" size={16} /><span className="kv-num kv-hdr__total">{total}</span>
        {counts.critical ? <><PriorityTag priority="critical" compact /><span className="kv-num">{counts.critical}</span></> : null}{stamp}</button>
      <div className="kv-hdr__stops">
        {canStopAgents && showAgents ? <StopSwitch kind="agents" tripped={agentsTripped} touch /> : null}
        {canStopAutomation ? <StopSwitch kind="automation" tripped={automationTripped} touch /> : null}
      </div>
    </header>
  );
  return (
    <header className="kv-hdr">
      <span className="kv-hdr__brand">KELVA</span>
      <div className="kv-hdr__site"><b>{site}</b>{node}</div>
      <div className="kv-hdr__search">
        <div className="kv-field"><span className="kv-field__unit" style={{ borderLeft: 0, borderRight: '1px solid var(--border)' }}><Icon name="search" size={14} /></span>
          <input aria-label="Search places, equipment, points" placeholder="Search AHU-3, supply air temp, pt_…" /></div>
      </div>
      {!attention ? null : view === 'detailed' ? <button type="button" className="kv-hdr__att" aria-label={`Attention: ${counts.critical || 0} critical, ${counts.high || 0} high, ${counts.medium || 0} medium`}>
        <PriorityTag priority="critical" /><span className="kv-num">{counts.critical || 0}</span>
        <PriorityTag priority="high" /><span className="kv-num">{counts.high || 0}</span>
        <PriorityTag priority="medium" /><span className="kv-num">{counts.medium || 0}</span>{stamp}
      </button>
      : <button type="button" className="kv-hdr__att" aria-label={`Attention: ${total} need a person${counts.critical ? `, ${counts.critical} critical` : ''}`}>
        <span>Attention</span><span className="kv-num kv-hdr__total">{total}</span>
        {counts.critical ? <><PriorityTag priority="critical" /><span className="kv-num">{counts.critical}</span></> : null}{stamp}
      </button>}
      <span className="kv-hdr__spacer" />
      {canStopAgents && showAgents ? <StopSwitch kind="agents" tripped={agentsTripped} /> : null}
      {canStopAutomation ? <StopSwitch kind="automation" tripped={automationTripped} /> : null}
      <span className="kv-hdr__time" title="Site time">{time} {zone}</span>
      <div className="kv-hdr__user">{person}<span>{role}</span></div>
    </header>
  );
}

const STAGES = ['Connect', 'Model', 'Prepare', 'Check out', 'Programs', 'Test', 'Hand over'];
const STATE = {
  done: { tone: 'ok', icon: 'check', word: 'Done' },
  active: { tone: 'info', icon: 'clock', word: 'In progress' },
  blocked: { tone: 'danger', icon: 'alert', word: 'Blocked' },
  waived: { tone: 'warn', icon: 'minus', word: 'Waived' },
  todo: { tone: null, icon: null, word: 'Not started', mark: '—' },
};
export function StageCell({ state = 'todo', detail }) {
  const s = STATE[state];
  return (
    <span className={cx('kv-stage', s.tone ? 'kv-tone--' + s.tone : 'kv-stage--todo')}>
      {s.icon ? <Icon name={s.icon} size={12} /> : null}<span aria-hidden={s.mark && !detail ? true : undefined}>{detail || s.mark || s.word}</span>
      {detail || s.mark ? <span className="kv-sr"> {s.word}</span> : null}
    </span>
  );
}
// Commissioning readiness: one row per equipment, one computed cell per stage.
export function ReadinessBoard({ rows = [], narrow = false }) {
  if (narrow) return (
    <ul className="kv-board kv-board--narrow" aria-label="Readiness">
      {rows.map((r) => {
        const done = r.cells.filter((c) => c.state === 'done' || c.state === 'waived').length;
        const i = r.cells.findIndex((c) => c.state === 'blocked' || c.state === 'active' || c.state === 'todo');
        return <li key={r.name}><b>{r.name}</b><span className="kv-att__place kv-num">{done} of {STAGES.length} stages</span>
          {i >= 0 ? <span>{STAGES[i]} <StageCell {...r.cells[i]} /></span> : <StageCell state="done" detail="Handed over" />}</li>;
      })}
    </ul>
  );
  return (
    <div className="kv-board">
      <table>
        <caption className="kv-sr">Readiness by equipment and stage</caption>
        <thead><tr><th>Equipment</th>{STAGES.map((s) => <th key={s} scope="col">{s}</th>)}</tr></thead>
        <tbody>{rows.map((r) => <tr key={r.name}><th scope="row">{r.name}</th>{r.cells.map((c, i) => <td key={i}><StageCell {...c} /></td>)}</tr>)}</tbody>
      </table>
    </div>
  );
}
