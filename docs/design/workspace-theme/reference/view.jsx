import * as React from 'react';
import { cx } from './primitives.jsx';

// Simple (the default in Building mode) or Detailed (the default in Engineering): a per-person preference, stored on the node.
// Simple shows exceptions only; Detailed shows every fact. Both views hold the same data and the same rights.
const ViewContext = React.createContext('simple');
export function ViewProvider({ view = 'simple', children }) {
  return <ViewContext.Provider value={view}>{children}</ViewContext.Provider>;
}
export const useView = () => React.useContext(ViewContext);
export const isDetailed = (v) => v === 'detailed';

// Levels that mean "automation is running as designed": not shown in Simple view.
export const NORMAL_LEVELS = ['schedule', 'sequence', 'field-schedule', 'default'];

// Breakpoints, in step with the bp-narrow, bp-compact, bp-search and bp-wide tokens. One hook, so a phone gets the narrow forms by itself.
export const BREAKPOINTS = { narrow: 640, compact: 1100, search: 1180, wide: 1280 };
export function useNarrow() {
  const q = `(max-width: ${BREAKPOINTS.narrow - 1}px)`;
  const get = () => typeof window !== 'undefined' && !!window.matchMedia && window.matchMedia(q).matches;
  const [n, setN] = React.useState(get);
  React.useEffect(() => {
    if (!window.matchMedia) return undefined;
    const m = window.matchMedia(q); const on = () => setN(m.matches);
    m.addEventListener ? m.addEventListener('change', on) : m.addListener(on);
    return () => (m.removeEventListener ? m.removeEventListener('change', on) : m.removeListener(on));
  }, [q]);
  return n;
}

// Per-page view with a workspace default. The segmented control changes this page only;
// when it differs from the default, the switch says so and offers to make it the default or go back.
export function ViewSwitch({ value = 'simple', workspaceDefault = 'simple', page, onChange, onMakeDefault, onReset }) {
  const [v, setV] = React.useState(value);
  const [def, setDef] = React.useState(workspaceDefault);
  const word = (k) => (k === 'detailed' ? 'Detailed' : 'Simple');
  const pick = (k) => { setV(k); onChange && onChange(k, 'page'); };
  const own = v !== def;
  return (
    <div className="kv-viewswitch">
      <div className="kv-seg" role="radiogroup" aria-label={page ? `View for ${page}` : 'View'}>
        {['simple', 'detailed'].map((k) => (
          <button key={k} type="button" role="radio" aria-checked={v === k} className="kv-seg__item" onClick={() => pick(k)}>{word(k)}</button>
        ))}
      </div>
      {own ? <span className="kv-viewswitch__own">
        <span>This page only</span>
        <button type="button" className="kv-viewswitch__link" onClick={() => { setDef(v); onMakeDefault && onMakeDefault(v); }}>Use on every page</button>
        <button type="button" className="kv-viewswitch__link" onClick={() => { setV(def); onReset && onReset(); }}>Back to {word(def)}</button>
      </span> : null}
    </div>
  );
}
