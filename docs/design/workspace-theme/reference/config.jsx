import * as React from 'react';
import { Icon, cx, Button, Badge, Input } from './primitives.jsx';

// ---------- form controls ----------
export function Select({ id, label, options = [], value, defaultValue, onChange, hint, disabled, className }) {
  return (
    <div className={className}>
      {label ? <label className="kv-label" htmlFor={id}>{label}</label> : null}
      <div className={cx('kv-selectbox', disabled && 'kv-selectbox--disabled')}>
        <select id={id} value={value} defaultValue={defaultValue} onChange={onChange} disabled={disabled}>
          {options.map((o) => typeof o === 'string' ? <option key={o}>{o}</option> : <option key={o.value} value={o.value}>{o.label}</option>)}
        </select>
        <Icon name="chevron-down" size={14} />
      </div>
      {hint ? <div className="kv-hint">{hint}</div> : null}
    </div>
  );
}

export function Switch({ id, checked: c, defaultChecked = false, onCheckedChange, disabled, label }) {
  const [inner, setInner] = React.useState(defaultChecked);
  const on = c !== undefined ? c : inner;
  return (
    <button id={id} type="button" role="switch" aria-checked={on} aria-label={label} disabled={disabled}
      className={cx('kv-switch', on && 'kv-switch--on')} onClick={() => { if (c === undefined) setInner(!on); onCheckedChange && onCheckedChange(!on); }}>
      <span className="kv-switch__thumb" />
    </button>
  );
}

export function Checkbox({ id, label, description, defaultChecked, checked, onChange, disabled }) {
  return (
    <label className={cx('kv-check', disabled && 'kv-check--disabled')} htmlFor={id}>
      <input id={id} type="checkbox" defaultChecked={defaultChecked} checked={checked} onChange={onChange} disabled={disabled} />
      <span><span className="kv-check__label">{label}</span>{description ? <span className="kv-check__desc">{description}</span> : null}</span>
    </label>
  );
}

// A settings row: what it is and why on the left, the control on the right.
export function FieldRow({ label, htmlFor, description, children, locked }) {
  return (
    <div className="kv-frow">
      <div className="kv-frow__text">
        <label className="kv-frow__label" htmlFor={htmlFor}>{label}</label>
        {description ? <p className="kv-frow__desc">{description}</p> : null}
        {locked ? <p className="kv-frow__locked"><Icon name="lock" size={12} />{locked}</p> : null}
      </div>
      <div className="kv-frow__control">{children}</div>
    </div>
  );
}

// ---------- menus ----------
export function DropdownMenu({ label = 'More actions', icon = 'ellipsis', items = [], open: openProp = false, align = 'start' }) {
  const [open, setOpen] = React.useState(openProp);
  const menu = React.useRef(null);
  React.useEffect(() => {
    if (!open) return undefined;
    const off = (e) => { if (menu.current && !menu.current.parentNode.contains(e.target)) setOpen(false); };
    document.addEventListener('pointerdown', off);
    return () => document.removeEventListener('pointerdown', off);
  }, [open]);
  const onKey = (e) => {
    const els = Array.from(menu.current.querySelectorAll('[role="menuitem"]:not([aria-disabled="true"])'));
    const i = els.indexOf(document.activeElement);
    if (e.key === 'ArrowDown') { e.preventDefault(); els[(i + 1) % els.length].focus(); }
    if (e.key === 'ArrowUp') { e.preventDefault(); els[(i - 1 + els.length) % els.length].focus(); }
    if (e.key === 'Escape') setOpen(false);
  };
  return (
    <div className="kv-pop-wrap">
      <Button variant="outline" size={icon && !label ? 'icon' : 'default'} aria-haspopup="menu" aria-expanded={open} aria-label={label} onClick={() => setOpen(!open)}>
        {icon ? <Icon name={icon} size={16} /> : null}{label && icon !== 'ellipsis' ? label : null}
      </Button>
      {open ? <div ref={menu} className={cx('kv-pop', 'kv-menu', align === 'end' && 'kv-pop--end')} role="menu" aria-label={label} onKeyDown={onKey}>
        {items.map((it, i) => it.separator ? <div key={i} className="kv-menu__sep" role="separator" />
          : it.heading ? <div key={i} className="kv-menu__head">{it.heading}</div>
          : <button key={i} type="button" role="menuitem" aria-disabled={it.disabled || undefined} className={cx('kv-pop__item', it.destructive && 'kv-menu__item--destructive')}
              onClick={() => { if (!it.disabled) { it.onSelect && it.onSelect(); setOpen(false); } }}>
              <span className="kv-pop__check">{it.icon ? <Icon name={it.icon} size={16} /> : null}</span>
              <span className="kv-menu__text">{it.label}{it.disabled && it.reason ? <span className="kv-menu__reason">{it.reason}</span> : null}</span>
              {it.shortcut ? <kbd className="kv-kbd">{it.shortcut}</kbd> : null}
            </button>)}
      </div> : null}
    </div>
  );
}

