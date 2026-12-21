import * as React from 'react';
import { Icon, cx } from './primitives.jsx';

// The shared graph canvas (graph-views.md): one component, four modes, read-only except a program in edit mode.
// Geometry shared with the React Flow custom node so handles line up with edges.
export const BLOCK = { width: 200, head: 44, padTop: 8, row: 24 };

// Where a block's class comes from. Until the engine serves an origin field, every block shows CDL.
export const ORIGINS = { cdl: 'CDL', extension: 'Engine extension' };
// Diff marks: a retuned block changed a parameter. Positions are not in a revision, so a move is no change.
const DIFF_WORDS = { added: 'added', removed: 'removed', retuned: 'retuned' };

function PortValue({ port }) {
  // Boundary inputs carry the point's quality; internal outputs carry value and unit only (the engine has no quality).
  const bad = port.quality && port.quality !== 'ok';
  const text = String(port.value) + (port.unit ? ' ' + port.unit : '') + (bad ? ' · ' + port.quality : '');
  return <span className={cx('kv-port__val', bad && 'kv-port__val--bad')} title={bad ? port.quality : undefined}>{text}</span>;
}

function Port({ port, side }) {
  return (
    <div className={cx('kv-port', 'kv-port--' + side)} title={`${port.name}: ${port.type}`}>
      {/* In the app this span is <Handle type=… position=… className="kv-handle kv-handle--{type}" /> */}
      <span className={cx('kv-handle', 'kv-handle--' + port.type)} aria-hidden="true" />
      {side === 'out' && port.value !== undefined ? <PortValue port={port} /> : null}
      <span>{port.name}</span>
      {side === 'in' && port.value !== undefined ? <PortValue port={port} /> : null}
    </div>
  );
}

// One block: the body of a React Flow custom node.
export function GraphBlock({ name, cls, origin = 'cdl', inputs = [], outputs = [], selected, finding, status, diff, onPath, x, y, isStatic = false, live = true, zoom = 'near' }) {
  const style = isStatic ? undefined : { left: x, top: y };
  return (
    <div className={cx('kv-blk', isStatic && 'kv-blk--static', selected && 'kv-blk--selected', finding && 'kv-blk--error', !live && 'kv-blk--notlive', diff && 'kv-blk--' + diff, onPath && 'kv-blk--path')}
      style={style} role="group" aria-label={`${name}, ${cls}${diff ? ', ' + DIFF_WORDS[diff] : ''}${status ? ', ' + status.text : ''}`}>
      <div className="kv-blk__head">
        <div className="kv-blk__name">{name}{diff ? <span className="kv-blk__diff">{DIFF_WORDS[diff]}</span> : null}</div>
        <div className="kv-blk__cls"><span className="kv-blk__origin">{ORIGINS[origin]}</span> {cls}</div>
      </div>
      {zoom === 'near' ? <div className="kv-blk__ports">
        <div className="kv-blk__col">{inputs.map((p) => <Port key={p.name} port={p} side="in" />)}</div>
        <div className="kv-blk__col">{outputs.map((p) => <Port key={p.name} port={p} side="out" />)}</div>
      </div> : null}
      {status ? <div className={cx('kv-blk__status', status.tone && 'kv-tone--' + status.tone)}><Icon name={status.icon || 'info'} size={12} />{status.text}</div> : null}
      {finding ? <div className="kv-blk__finding"><Icon name="alert" size={12} />{finding}</div> : null}
    </div>
  );
}

const portY = (n, side, name) => {
  const list = side === 'in' ? n.inputs : n.outputs;
  const i = list.findIndex((p) => p.name === name);
  return n.y + BLOCK.head + BLOCK.padTop + i * BLOCK.row + BLOCK.row / 2 + 1;
};

const MODE_WORDS = { edit: 'Editing a draft', live: 'Live', diff: 'Comparing revisions', replay: 'Replay: nothing reaches equipment' };

// A static rendering of the canvas styling: dot grid, typed wires, values, frames and marks.
// In the app, React Flow draws this; the classes and tokens are the same.
export function GraphCanvas({ mode = 'live', nodes = [], edges = [], frames = [], height = 320, caption }) {
  const byId = Object.fromEntries(nodes.map((n) => [n.id, n]));
  return (
    <figure className={cx('kv-canvas', 'kv-canvas--' + mode)} style={{ height }} aria-label={caption || MODE_WORDS[mode]}>
      <span className="kv-canvas__mode">{MODE_WORDS[mode]}</span>
      {frames.map((f) => (
        <div key={f.name} className={cx('kv-frame', f.folded && 'kv-frame--folded')} style={{ left: f.x, top: f.y, width: f.w, height: f.h }}>
          <span className="kv-frame__name">{f.name}{f.folded ? ' · folded view' : ''}</span>
          {f.note ? <span className="kv-frame__note">{f.note}</span> : null}
        </div>
      ))}
      <svg className="kv-canvas__edges" width="100%" height="100%" aria-hidden="true">
        {edges.map((e) => {
          const a = byId[e.from], b = byId[e.to];
          const x1 = a.x + BLOCK.width + 1, y1 = portY(a, 'out', e.fromPort);
          const x2 = b.x - 1, y2 = portY(b, 'in', e.toPort);
          const dx = Math.max(40, (x2 - x1) / 2);
          const kind = e.type === 'boolean' ? (e.value ? 'true' : 'false') : e.type;
          return <path key={e.from + e.fromPort + e.to + e.toPort} className={cx('kv-edge', 'kv-edge--' + kind, e.onPath && 'kv-edge--path', e.substituted && 'kv-edge--substituted')} d={`M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}`} />;
        })}
      </svg>
      {nodes.map((n) => <GraphBlock key={n.id} live={mode !== 'live' || n.live !== false} {...n} />)}
    </figure>
  );
}

export function PortLegend() {
  return (
    <div className="kv-legend" aria-label="Connector types">
      <span><i className="kv-handle kv-handle--real" />Real</span>
      <span><i className="kv-handle kv-handle--integer" />Integer</span>
      <span><i className="kv-handle kv-handle--boolean" />Boolean</span>
      <span><svg width="28" height="8" aria-hidden="true"><path className="kv-edge kv-edge--true" d="M0,4H28" /></svg>true</span>
      <span><svg width="28" height="8" aria-hidden="true"><path className="kv-edge kv-edge--false" d="M0,4H28" /></svg>false</span>
    </div>
  );
}
