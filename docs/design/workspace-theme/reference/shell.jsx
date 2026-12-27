import * as React from 'react';
import { Icon, cx, Button, Badge } from './primitives.jsx';
import { PriorityTag, AlarmStateTag, AgentChip } from './status.jsx';
import { PointDisplay } from './point.jsx';
import { AppHeader } from './ops.jsx';
import { ViewProvider, ViewSwitch, useView, useNarrow } from './view.jsx';

// ---------- Shell: header, band, left rail, main, one side panel ----------
// The pages of each mode, as operator-workspace.md "Where each page lives" sets them. A page itself looks the same to every role.
export const MODES = {
  building: { label: 'Building', landing: ['Now'], groups: [
    { label: 'Look after', pages: ['Now', 'Attention', 'Cases', 'Occupants', 'Overrides', 'Schedules', 'My visit'] },
    { label: 'Look back', pages: ['Trends', 'Site summary', 'Energy', 'Reports'] },
    { label: 'Proposed', pages: ['Proposals', 'Agents'] },
  ] },
  engineering: { label: 'Engineering', landing: ['Open work', 'Drivers'], groups: [
    { label: 'Open work', pages: ['Open work'] },
    { label: 'Checkout', pages: ['Readiness', 'Tests', 'Handover'] },
    { label: 'Model', pages: ['Model'] },
    { label: 'Site node', pages: ['Node', 'Settings', 'Diagnostics', 'Stop switches', 'Security', 'Updates and backups', 'Certificates'] },
    { label: 'People', pages: ['People and roles', 'Sessions and access windows'] },
    { label: 'Changes', pages: ['Drafts', 'Audit'] },
    { label: 'Network', pages: ['Drivers'] },
    { label: 'Logic', pages: ['Sequences', 'Fault rules'] },
  ] },
};
// The first pages of a role, for a person whose only role beside Viewer is the one named and who has made no landing choice; everyone else signs in to Now.
// The form that gives the Analyst role for energy sets the person's own landing choice to Energy; it is not in this table.
export const FIRST_PAGES = {
  Technician: ['My visit', 'Now'], Owner: ['Site summary', 'Now'], Engineer: ['Open work', 'Drivers'], Analyst: ['Open work', 'Cases'],
  'Security administrator': ['Security', 'Sessions and access windows', 'Now'], Auditor: ['Audit', 'Now'],
};
// The tabs of the frame that the pictures show, from before the modes. The built frame has no tabs: the rail lists the pages.
export const SECTIONS = ['Now', 'Attention', 'Cases', 'Overrides', 'Schedules', 'Trends', 'Reports', 'Proposals'];
export const AI_SECTIONS = ['Agents'];

export function PlaceRail({ items = [], current, view = 'places' }) {
  const [v, setV] = React.useState(view);
  return (
    <nav className="kv-rail" aria-label="Places">
      <div className="kv-seg kv-rail__toggle" role="radiogroup" aria-label="Rail view">
        {[['places', 'Places'], ['systems', 'Systems']].map(([k, l]) => <button key={k} type="button" role="radio" aria-checked={v === k} className="kv-seg__item" onClick={() => setV(k)}>{l}</button>)}
      </div>
      <ul className="kv-rail__tree" role="tree">
        {items.map((it) => (
          <li key={it.id} role="treeitem" aria-level={it.depth + 1} aria-expanded={it.open} aria-current={it.id === current ? 'page' : undefined}
            className={cx('kv-rail__item', it.id === current && 'kv-rail__item--on')} style={{ paddingLeft: 8 + it.depth * 14 }}>
            <span className="kv-rail__chev">{it.open !== undefined ? <Icon name={it.open ? 'chevron-down' : 'chevron-right'} size={14} /> : null}</span>
            <Icon name={it.icon} size={16} />
            <span className="kv-rail__label">{it.label}</span>
            {it.attention && !it.open ? <span className="kv-rail__att" aria-label={`${it.attention.count} need a person`}><span className="kv-num">{it.attention.count}</span></span> : null}
          </li>
        ))}
      </ul>
    </nav>
  );
}

