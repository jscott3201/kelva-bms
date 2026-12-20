import * as React from 'react';
import { Icon, cx } from './primitives.jsx';

// Geometry shared with the React Flow custom node so handles line up with edges.
export const BLOCK = { width: 200, head: 44, padTop: 8, row: 24 };

function Port({ port, side }) {
  return (
    <div className={cx('kv-port', 'kv-port--' + side)} title={`${port.name}: ${port.type}`}>
      {/* In the app this span is <Handle type=… position=… className="kv-handle kv-handle--{type}" /> */}
      <span className={cx('kv-handle', 'kv-handle--' + port.type)} aria-hidden="true" />
      {side === 'out' && port.value !== undefined ? <span className={cx('kv-port__val', port.quality && port.quality !== 'ok' && 'kv-port__val--bad')} title={port.quality && port.quality !== 'ok' ? port.quality : undefined}>{String(port.value)}{port.quality && port.quality !== 'ok' ? ' · ' + port.quality : ''}</span> : null}
      <span>{port.name}</span>
      {side === 'in' && port.value !== undefined ? <span className={cx('kv-port__val', port.quality && port.quality !== 'ok' && 'kv-port__val--bad')} title={port.quality && port.quality !== 'ok' ? port.quality : undefined}>{String(port.value)}{port.quality && port.quality !== 'ok' ? ' · ' + port.quality : ''}</span> : null}
    </div>
  );
}

// One sequence block: the body of a React Flow custom node.
export function SequenceBlock({ name, cls, inputs = [], outputs = [], selected, finding, x, y, isStatic = false, live = true }) {
  const style = isStatic ? undefined : { left: x, top: y };
  return (
    <div className={cx('kv-blk', isStatic && 'kv-blk--static', selected && 'kv-blk--selected', finding && 'kv-blk--error', !live && 'kv-blk--notlive')} style={style} role="group" aria-label={`${name}, ${cls}`}>
      <div className="kv-blk__head"><div className="kv-blk__name">{name}</div><div className="kv-blk__cls">{cls}</div></div>
      <div className="kv-blk__ports">
        <div className="kv-blk__col">{inputs.map((p) => <Port key={p.name} port={p} side="in" />)}</div>
        <div className="kv-blk__col">{outputs.map((p) => <Port key={p.name} port={p} side="out" />)}</div>
      </div>
      {finding ? <div className="kv-blk__finding"><Icon name="alert" size={12} />{finding}</div> : null}
    </div>
  );
}

const portY = (n, side, name) => {
  const list = side === 'in' ? n.inputs : n.outputs;
  const i = list.findIndex((p) => p.name === name);
  return n.y + BLOCK.head + BLOCK.padTop + i * BLOCK.row + BLOCK.row / 2 + 1;
};

// A static rendering of the canvas styling: dot grid, typed wires, live values.
// In the app, React Flow draws this; the classes and tokens are the same.
export function SequenceCanvas({ nodes = [], edges = [], height = 320 }) {
  const byId = Object.fromEntries(nodes.map((n) => [n.id, n]));
  return (
    <div className="kv-canvas" style={{ height }}>
      <svg className="kv-canvas__edges" width="100%" height="100%" aria-hidden="true">
        {edges.map((e) => {
          const a = byId[e.from], b = byId[e.to];
          const x1 = a.x + BLOCK.width + 1, y1 = portY(a, 'out', e.fromPort);
          const x2 = b.x - 1, y2 = portY(b, 'in', e.toPort);
          const dx = Math.max(40, (x2 - x1) / 2);
          const kind = e.type === 'boolean' ? (e.value ? 'true' : 'false') : e.type;
          return <path key={e.from + e.fromPort + e.to + e.toPort} className={cx('kv-edge', 'kv-edge--' + kind)} d={`M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}`} />;
        })}
      </svg>
      {nodes.map((n) => <SequenceBlock key={n.id} {...n} />)}
    </div>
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