export function CommandMenu({ groups = [], placeholder = 'Search places, points, actions…', defaultQuery = '' }) {
  const [q, setQ] = React.useState(defaultQuery);
  const [active, setActive] = React.useState(0);
  const flat = [];
  const shown = groups.map((g) => ({ ...g, items: g.items.filter((it) => !q || (it.label + ' ' + (it.hint || '')).toLowerCase().includes(q.toLowerCase())) }))
    .filter((g) => g.items.length);
  shown.forEach((g) => g.items.forEach((it) => flat.push(it)));
  const onKey = (e) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setActive((active + 1) % Math.max(1, flat.length)); }
    if (e.key === 'ArrowUp') { e.preventDefault(); setActive((active - 1 + flat.length) % Math.max(1, flat.length)); }
  };
  let n = -1;
  return (
    <div className="kv-cmd" role="dialog" aria-label="Command menu">
      <div className="kv-cmd__input"><Icon name="search" size={16} />
        <input autoFocus value={q} onChange={(e) => { setQ(e.target.value); setActive(0); }} onKeyDown={onKey} placeholder={placeholder}
          role="combobox" aria-expanded="true" aria-controls="kv-cmd-list" aria-activedescendant={flat.length ? 'kv-cmd-' + active : undefined} />
        <kbd className="kv-kbd">Esc</kbd></div>
      <div className="kv-cmd__list" id="kv-cmd-list" role="listbox">
        {shown.length ? shown.map((g) => (
          <div key={g.heading} role="group" aria-label={g.heading}>
            <div className="kv-menu__head">{g.heading}</div>
            {g.items.map((it) => { n += 1; const me = n; return (
              <div key={it.label} id={'kv-cmd-' + me} role="option" aria-selected={me === active} className={cx('kv-pop__item', me === active && 'kv-pop__item--active')} onPointerEnter={() => setActive(me)}>
                <span className="kv-pop__check">{it.icon ? <Icon name={it.icon} size={16} /> : null}</span>
                <span className="kv-menu__text">{it.label}{it.hint ? <span className="kv-menu__reason">{it.hint}</span> : null}</span>
                {it.shortcut ? <kbd className="kv-kbd">{it.shortcut}</kbd> : null}
              </div>); })}
          </div>)) : <div className="kv-cmd__empty">No matches for “{q}”. Try a point id, a class such as VAV, or the filter language.</div>}
      </div>
      <div className="kv-cmd__foot"><span><kbd className="kv-kbd">↑</kbd><kbd className="kv-kbd">↓</kbd> move</span><span><kbd className="kv-kbd">Enter</kbd> open</span><span><kbd className="kv-kbd">⌘K</kbd> anywhere</span></div>
    </div>
  );
}

// ---------- the change pipeline: draft → plan → publish ----------
const DRAFT = {
  editing: { icon: 'pencil', tone: 'info' },
  validating: { icon: 'clock', tone: 'info' },
  refused: { icon: 'triangle-alert', tone: 'danger' },
  published: { icon: 'circle-check', tone: 'ok' },
  applying: { icon: 'clock', tone: 'info' },
  confirm: { icon: 'timer', tone: 'warn' },
  reverted: { icon: 'rotate-ccw', tone: 'warn' },
};
const revertReasons = {
  not_confirmed: 'not confirmed in time',
  restarted: 'the node started again before it was confirmed',
  asked: 'undone by a person',
};

export function DraftBar({ state = 'editing', changes = 0, area, findings = 0, revision, by, at, confirmBy, revertedAt, revertReason = 'not_confirmed', onReview, onDiscard, onConfirm }) {
  const d = DRAFT[state];
  const text = state === 'editing' ? `Draft · ${changes} change${changes === 1 ? '' : 's'}${area ? ' in ' + area : ''}`
    : state === 'validating' ? `Building the plan for ${changes} change${changes === 1 ? '' : 's'}…`
    : state === 'refused' ? `Plan refused · ${findings} finding${findings === 1 ? '' : 's'} to fix`
    : state === 'applying' ? `Applying ${revision}…`
    : state === 'confirm' ? `${revision} is running. Confirm by ${confirmBy} or it reverts.`
    : state === 'reverted' ? `${revision} reverted at ${revertedAt}: ${revertReasons[revertReason]}. The setting from before is in force.`
    : `Published as ${revision} by ${by} at ${at}`;
  return (
    <div className={cx('kv-draft', 'kv-draft--' + state)} role="status">
      <span className={cx('kv-draft__state', 'kv-tone-text--' + d.tone)}><Icon name={d.icon} size={16} /></span>
      <span className="kv-draft__text">{text}</span>
      <span className="kv-hdr__spacer" />
      {state === 'editing' ? <><Button variant="ghost" onClick={onDiscard}>Discard…</Button><Button onClick={onReview}>Review plan</Button></> : null}
      {state === 'refused' ? <Button variant="outline">Show findings</Button> : null}
      {state === 'published' ? <Button variant="outline"><Icon name="rotate-ccw" size={14} />Roll back…</Button> : null}
      {state === 'confirm' ? <><Button variant="ghost">Revert now</Button><Button onClick={onConfirm}>Confirm {revision}</Button></> : null}
      {state === 'reverted' ? <Button variant="outline">Open the draft again</Button> : null}
    </div>
  );
}

