import * as React from 'react';
import { Icon, cx, Button, Badge, Input, Label, Tabs, TabsList, TabsTrigger, TabsContent } from './primitives.jsx';
import { ControlBadge, OutcomeTag, AgentChip } from './status.jsx';
import { PointDisplay } from './point.jsx';
import { Select } from './config.jsx';

// Announces new Critical alarms and write outcomes once, politely. Render one per page.
export function LiveAnnouncer({ message }) {
  return <div className="kv-sr" aria-live="polite" aria-atomic="true">{message || ''}</div>;
}

function Facts({ rows }) {
  return <dl className="kv-facts">{rows.filter(Boolean).map(([k, v]) => <React.Fragment key={k}><dt>{k}</dt><dd>{v}</dd></React.Fragment>)}</dl>;
}

function Timeline({ items = [], now = 0.2 }) {
  // items: { label, kind: 'schedule'|'override'|'demand'|'sequence', from, to } as fractions of the 48 h window (today, tomorrow)
  const kinds = ['schedule', 'override', 'demand', 'sequence'];
  const names = { schedule: 'Schedule', override: 'Overrides', demand: 'Demand', sequence: 'Sequence' };
  return (
    <div className="kv-tl" role="img" aria-label={items.map((i) => i.label).join('; ')}>
      <div className="kv-tl__axis"><span>Today</span><span>Tomorrow</span></div>
      {kinds.map((k) => (
        <div key={k} className="kv-tl__row"><span className="kv-tl__name">{names[k]}</span>
          <span className="kv-tl__lane">
            {items.filter((i) => i.kind === k).map((i) => <span key={i.label} className={'kv-tl__bar kv-tl__bar--' + k} style={{ left: i.from * 100 + '%', width: Math.max(1, (i.to - i.from) * 100) + '%' }} title={i.label} />)}
            <span className="kv-tl__now" style={{ left: now * 100 + '%' }} />
          </span></div>
      ))}
      <ul className="kv-tl__list">{items.map((i) => <li key={i.label}>{i.label}</li>)}</ul>
    </div>
  );
}

// "Why is this value": the claim in control and what it shadows, the logic, the timeline; or the source for a sensor.
// Lineage (v0.8): source on the left, readers on the right, writers above in slot order. Its table twin is this list.
function Lineage({ source = [], readers = [], writers = [] }) {
  const row = (e) => <li key={e.kind + e.name} className={e.broken ? 'kv-tone--danger' : undefined}>
    <span className="kv-att__place">{e.kind}</span> {e.href ? <a className="kv-link" href={e.href}>{e.name}</a> : e.name}{e.detail ? <span className="kv-att__place"> · {e.detail}</span> : null}
    {e.inControl ? <span className="kv-tag"><Icon name="crown" size={12} />in control</span> : null}{e.broken ? <span className="kv-tag"><Icon name="unlink" size={12} />broken link</span> : null}</li>;
  return <>
    <h4 className="overline kv-plan__h">Writers, in slot order</h4>{writers.length ? <ol className="kv-why__list">{writers.map(row)}</ol> : <p className="kv-since__none">none</p>}
    <h4 className="overline kv-plan__h">Comes from</h4><ul className="kv-why__list">{source.map(row)}</ul>
    <h4 className="overline kv-plan__h">Read by</h4>{readers.length ? <ul className="kv-why__list">{readers.map(row)}</ul> : <p className="kv-since__none">none</p>}
    <Button variant="link">Open as a graph</Button>
  </>;
}

