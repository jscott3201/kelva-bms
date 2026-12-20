import * as React from 'react';

export const cx = (...a) => a.filter(Boolean).join(' ');

import { ICON_NODES, ICON_GROUPS } from './icons.js';

// Older short names used inside the components, mapped to the Lucide or Kelva name.
const ALIAS = { alert: 'triangle-alert', minus: 'circle-minus', dashed: 'circle-dashed', chip: 'cpu', stop: 'stop-switch',
  spark: 'sparkles', arrow: 'arrow-right', pause: 'circle-pause', up: 'arrow-up', down: 'arrow-down' };
// Filled shapes: the priority shapes and the in-band dot. Shape carries meaning with the word, never colour alone.
const SHAPES = {
  'shape-square': <rect x="3" y="3" width="18" height="18" rx="1" />,
  'shape-triangle': <path d="M12 2.5 22.5 21h-21Z" />,
  'shape-diamond': <path d="M12 2 22 12 12 22 2 12Z" />,
  'shape-circle': <circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" strokeWidth="3.5" />,
  'shape-dot': <circle cx="12" cy="12" r="5" />,
};

export function Icon({ name, size = 16, title, strokeWidth = 2, ...rest }) {
  const filled = SHAPES[name];
  const nodes = filled ? null : ICON_NODES[ALIAS[name] || name];
  return (
    <svg className="kv-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden={title ? undefined : true} role={title ? 'img' : undefined}
      fill={filled ? 'currentColor' : 'none'} stroke={filled ? 'none' : 'currentColor'} strokeWidth={strokeWidth} strokeLinecap="round" strokeLinejoin="round" {...rest}>
      {title ? <title>{title}</title> : null}
      {filled || (nodes || []).map(([tag, attrs], i) => React.createElement(tag, { key: i, ...attrs }))}
    </svg>
  );
}
Icon.groups = ICON_GROUPS;
Icon.names = Object.keys(ICON_NODES);

export function Button({ variant = 'default', size = 'default', className, type = 'button', ...props }) {
  return <button type={type} className={cx('kv-btn', 'kv-btn--' + variant, size !== 'default' && 'kv-btn--' + size, className)} {...props} />;
}

export function Badge({ variant = 'default', tone, className, ...props }) {
  return <span className={cx('kv-badge', tone ? 'kv-tone--' + tone : 'kv-badge--' + variant, className)} {...props} />;
}

export function Label({ className, ...props }) {
  return <label className={cx('kv-label', className)} {...props} />;
}

export function Input({ unit, numeric, invalid, hint, error, id, className, ...props }) {
  const hintId = (hint || error) && id ? id + '-hint' : undefined;
  return (
    <div className={className}>
      <div className={cx('kv-field', numeric && 'kv-field--num', invalid && 'kv-field--invalid')}>
        <input id={id} aria-invalid={invalid || undefined} aria-describedby={hintId} inputMode={numeric ? 'decimal' : undefined} {...props} />
        {unit ? <span className="kv-field__unit">{unit}</span> : null}
      </div>
      {error ? <div id={hintId} className="kv-hint kv-hint--error"><Icon name="alert" size={14} />{error}</div>
        : hint ? <div id={hintId} className="kv-hint">{hint}</div> : null}
    </div>
  );
}

export const Card = ({ className, ...p }) => <div className={cx('kv-card', className)} {...p} />;
export const CardHeader = ({ className, ...p }) => <div className={cx('kv-card__header', className)} {...p} />;
export const CardTitle = ({ className, ...p }) => <h3 className={cx('kv-card__title', className)} {...p} />;
export const CardDescription = ({ className, ...p }) => <p className={cx('kv-card__desc', className)} {...p} />;
export const CardContent = ({ className, ...p }) => <div className={cx('kv-card__content', className)} {...p} />;
export const CardFooter = ({ className, ...p }) => <div className={cx('kv-card__footer', className)} {...p} />;

const TabsCtx = React.createContext(null);
export function Tabs({ defaultValue, value, onValueChange, children, className, idBase = 'kv-tabs' }) {
  const [inner, setInner] = React.useState(defaultValue);
  const current = value !== undefined ? value : inner;
  const set = (v) => { if (value === undefined) setInner(v); onValueChange && onValueChange(v); };
  return <TabsCtx.Provider value={{ current, set, idBase }}><div className={className}>{children}</div></TabsCtx.Provider>;
}
export function TabsList({ children, label }) {
  const ref = React.useRef(null);
  const onKeyDown = (e) => {
    if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
    const tabs = Array.from(ref.current.querySelectorAll('[role="tab"]'));
    const i = tabs.indexOf(document.activeElement);
    const next = tabs[(i + (e.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length];
    next.focus(); next.click();
  };
  return <div ref={ref} role="tablist" aria-label={label} className="kv-tabs__list" onKeyDown={onKeyDown}>{children}</div>;
}
export function TabsTrigger({ value, children }) {
  const c = React.useContext(TabsCtx);
  const sel = c.current === value;
  return <button type="button" role="tab" id={c.idBase + '-t-' + value} aria-controls={c.idBase + '-p-' + value} aria-selected={sel} tabIndex={sel ? 0 : -1}
    className="kv-tabs__trigger" onClick={() => c.set(value)}>{children}</button>;
}
export function TabsContent({ value, children }) {
  const c = React.useContext(TabsCtx);
  if (c.current !== value) return null;
  return <div role="tabpanel" id={c.idBase + '-p-' + value} aria-labelledby={c.idBase + '-t-' + value} className="kv-tabs__panel" tabIndex={0}>{children}</div>;
}