// Live edit: for areas where each save takes effect at once (people, schedules' exceptions, display names).
// Every save asks for a reason, writes a journal entry and bumps the record's revision.
export function LiveEditBar({ state = 'dirty', record, revision, by, at, reason = '', onSave }) {
  return (
    <div className={cx('kv-draft', 'kv-draft--live')} role="status">
      <span className="kv-draft__state kv-tone-text--info"><Icon name={state === 'saved' ? 'circle-check' : 'pencil'} size={16} /></span>
      {state === 'saved'
        ? <span className="kv-draft__text">Saved {record} as revision {revision} · {by} · {at} · <a className="kv-link" href="#">journal entry</a></span>
        : <><span className="kv-draft__text">Live edit · saves take effect at once</span>
          <Input id="le-reason" aria-label="Reason for this change" placeholder="Reason (required)" defaultValue={reason} className="kv-draft__reason" />
          <span className="kv-hdr__spacer" /><Button variant="ghost">Undo changes</Button><Button onClick={onSave}>Save with reason</Button></>}
    </div>
  );
}

// The node sorts every change into one of seven classes. Who may publish is decided by the node from the Publish right
// and grants, and comes back with the plan; the browser never maps a class to a role.
export const CHANGE_CLASSES = [
  { key: 'label', name: 'Label', note: 'Names, descriptions, tags' },
  { key: 'additive', name: 'Additive', note: 'New points or devices nobody reads yet' },
  { key: 'read', name: 'Read behaviour', note: 'Poll rates, COV, units' },
  { key: 'binding', name: 'Binding basis', note: 'What a point is bound to' },
  { key: 'control', name: 'Control', note: 'Sequences, limits, defaults that write' },
  { key: 'authority', name: 'Authority', note: 'Roles, grants, agent leases' },
  { key: 'reachability', name: 'Reachability', note: 'Settings of a sign-in provider, certificate, listener TLS · confirm or revert' },
];

export function PlanReview({ draft, revision, classes = [], effects = [], findings = [], sequences = [], publish }) {
  const [choice, setChoice] = React.useState(() => Object.fromEntries(sequences.map((s) => [s.name, s.default || 'hold'])));
  const blocked = findings.length > 0;
  return (
    <section className="kv-card kv-plan" aria-label="Plan">
      <header className="kv-card__header"><h3 className="kv-card__title">Plan for {draft} → {revision}</h3>
        <p className="kv-card__desc">Built by the node from the draft. Nothing runs differently until you publish.</p></header>
      <div className="kv-card__content">
        <table className="kv-table kv-plan__ctable"><caption className="kv-sr">Changes by class</caption>
          <thead><tr><th>Class</th><th className="kv-num-col">Changes</th><th>What it covers</th><th>Who may publish, per the node</th></tr></thead>
          <tbody>{CHANGE_CLASSES.map((k) => { const c = classes.find((x) => x.key === k.key || x.name === k.name); const n = c ? c.count : 0;
            return <tr key={k.key} className={n ? undefined : 'kv-plan__zero'}><th scope="row">{k.name}</th><td className="kv-num kv-num-col">{n || '—'}</td><td>{c && c.note ? c.note : k.note}</td><td>{n && c.publishers ? c.publishers : ''}</td></tr>; })}</tbody>
        </table>
        {publish ? <p className="kv-plan__who"><Icon name={publish.you ? 'shield-check' : 'shield'} size={14} /><span>{publish.text}</span></p> : null}
        <h4 className="overline kv-plan__h">Effects</h4>
        <ul className="kv-plan__list">{effects.map((e) => <li key={e.text}><span className={'kv-tone-text--' + e.tone}><Icon name={e.tone === 'warn' ? 'triangle-alert' : e.tone === 'danger' ? 'octagon-alert' : 'info'} size={14} /></span><span>{e.text}</span></li>)}</ul>
        {sequences.length ? <>
          <h4 className="overline kv-plan__h">Active sequences that read changed points</h4>
          {sequences.map((s) => <fieldset key={s.name} className="kv-plan__seq"><legend>{s.name}</legend>
            {['hold', 'run'].map((v) => <label key={v} className="kv-radio"><input type="radio" name={s.name} checked={choice[s.name] === v} onChange={() => setChoice({ ...choice, [s.name]: v })} />
              {v === 'hold' ? 'Hold at its last outputs until reviewed' : 'Keep running on the new revision'}</label>)}
          </fieldset>)}</> : null}
        <h4 className="overline kv-plan__h">Findings</h4>
        {findings.length ? <ul className="kv-plan__list">{findings.map((f) => <li key={f.code}><span className="kv-tone-text--danger"><Icon name="octagon-alert" size={14} /></span><span><code className="code">{f.code}</code> {f.text}</span></li>)}</ul>
          : <p className="kv-plan__none"><span className="kv-tone-text--ok"><Icon name="circle-check" size={14} /></span>None. The validator passed every change.</p>}
      </div>
      <footer className="kv-card__footer"><Button variant="ghost">Back to draft</Button><Button disabled={blocked || (publish && !publish.you)}>Publish {revision}</Button></footer>
    </section>
  );
}