export function AppShell({ header, band, rail, scope, section = 'Now', ai = false, children, panel, panelTitle, onClosePanel, prototype, narrow: narrowProp, view = 'simple', workspaceView = 'simple', showViewSwitch = true, sections: sectionsProp }) {
  const autoNarrow = useNarrow();
  const narrow = narrowProp === undefined ? autoNarrow : narrowProp;
  const base = sectionsProp || SECTIONS;
  const sections = ai && !sectionsProp ? base.concat(AI_SECTIONS) : base;
  return (
    <ViewProvider view={view}><div className={cx('kv-shell', narrow && 'kv-shell--narrow')}>
      {prototype ? <div className="kv-proto" role="note"><Badge tone="warn">Early prototype</Badge><span>{prototype}</span></div> : null}
      <AppHeader {...header} showAgents={ai} narrow={narrow} />
      {band}
      <div className={cx('kv-shell__body', panel && 'kv-shell__body--panel', !rail && 'kv-shell__body--norail')}>
        {narrow || !rail ? null : <PlaceRail {...rail} />}
        <main className="kv-shell__main">
          <div className="kv-shell__sections">
            <nav aria-label="Sections" className="kv-shell__tabs" data-narrow={narrow || undefined}>
              {sections.map((s) => <a key={s} href="#" className={cx('kv-shell__tab', s === section && 'kv-shell__tab--on')} aria-current={s === section ? 'page' : undefined}>{s}</a>)}
            </nav>
            {scope ? <span className="kv-shell__scope"><Icon name="map-pin" size={14} />{scope}</span> : null}
            {showViewSwitch && !narrow ? <ViewSwitch value={view} workspaceDefault={workspaceView} page={section} /> : null}
          </div>
          <div className="kv-shell__content">{children}</div>
        </main>
        {panel ? <aside className="kv-shell__panel" aria-label={panelTitle}>
          <header className="kv-shell__panelhead"><h2 className="kv-card__title">{panelTitle}</h2>
            <Button variant="ghost" size="icon" aria-label="Close panel" onClick={onClosePanel}><Icon name="x" size={16} /></Button></header>
          <div className="kv-shell__panelbody">{panel}</div>
        </aside> : null}
      </div>
    </div></ViewProvider>
  );
}

// A group of like equipment in words, never a field of coloured dots.
export function Rollup({ count, kind, parts = [], href = '#' }) {
  const shown = parts.filter((p) => p.n);
  return (
    <a className="kv-rollup" href={href}>
      <span className="kv-rollup__head"><b className="kv-num">{count}</b> {kind}</span>
      <span className="kv-rollup__parts">{shown.length ? shown.map((p, i) => <span key={p.word} className={'kv-rollup__part kv-tone-text--' + (p.tone || 'quiet')}>{p.icon ? <Icon name={p.icon} size={12} /> : null}<b className="kv-num">{p.n}</b> {p.word}{i < shown.length - 1 ? ',' : ''}</span>)
        : <span className="kv-rollup__part kv-tone-text--ok"><Icon name="circle-check" size={12} />all normal</span>}</span>
    </a>
  );
}

// ---------- "Since you were last here": the AI-off twin of the morning brief ----------
// The summary lists only what changed since the bookmark; what still needs a person is the Now page's one "needs you" list.
export const SINCE_SECTIONS = ['Changed in control', 'Equipment and devices', 'Schedules', 'Configuration', 'Agents', 'Shift note'];
export function SinceSummary({ since, sections = {}, ai = false, shiftNote, onMarkSeen }) {
  const detailed = useView() === 'detailed';
  const all = SINCE_SECTIONS.filter((s) => s !== 'Shift note' && (ai || s !== 'Agents'));
  const rowsOf = (n) => sections[n] || [];
  const names = detailed ? all : all.filter((n) => rowsOf(n).length);
  const quiet = detailed ? [] : all.filter((n) => !rowsOf(n).length);
  return (
    <section className="kv-card kv-since" aria-label="Since you were last here">
      <header className="kv-since__head">
        <div><h3 className="kv-card__title">Since you were last here</h3><p className="kv-card__desc">{since}</p></div>
        <div className="kv-trend__actions">
          <select className="kv-since__range" aria-label="Summary range" defaultValue="bookmark">
            <option value="bookmark">Since my last visit</option><option>Last 8 h</option><option>Since yesterday 17:00</option><option>Pick a time…</option>
          </select>
          <Button variant="outline" size="sm" onClick={onMarkSeen}><Icon name="check" size={14} />Mark as seen</Button>
        </div>
      </header>
      {names.map((n) => {
        const rows = rowsOf(n);
        return (
          <div key={n} className="kv-since__sec">
            <h4 className="kv-since__h"><span>{n}</span><span className="kv-num kv-since__count">{rows.length}</span></h4>
            {rows.length ? <ul className="kv-since__rows">{rows.map((r, i) => (
              <li key={i}><span className="kv-since__icon">{r.priority ? <Icon name="bell" size={14} /> : <Icon name={r.icon || 'shape-dot'} size={14} />}</span>
                <span className="kv-since__text"><a className="kv-link" href={r.href || '#'}>{r.subject}</a> {r.text}</span>
                <span className="kv-num kv-since__time">{r.time}</span></li>))}</ul>
              : <p className="kv-since__none">none</p>}
          </div>
        );
      })}
      {quiet.length ? <div className="kv-since__sec kv-since__quiet"><Icon name="circle-check" size={14} />Nothing new in {quiet.join(', ').toLowerCase()}.</div> : null}
      <div className="kv-since__sec">
        <h4 className="kv-since__h"><span>Shift note</span></h4>
        {shiftNote ? <blockquote className="kv-since__note"><p>{shiftNote.text}</p><footer>{shiftNote.by} · {shiftNote.at}</footer></blockquote> : <p className="kv-since__none">none</p>}
      </div>
    </section>
  );
}