export function WhyPanel({ point, claims = [], outside = [], logic = [], timeline, source, trace, lineage }) {
  const control = claims.find((c) => c.inControl);
  const shadowed = claims.filter((c) => !c.inControl);
  return (
    <div className="kv-why">
      <PointDisplay size="tile" {...point} />
      {(
        // A sensor gets a Source tab in place of Control and keeps Logic, Timeline and Lineage (most fault rule inputs are sensors).
        <Tabs defaultValue={source ? 'source' : 'control'} idBase="why">
          <TabsList label="Why is this value">{source ? <TabsTrigger value="source">Source</TabsTrigger> : <TabsTrigger value="control">Control</TabsTrigger>}<TabsTrigger value="logic">Logic</TabsTrigger><TabsTrigger value="timeline">Timeline</TabsTrigger>{lineage ? <TabsTrigger value="lineage">Lineage</TabsTrigger> : null}{trace ? <TabsTrigger value="collection">Collection</TabsTrigger> : null}</TabsList>
          {source ? <TabsContent value="source">
            <Facts rows={[['Device', source.device], ['Object', <code className="code">{source.object}</code>], ['Read', source.poll], ['Last sample', source.last], ['Feeds', source.bindings], ['Alarm rules', source.rules]]} />
          </TabsContent> : null}
          {source ? null : <TabsContent value="control">
            {control ? <div className="kv-why__claim">
              <div className="kv-why__claimhead"><ControlBadge level={control.level} until={control.until} kind={control.kind} priority={control.priority} managed={control.managed} following={control.following} value={control.leftAt} />{control.agent ? <AgentChip {...control.agent} /> : null}</div>
              <Facts rows={[control.kind === 'setpoint' ? ['Kind', 'Standing setpoint · no end date · listed under changed from commissioned'] : null, ['Value', control.value], ['Writer', control.writer], ['Reason', control.reason], ['Since', control.since], control.until ? ['Until', control.until] : null,
                control.agent ? ['Lease', control.agent.lease] : null, control.agent ? ['Proposal', <a className="kv-link" href="#">{control.agent.proposal}</a>] : null,
                ['Audit', <a className="kv-link" href="#">{control.audit}</a>]]} />
            </div> : <p className="kv-since__none">No claim is held: the relinquish default stands, or the value the device was left at.</p>}
            <h4 className="overline kv-plan__h">Shadowed, strongest first</h4>
            {shadowed.length ? <ol className="kv-why__list">{shadowed.map((c) => <li key={c.level + c.value}><ControlBadge level={c.level} /> <span className="kv-num">{c.value}</span> <span className="kv-att__place">{c.writer} · since {c.since}</span></li>)}</ol>
              : <p className="kv-since__none">none</p>}
            <h4 className="overline kv-plan__h">Outside writers</h4>
            {outside.length ? <ul className="kv-why__list">{outside.map((o) => <li key={(o.priority ?? 'virtual') + o.firstSeen}><ControlBadge level="outside" priority={o.priority} /> <span className="kv-num">{o.value}</span> <span className="kv-att__place">first seen {o.firstSeen}</span></li>)}</ul>
              : <p className="kv-since__none">none</p>}
          </TabsContent>}
          <TabsContent value="logic">
            {logic.length ? logic.map((l) => <React.Fragment key={l.deployment}>
              <Facts rows={[['Deployment', l.deployment], ['Revision', l.revision], ['Evidence', l.evidence], ['Last frame', l.frame]]} />
              <table className="kv-table kv-why__io"><thead><tr><th>Input</th><th className="kv-num-col">Value</th><th>Verdict</th></tr></thead>
                <tbody>{l.inputs.map((i) => <tr key={i.name}><td>{i.name}</td><td className="kv-num kv-num-col">{i.value}</td><td>{i.verdict}</td></tr>)}</tbody></table>
              <Button variant="link">Open the live logic view</Button>
            </React.Fragment>) : <p className="kv-since__none">{source ? 'No fault rule reads this point.' : 'No program writes this point.'}</p>}
          </TabsContent>
          <TabsContent value="timeline">{timeline ? <Timeline {...timeline} /> : <p className="kv-since__none">none</p>}</TabsContent>
          {lineage ? <TabsContent value="lineage"><Lineage {...lineage} /></TabsContent> : null}
          {trace ? <TabsContent value="collection"><StaleTrace {...trace} /></TabsContent> : null}
        </Tabs>
      )}
    </div>
  );
}