// Unified line diff of a configuration file. Marks are glyphs and words as well as colour.
export function ConfigDiff({ file, from, to, lines = [], canRollBack }) {
  const added = lines.filter((l) => l.op === '+').length, removed = lines.filter((l) => l.op === '-').length;
  let a = lines.length ? lines[0].a : 1, b = lines.length ? lines[0].b : 1;
  return (
    <section className="kv-diffv" aria-label={`Changes to ${file}`}>
      <header className="kv-diffv__head"><Icon name="git-compare" size={16} /><code className="code">{file}</code>
        <span className="kv-diffv__revs">{from} → {to}</span><span className="kv-hdr__spacer" />
        <span className="kv-tone-text--ok">+{added} added</span><span className="kv-tone-text--danger">−{removed} removed</span>
        {canRollBack ? <Button variant="outline" size="sm"><Icon name="rotate-ccw" size={14} />Roll back to {from}…</Button> : null}</header>
      <div className="kv-diffv__body" tabIndex={0}><table><tbody>{lines.map((l, i) => {
        const la = l.op === '+' ? '' : a++, lb = l.op === '-' ? '' : b++;
        return <tr key={i} className={l.op === '+' ? 'kv-diffv__add' : l.op === '-' ? 'kv-diffv__del' : undefined}>
          <td className="kv-diffv__n">{la}</td><td className="kv-diffv__n">{lb}</td>
          <td className="kv-diffv__op" aria-label={l.op === '+' ? 'added' : l.op === '-' ? 'removed' : 'unchanged'}>{l.op === ' ' ? '' : l.op === '-' ? '−' : '+'}</td>
          <td className="kv-diffv__code">{l.text}</td></tr>; })}</tbody></table></div>
    </section>
  );
}

// ---------- settings page layout ----------
export function SettingsLayout({ nav = [], current, title, description, children, draft, pattern }) {
  return (
    <div className="kv-settings">
      <nav className="kv-settings__nav" aria-label="Settings">
        {nav.map((g) => <div key={g.heading} className="kv-settings__group"><div className="kv-menu__head">{g.heading}</div>
          {g.items.map((it) => <a key={it.label} href="#" className={cx('kv-settings__link', it.label === current && 'kv-settings__link--on')} aria-current={it.label === current ? 'page' : undefined}>
            <Icon name={it.icon} size={16} />{it.label}{it.badge ? <Badge variant="secondary" className="kv-settings__badge">{it.badge}</Badge> : null}</a>)}</div>)}
      </nav>
      <div className="kv-settings__main">
        <header className="kv-settings__head"><h2 className="section-title kv-settings__title">{title}</h2>
          {pattern ? <span className={cx('kv-tag', pattern === 'live' ? 'kv-tone--neutral' : 'kv-tone--quiet')}><Icon name={pattern === 'live' ? 'zap' : 'git-branch'} size={12} />{pattern === 'live' ? 'Live edit: each save takes effect' : 'Draft, plan, publish'}</span> : null}
          {description ? <p className="kv-card__desc">{description}</p> : null}</header>
        <div className="kv-settings__body">{children}</div>
        {draft ? <div className="kv-settings__draft">{draft}</div> : null}
      </div>
    </div>
  );
}
export function SettingsSection({ title, description, children }) {
  return <section className="kv-sset"><h3 className="kv-card__title">{title}</h3>{description ? <p className="kv-card__desc">{description}</p> : null}<div className="kv-sset__rows">{children}</div></section>;
}