// ---------- Generated schematic strip: the look of a stage only; equipment-views.md (AIO-242) holds the contract ----------
export function SchematicStrip({ stages = [], label = 'Airflow' }) {
  return (
    <figure className="kv-strip" aria-label={label}>
      <ol className="kv-strip__row">
        {stages.map((s, i) => (
          <React.Fragment key={s.label}>
            <li className="kv-strip__stage">
              <span className="kv-strip__head"><Icon name={s.icon} size={16} />{s.label}</span>
              {s.points.map((p) => <span key={p.name} className="kv-strip__pt"><span className="kv-strip__name">{p.name}</span><PointDisplay size="cell" {...p} /></span>)}
            </li>
            {i < stages.length - 1 ? <li className="kv-strip__arrow" aria-hidden="true"><Icon name="arrow-right" size={16} /></li> : null}
          </React.Fragment>
        ))}
      </ol>
      <figcaption className="kv-strip__cap">Generated from point roles · {label}</figcaption>
    </figure>
  );
}

// ---------- Alarm detail, shown in the side panel ----------
export function AlarmDetail({ alarm, chart }) {
  const a = alarm;
  return (
    <div className="kv-alarm">
      <div className="kv-alarm__top">
        <PriorityTag priority={a.priority} /><Badge variant="outline">{a.cls}</Badge>
        <AlarmStateTag active={a.active !== false} acked={!!a.acked} presentation={a.presentation || 'normal'} until={a.until} />
      </div>
      <h3 className="kv-alarm__subj">{a.subject}</h3>
      <p className="kv-card__desc">{a.place}</p>
      <dl className="kv-alarm__facts">
        <dt>Condition</dt><dd>{a.condition}</dd>
        <dt>Value</dt><dd><PointDisplay size="cell" {...a.point} /></dd>
        <dt>Limit</dt><dd className="kv-num">{a.limit}</dd>
        <dt>Since</dt><dd className="kv-num">{a.since}</dd>
        <dt>Occurrences</dt><dd>{a.occurrences}</dd>
      </dl>
      <div className="kv-alarm__actions">
        <Button>Acknowledge…</Button><Button variant="outline">Add note</Button><Button variant="outline">Shelve…</Button>
        <Button variant="ghost">Out of service…</Button>
      </div>
      {chart ? <div className="kv-alarm__chart">{chart}</div> : null}
      <h4 className="overline kv-plan__h">Response steps</h4>
      <ol className="kv-alarm__steps">{a.steps.map((s) => <li key={s}>{s}</li>)}</ol>
      <h4 className="overline kv-plan__h">Notes</h4>
      {a.notes.length ? <ul className="kv-alarm__notes">{a.notes.map((n, i) => <li key={i}><div className="kv-alarm__nmeta">{n.agent ? <AgentChip name={n.by} sponsor={n.sponsor} issuedBy={n.issuedBy} /> : n.by}<span className="kv-num">{n.at}</span></div><p>{n.text}</p></li>)}</ul> : <p className="kv-since__none">none</p>}
      {a.deviceText ? <div className="kv-untrusted"><div className="kv-untrusted__label">Device event text · untrusted</div><p className="kv-untrusted__text">{a.deviceText}</p></div> : null}
      <h4 className="overline kv-plan__h">Rule</h4>
      <p className="kv-alarm__rule"><code className="code">{a.rule.text}</code></p>
      <ul className="kv-alarm__hist">{a.rule.history.map((h) => <li key={h}>{h}</li>)}</ul>
      <Button variant="link">Edit rule…</Button>
    </div>
  );
}