// The override dialog: value, reason and end time in; the node's plan out; Commit plan sends exactly that plan.
export const OVERRIDE_REASONS = ['Testing', 'Comfort complaint', 'Maintenance', 'Equipment fault', 'Other'];
// Before commit the plan speaks in "would" words: nothing has happened yet.
const WOULD = {
  applied: { icon: 'circle-check', tone: 'ok', text: () => 'Would apply' },
  shadowed: { icon: 'layers', tone: 'warn', text: (p) => `Would be shadowed by ${p.level ? p.level[0].toUpperCase() + p.level.slice(1) : 'a stronger level'}` },
  refused: { icon: 'octagon-alert', tone: 'danger', text: (p) => `Would be refused: ${p.rule || 'rule'}` },
};
export function PlanOutcome({ plan }) {
  const w = WOULD[plan.outcome] || WOULD.applied;
  return <span className={cx('kv-tag', 'kv-tag--dashed', 'kv-tone--' + w.tone)}><Icon name={w.icon} size={12} />{w.text(plan)}</span>;
}
// selection: override several points in one act (one claim per point, one group id). The most per act is a site setting.
export function OverrideDialog({ pointName, point, unit, value, deviceUnit, reason = 'Comfort complaint', ends = ['1 h', '4 h · ends 13:50 EST', '8 h', 'End of occupied period'],
  canUntilReleased = false, plan, planMoved, selection }) {
  const [r, setR] = React.useState(reason);
  const title = selection ? `Override ${selection.count} points` : `Override ${pointName}`;
  return (
    <section className="kv-card kv-ovr" role="dialog" aria-label={title}>
      <header className="kv-card__header"><h3 className="kv-card__title">{title}</h3>
        {selection ? <p className="kv-card__desc">{selection.label} · one act, one group, released together or one by one · at most {selection.max} points per act</p>
          : <p className="kv-card__desc">Now <PointDisplay size="cell" {...point} showControl /></p>}</header>
      <div className="kv-card__content kv-ovr__body">
        {selection ? <ul className="kv-ovr__sel">{selection.points.map((p) => <li key={p.name}><span>{p.name}</span><PointDisplay size="cell" {...p.point} showControl /></li>)}
          {selection.more ? <li className="kv-att__place">and {selection.more} more</li> : null}</ul> : null}
        <div><Label htmlFor="ovr-v">Value</Label><Input id="ovr-v" numeric unit={unit} defaultValue={value} hint={plan ? `Allowed ${plan.limits}` : null} /></div>
        <fieldset className="kv-ovr__reasons"><legend className="kv-label">Reason</legend>
          {OVERRIDE_REASONS.map((x) => <label key={x} className={cx('kv-chip', r === x && 'kv-chip--on')}><input type="radio" name="ovr-r" checked={r === x} onChange={() => setR(x)} />{x}</label>)}
        </fieldset>
        <div><Label htmlFor="ovr-t">Note</Label><Input id="ovr-t" placeholder="Rm 214 too warm, teacher called" /></div>
        <Select id="ovr-e" label="Ends" options={canUntilReleased ? ends.concat(['Until released (review date required)']) : ends} defaultValue={ends[1]} hint="Default 4 h. Until released needs that right and a review date." />
        {planMoved ? <div className="kv-ovr__moved" role="alert"><Icon name="triangle-alert" size={16} /><span>{planMoved}</span></div> : null}
        {plan ? <div className="kv-ovr__plan" aria-label="The node's plan">
          <div className="kv-ovr__planhead"><span className="overline">The node's plan · nothing sent yet</span>{plan.summary ? null : <PlanOutcome plan={plan} />}</div>
          {plan.summary ? <ul className="kv-ovr__sum">{plan.summary.map((x) => <li key={x.outcome}><PlanOutcome plan={x} /><span className="kv-num">{x.count} point{x.count === 1 ? '' : 's'}</span></li>)}</ul> : null}
          <Facts rows={[['Expected', plan.expected], ['Limits', plan.limits], ['Point would read', plan.resulting], deviceUnit ? ['At the device', deviceUnit] : null]} />
        </div> : null}
      </div>
      <footer className="kv-card__footer"><Button variant="ghost">Cancel</Button><Button disabled={!plan || plan.outcome === 'refused'}>Commit plan</Button></footer>
    </section>
  );
}

// The stale-value trace (toolbox note): nine fixed links from the point out to the network. It stops at the first broken link
// and gives one verdict code from a closed list, the evidence, and the next step as a link. The trace itself sends nothing;
// Check now is one fresh read of the point, charged to the person's own account.
export const TRACE_STEPS = ['Point', 'Consumers', 'Value', 'Collection', 'Last exchange', 'Device', 'Path', 'Network', 'Healthy'];
export function StaleTrace({ brokenAt, verdict, evidence, next, checks = {}, checkedAt }) {
  const stop = brokenAt == null ? TRACE_STEPS.length : brokenAt;
  return (
    <div className="kv-trace">
      <div className="kv-trace__head"><span className="kv-att__place">{checkedAt ? `Traced ${checkedAt} · nothing sent` : 'Not traced yet'}</span>
        <Button size="sm" variant="outline" title="One fresh read of this point, on your account"><Icon name="search" size={14} />Check now</Button></div>
      <ol className="kv-trace__steps">{TRACE_STEPS.map((t, i) => {
        const state = i < stop ? 'ok' : i === stop ? 'broken' : 'after';
        return (
          <li key={t} className={cx(state === 'broken' && 'kv-trace--fail', state === 'after' && 'kv-trace--after')}>
            <span className={'kv-tone-text--' + (state === 'ok' ? 'ok' : state === 'broken' ? 'danger' : 'quiet')}><Icon name={state === 'ok' ? 'circle-check' : state === 'broken' ? 'triangle-alert' : 'circle-dashed'} size={14} /></span>
            <span className="kv-run__text"><b>{t}</b>{checks[t] ? <span className="kv-att__place">{checks[t]}</span> : null}</span>
            <span className="kv-att__place">{state === 'ok' ? 'holds' : state === 'broken' ? 'broken here' : 'not traced'}</span>
          </li>);
      })}</ol>
      {verdict ? <div className="kv-trace__verdict" role="status">
        <code className="code">{verdict}</code>
        {evidence ? <p>{evidence}</p> : null}
        {next ? <a className="kv-link" href="#">{next}</a> : null}
      </div> : brokenAt == null && checkedAt ? <p className="kv-trace__ok"><Icon name="circle-check" size={14} />Every link holds. Code <code className="code">healthy</code>.</p> : null}
    </div>
  );
}
