import * as React from 'react';
import { Icon, cx, Button } from './primitives.jsx';
import { PriorityTag } from './status.jsx';
import { PointDisplay } from './point.jsx';

// ---------- shared helpers ----------
export const readTokens = (el, names) => {
  const cs = getComputedStyle(el || document.documentElement);
  return Object.fromEntries(names.map((n) => [n, cs.getPropertyValue('--' + n).trim()]));
};
const alpha = (hex, a) => {
  const h = hex.replace('#', '');
  const n = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(n.slice(i, i + 2), 16));
  return `rgba(${r},${g},${b},${a})`;
};
export const fmtNum = (v, precision = 1) => (v == null || Number.isNaN(v) ? '—'
  : new Intl.NumberFormat(undefined, { minimumFractionDigits: precision, maximumFractionDigits: precision }).format(v));
// clock: '24' (default, operations) or '12' (a user preference). Never mixed on one page.
export const hm = (clock = '24') => clock === '12' ? { hour: 'numeric', minute: '2-digit', hour12: true } : { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' };
export const fmtTime = (ts, tz, opts = hm('24')) =>
  new Intl.DateTimeFormat(undefined, { timeZone: tz, ...opts }).format(new Date(ts * 1000));

// Re-render when the theme attribute changes, so canvas colours follow the tokens.
export function useTheme() {
  const [theme, setTheme] = React.useState(() => document.documentElement.getAttribute('data-theme') || 'light');
  React.useEffect(() => {
    const mo = new MutationObserver(() => setTheme(document.documentElement.getAttribute('data-theme') || 'light'));
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    return () => mo.disconnect();
  }, []);
  return theme;
}
function useWidth(ref) {
  const [w, setW] = React.useState(0);
  React.useLayoutEffect(() => {
    if (!ref.current) return undefined;
    setW(ref.current.clientWidth);
    const ro = new ResizeObserver(() => setW(ref.current ? ref.current.clientWidth : 0));
    ro.observe(ref.current);
    return () => ro.disconnect();
  }, []);
  return w;
}
const SHAPE = { critical: 'square', high: 'triangle', medium: 'diamond', low: 'ring' };
function drawShape(ctx, shape, x, y, r) {
  ctx.beginPath();
  if (shape === 'square') ctx.rect(x - r, y - r, 2 * r, 2 * r);
  else if (shape === 'triangle') { ctx.moveTo(x, y - r); ctx.lineTo(x + r, y + r); ctx.lineTo(x - r, y + r); ctx.closePath(); }
  else if (shape === 'diamond') { ctx.moveTo(x, y - r); ctx.lineTo(x + r, y); ctx.lineTo(x, y + r); ctx.lineTo(x - r, y); ctx.closePath(); }
  else { ctx.arc(x, y, r - 1, 0, Math.PI * 2); ctx.lineWidth = 3 * devicePixelRatio; ctx.stroke(); return; }
  ctx.fill();
}
function hatch(ctx, x0, x1, top, h, color, px) {
  ctx.save(); ctx.beginPath(); ctx.rect(x0, top, x1 - x0, h); ctx.clip();
  ctx.strokeStyle = color; ctx.lineWidth = 1 * px; const step = 8 * px;
  for (let x = x0 - h; x < x1 + h; x += step) { ctx.beginPath(); ctx.moveTo(x, top + h); ctx.lineTo(x + h, top); ctx.stroke(); }
  ctx.restore();
}

function tag(ctx, text, x, y, color, bg, px) {
  const w = ctx.measureText(text).width;
  ctx.fillStyle = bg; ctx.fillRect(x - 3 * px, y - 2 * px, w + 6 * px, 15 * px);
  ctx.fillStyle = color; ctx.fillText(text, x, y);
  return w;
}

function LineKey({ slot }) {
  return <svg width="14" height="8" aria-hidden="true"><path d="M1 4h12" stroke={`var(--chart-${slot})`} strokeWidth="2" strokeLinecap="round" /></svg>;
}

// ---------- TrendChart ----------
const TOKENS = ['chart-1', 'chart-2', 'chart-3', 'chart-4', 'chart-5', 'chart-grid', 'chart-axis', 'muted-foreground', 'foreground', 'card',
  'warn', 'warn-soft', 'auto', 'stale', 'priority-critical', 'priority-high', 'priority-medium', 'priority-low', 'ring'];

function Pane({ x, pane, last, tz, clock, overlays, notLiveSince, syncKey, width, onCursor, theme }) {
  const el = React.useRef(null);
  React.useEffect(() => {
    const uPlot = window.uPlot;
    if (!uPlot || !el.current || !width) return undefined;
    const t = readTokens(el.current, TOKENS);
    const px = devicePixelRatio;
    const font = `${11}px "IBM Plex Mono", ui-monospace, monospace`;
    const data = [x], series = [{}], bands = [];
    pane.series.forEach((s) => {
      const color = t['chart-' + s.slot];
      if (s.min && s.max) {
        const hi = data.length; data.push(s.max); series.push({ stroke: 'transparent', width: 0, points: { show: false } });
        const lo = data.length; data.push(s.min); series.push({ stroke: 'transparent', width: 0, points: { show: false } });
        bands.push({ series: [hi, lo], fill: alpha(color, 0.14) });
      }
      data.push(s.values);
      series.push({ label: s.name, stroke: color, width: 2, spanGaps: false, points: { show: false }, _slot: s.slot });
    });
    const shade = (u, from, to) => [Math.max(u.bbox.left, u.valToPos(from, 'x', true)), Math.min(u.bbox.left + u.bbox.width, u.valToPos(to, 'x', true))];
    const opts = {
      width, height: pane.height || 150, padding: [10, 20, last ? 0 : 8, 0],
      tzDate: (ts) => uPlot.tzDate(new Date(ts * 1000), tz),
      legend: { show: false },
      cursor: { sync: { key: syncKey }, y: false, points: { size: 8, width: 2, stroke: t.card }, drag: { x: true, y: false } },
      scales: { x: { time: true }, y: pane.yRange ? { range: pane.yRange } : {} },
      bands,
      axes: [
        { show: last, stroke: t['muted-foreground'], font, grid: { stroke: t['chart-grid'], width: 1 }, ticks: { stroke: t['chart-axis'], width: 1, size: 4 }, size: last ? 32 : 0,
          values: (u, splits) => splits.map((ts) => { const mid = fmtTime(ts, tz, hm('24')) === '00:00'; return mid ? fmtTime(ts, tz, { weekday: 'short', day: 'numeric' }) : fmtTime(ts, tz, hm(clock)); }) },
        { stroke: t['muted-foreground'], font, size: 52, grid: { stroke: t['chart-grid'], width: 1 }, ticks: { show: false },
          values: (u, vals) => vals.map((v) => fmtNum(v, pane.tickPrecision ?? (Math.abs(vals[1] - vals[0]) < 1 ? 1 : 0))) },
      ],
      series,
      hooks: {
        drawClear: [(u) => {
          const { ctx } = u; const top = u.bbox.top, h = u.bbox.height;
          (overlays.overrides || []).forEach((o) => { const [a, b] = shade(u, o.from, o.to); ctx.fillStyle = alpha(t.warn, 0.12); ctx.fillRect(a, top, b - a, h); });
          if (last) (overlays.occupied || []).forEach((o) => { const [a, b] = shade(u, o.from, o.to); ctx.fillStyle = alpha(t.auto, 0.35); ctx.fillRect(a, top + h - 5 * px, b - a, 5 * px); });
        }],
        draw: [(u) => {
          const { ctx } = u; const top = u.bbox.top, h = u.bbox.height, right = u.bbox.left + u.bbox.width;
          ctx.save(); ctx.font = `${11 * px}px "IBM Plex Sans", sans-serif`; ctx.textBaseline = 'top'; ctx.textAlign = 'left';
          (overlays.gaps || []).forEach((g) => {
            const [a, b] = shade(u, g.from, g.to); hatch(ctx, a, b, top, h, alpha(t.stale, 0.5), px);
            if (pane.alarmLane) tag(ctx, g.reason, a + 4 * px, top + 4 * px, t['muted-foreground'], t.card, px);
          });
          if (pane.alarmLane) (overlays.overrides || []).forEach((o) => { const [a] = shade(u, o.from, o.to); const w = ctx.measureText(o.label).width; tag(ctx, o.label, Math.min(a + 4 * px, right - w - 6 * px), top + 22 * px, t.warn, t.card, px); });
          (pane.refs || []).forEach((r) => {
            const y = u.valToPos(r.value, 'y', true); ctx.strokeStyle = t['muted-foreground']; ctx.lineWidth = 1.5 * px; ctx.setLineDash([6 * px, 4 * px]);
            ctx.beginPath(); ctx.moveTo(u.bbox.left, y); ctx.lineTo(right, y); ctx.stroke(); ctx.setLineDash([]);
            const label = `${r.label} ${fmtNum(r.value, r.precision ?? 1)} ${pane.unit}`; const w = ctx.measureText(label).width;
            ctx.fillStyle = t.card; ctx.fillRect(right - w - 8 * px, y - 16 * px, w + 6 * px, 14 * px);
            ctx.fillStyle = t['muted-foreground']; ctx.fillText(label, right - w - 5 * px, y - 15 * px);
          });
          if (pane.alarmLane) (overlays.alarms || []).forEach((m) => {
            const xx = u.valToPos(m.t, 'x', true); ctx.fillStyle = t['priority-' + m.priority]; ctx.strokeStyle = t['priority-' + m.priority];
            ctx.globalAlpha = 0.6; ctx.fillRect(xx - 0.5 * px, top, 1 * px, h); ctx.globalAlpha = 1;
            drawShape(ctx, SHAPE[m.priority], xx, top + 7 * px, 5 * px);
          });
          if (notLiveSince) {
            const [a, b] = shade(u, notLiveSince, x[x.length - 1]); hatch(ctx, a, b, top, h, alpha(t.stale, 0.6), px);
            if (pane.alarmLane) { const s = `Not live since ${fmtTime(notLiveSince, tz, hm(clock))}`; tag(ctx, s, Math.max(u.bbox.left, b - ctx.measureText(s).width - 6 * px), top + h - 18 * px, t.foreground, t.card, px); }
          }
          ctx.restore();
        }],
        setCursor: [(u) => onCursor(u.cursor.idx)],
      },
    };
    const plot = new uPlot(opts, data, el.current);
    return () => plot.destroy();
  }, [width, theme, pane, x, clock]);
  return <div ref={el} className="kv-trend__plot" />;
}

export function TrendChart({ title, subtitle, x, panes, tz = 'America/New_York', zone = 'EST', clock = '24', overlays = {}, notLiveSince, actions = true }) {
  const theme = useTheme();
  const wrap = React.useRef(null);
  const width = useWidth(wrap);
  const [idx, setIdx] = React.useState(null);
  const [table, setTable] = React.useState(false);
  const key = React.useMemo(() => 'kv-sync-' + Math.random().toString(36).slice(2), []);
  const at = idx == null ? x.length - 1 : idx;
  const ok = typeof window !== 'undefined' && window.uPlot;
  return (
    <section className="kv-trend" aria-label={title}>
      <header className="kv-trend__head">
        <div><h3 className="kv-card__title">{title}</h3>{subtitle ? <p className="kv-card__desc">{subtitle}</p> : null}</div>
        <div className="kv-trend__time"><span className="kv-num">{fmtTime(x[at], tz, hm(clock))} {zone}</span>{idx == null ? <span className="kv-pt__age"> latest</span> : null}</div>
        {actions ? <div className="kv-trend__actions">
          <Button variant="ghost" size="sm" aria-pressed={table} onClick={() => setTable(!table)}><Icon name="table" size={14} />{table ? 'Chart' : 'Table'}</Button>
          <Button variant="ghost" size="sm"><Icon name="download" size={14} />CSV</Button>
          <Button variant="ghost" size="sm"><Icon name="download" size={14} />JSON</Button>
        </div> : null}
      </header>
      <div ref={wrap} className="kv-trend__body">
        {!ok ? <p className="kv-card__desc">Charts need uPlot on the page.</p> : null}
        {panes.map((p, i) => (
          <div key={p.id} className="kv-trend__pane" hidden={table}>
            <div className="kv-trend__legend">
              <span className="kv-trend__unit">{p.unit}</span>
              {p.series.map((s) => (
                <span key={s.name} className="kv-trend__key"><LineKey slot={s.slot} />
                  <b className="kv-num">{fmtNum(s.values[at], p.precision ?? 1)}</b><span>{s.name}</span></span>
              ))}
            </div>
            {ok ? <Pane x={x} pane={p} last={i === panes.length - 1} tz={tz} clock={clock} overlays={overlays} notLiveSince={notLiveSince} syncKey={key}
              width={width} theme={theme} onCursor={setIdx} /> : null}
          </div>
        ))}
        {table ? <TrendTable x={x} panes={panes} tz={tz} zone={zone} clock={clock} /> : null}
      </div>
      {overlays && !table ? <div className="kv-trend__foot">
        {(overlays.overrides || []).length ? <span><i className="kv-sw kv-sw--override" />Override</span> : null}
        {(overlays.occupied || []).length ? <span><i className="kv-sw kv-sw--occupied" />Occupied</span> : null}
        {(overlays.gaps || []).length ? <span><i className="kv-sw kv-sw--gap" />No data</span> : null}
        {(overlays.alarms || []).length ? <span className="kv-trend__alarms">Alarm onsets: {[...new Set(overlays.alarms.map((m) => m.priority))].map((pr) => <PriorityTag key={pr} priority={pr} />)}</span> : null}
        {panes.some((p) => p.series.some((s) => s.min)) ? <span><i className="kv-sw kv-sw--range" />Min–max per bucket</span> : null}
      </div> : null}
    </section>
  );
}

function TrendTable({ x, panes, tz, zone, clock = '24' }) {
  const cols = panes.flatMap((p) => p.series.map((s) => ({ ...s, unit: p.unit, precision: p.precision ?? 1 })));
  return (
    <div className="kv-trend__table" tabIndex={0}>
      <table className="kv-table">
        <thead><tr><th>Time ({zone})</th>{cols.map((c) => <th key={c.name} className="kv-num-col">{c.name} ({c.unit})</th>)}</tr></thead>
        <tbody>{x.map((ts, i) => <tr key={ts}><td className="kv-num">{fmtTime(ts, tz, hm(clock))}</td>
          {cols.map((c) => <td key={c.name} className="kv-num kv-num-col">{c.values[i] == null ? 'no data' : fmtNum(c.values[i], c.precision)}</td>)}</tr>)}</tbody>
      </table>
    </div>
  );
}

// ---------- Sparkline ----------
export function Sparkline({ values = [], width = 120, height = 28, band, label = 'Trend', precision = 1, unit = '' }) {
  const finite = values.filter((v) => v != null);
  if (!finite.length) return <span className="kv-pt__age">no data</span>;
  let lo = Math.min(...finite, band ? band[0] : Infinity), hi = Math.max(...finite, band ? band[1] : -Infinity);
  if (hi === lo) { hi += 1; lo -= 1; }
  const pad = 4, X = (i) => pad + (i * (width - 2 * pad)) / Math.max(1, values.length - 1), Y = (v) => pad + ((hi - v) * (height - 2 * pad)) / (hi - lo);
  const segs = []; let cur = '';
  values.forEach((v, i) => { if (v == null) { if (cur) segs.push(cur); cur = ''; } else cur += (cur ? 'L' : 'M') + X(i).toFixed(1) + ',' + Y(v).toFixed(1); });
  if (cur) segs.push(cur);
  let li = values.length - 1; while (li > 0 && values[li] == null) li--;
  const aria = `${label}: min ${fmtNum(Math.min(...finite), precision)}, max ${fmtNum(Math.max(...finite), precision)}, latest ${fmtNum(values[li], precision)} ${unit}`.trim();
  return (
    <svg className="kv-spark" width={width} height={height} role="img" aria-label={aria}>
      {band ? <rect x={pad} width={width - 2 * pad} y={Y(band[1])} height={Math.max(1, Y(band[0]) - Y(band[1]))} className="kv-spark__band" /> : null}
      {segs.map((d, i) => <path key={i} d={d} className="kv-spark__line" />)}
      <circle cx={X(li)} cy={Y(values[li])} r="3.5" className="kv-spark__dot" />
    </svg>
  );
}

// ---------- StatTile ----------
export function StatTile({ label, value, unit, precision = 0, period, basis, delta, trend, notMeasured }) {
  const dir = delta ? (delta.value > 0 ? 'up' : delta.value < 0 ? 'down' : 'flat') : null;
  const tone = delta && dir !== 'flat' ? (delta.good ? 'ok' : 'danger') : 'quiet';
  return (
    <div className="kv-stat">
      <div className="kv-stat__label">{label}</div>
      {notMeasured ? <div className="kv-stat__value kv-stat__value--none">Not measured</div>
        : <div className="kv-stat__value">{typeof value === 'number' ? fmtNum(value, precision) : value}{unit ? <span className="kv-stat__unit">{unit}</span> : null}</div>}
      {delta ? <div className={cx('kv-stat__delta', 'kv-tone-text--' + tone)}>
        <Icon name={dir === 'up' ? 'arrow-up' : dir === 'down' ? 'arrow-down' : 'minus'} size={12} />
        {(delta.value > 0 ? '+' : '') + fmtNum(delta.value, delta.precision ?? 0)}{delta.unit || ''} vs {delta.vs}</div> : null}
      {trend ? <Sparkline values={trend} width={168} height={28} label={label} /> : null}
      <div className="kv-stat__basis">{[period, basis].filter(Boolean).join(' · ')}</div>
    </div>
  );
}

// ---------- Heatmap ----------
const DIV = ['div-cold-2', 'div-cold-1', 'div-mid', 'div-warm-1', 'div-warm-2'];
const SEQ = ['seq-1', 'seq-2', 'seq-3', 'seq-4', 'seq-5'];
export function Heatmap({ title, rows = [], columns = [], scale = 'diverging', thresholds, unit = '', precision = 1, rowLabel = 'Zone', describe }) {
  const steps = scale === 'diverging' ? DIV : SEQ;
  const th = thresholds || (scale === 'diverging' ? [-2, -0.5, 0.5, 2] : [20, 40, 60, 80]);
  const stepOf = (v) => { let i = 0; while (i < th.length && v >= th[i]) i++; return i; };
  const [tip, setTip] = React.useState(null);
  const [table, setTable] = React.useState(false);
  const say = (r, c, v) => `${r} · ${c}: ${v == null ? 'not measured' : (describe ? describe(v) : fmtNum(v, precision) + ' ' + unit)}`;
  const ranges = steps.map((_, i) => i === 0 ? `< ${fmtNum(th[0], precision)}` : i === steps.length - 1 ? `≥ ${fmtNum(th[th.length - 1], precision)}` : `${fmtNum(th[i - 1], precision)} – ${fmtNum(th[i], precision)}`);
  return (
    <section className="kv-heat" aria-label={title}>
      <header className="kv-trend__head">
        <div><h3 className="kv-card__title">{title}</h3><p className="kv-card__desc">{tip || 'Point at a cell for its value; the table view lists every cell.'}</p></div>
        <div className="kv-trend__actions"><Button variant="ghost" size="sm" aria-pressed={table} onClick={() => setTable(!table)}><Icon name="table" size={14} />{table ? 'Chart' : 'Table'}</Button></div>
      </header>
      {table ? (
        <div className="kv-trend__table" tabIndex={0}><table className="kv-table">
          <thead><tr><th>{rowLabel}</th>{columns.map((c) => <th key={c} className="kv-num-col">{c}</th>)}</tr></thead>
          <tbody>{rows.map((r) => <tr key={r.label}><td>{r.label}</td>{r.values.map((v, i) => <td key={i} className="kv-num kv-num-col">{v == null ? 'not measured' : fmtNum(v, precision)}</td>)}</tr>)}</tbody>
        </table></div>
      ) : (
        <div className="kv-heat__grid" style={{ gridTemplateColumns: `max-content repeat(${columns.length}, minmax(24px, 1fr))` }} onPointerLeave={() => setTip(null)}>
          <span />
          {columns.map((c) => <span key={c} className="kv-heat__col">{c}</span>)}
          {rows.map((r) => (
            <React.Fragment key={r.label}>
              <span className="kv-heat__row">{r.label}</span>
              {r.values.map((v, i) => (
                <span key={i} className={cx('kv-heat__cell', v == null && 'kv-heat__cell--none')} tabIndex={0} title={say(r.label, columns[i], v)}
                  style={v == null ? undefined : { background: `var(--${steps[stepOf(v)]})` }}
                  onPointerEnter={() => setTip(say(r.label, columns[i], v))} onFocus={() => setTip(say(r.label, columns[i], v))} />
              ))}
            </React.Fragment>
          ))}
        </div>
      )}
      <div className="kv-heat__legend" aria-label="Colour scale">
        {steps.map((s, i) => <span key={s}><i style={{ background: `var(--${s})` }} />{ranges[i]}{unit ? ' ' + unit : ''}</span>)}
        <span><i className="kv-heat__cell--none" />Not measured</span>
      </div>
    </section>
  );
}

// ---------- ReportView ----------
const csvCell = (v) => { const s = v == null ? '' : String(v); return /[",\n]/.test(s) ? '"' + s.replace(/"/g, '""') + '"' : s; };
export function ReportView({ title, kind, generated, nodeVersion, revision, params, basis, tables = [], notes = [] }) {
  return (
    <article className="kv-report" aria-label={title}>
      <header className="kv-report__head">
        <div className="kv-report__titles"><h3 className="kv-card__title">{title}</h3>
          <div className="kv-report__meta"><span className="kv-badge kv-badge--outline">{kind}</span>
            <span>Generated {generated}</span>{nodeVersion ? <span>Node {nodeVersion}</span> : null}{revision ? <span>Model {revision}</span> : null}</div></div>
        <div className="kv-trend__actions">
          <Button variant="outline" size="sm"><Icon name="file-down" size={14} />JSON</Button>
          <Button variant="ghost" size="sm" onClick={() => window.print()}>Print…</Button>
        </div>
      </header>
      {params ? <p className="kv-report__params">{params}</p> : null}
      {basis ? <p className="kv-report__basis"><Icon name="info" size={14} /><span>{basis}</span></p> : null}
      {tables.map((t) => <ReportTable key={t.id} table={t} />)}
      {notes.length ? <section className="kv-report__notes"><h4 className="overline">What this report does not claim</h4><ul>{notes.map((n) => <li key={n}>{n}</li>)}</ul></section> : null}
    </article>
  );
}
function ReportTable({ table }) {
  const [sort, setSort] = React.useState(null);
  const [q, setQ] = React.useState('');
  const textCols = table.columns.filter((c) => c.type !== 'number' && c.type !== 'point');
  let rows = table.rows.filter((r) => !q || textCols.some((c) => String(r[c.key] ?? '').toLowerCase().includes(q.toLowerCase())));
  if (sort) rows = [...rows].sort((a, b) => { const x = a[sort.key], y = b[sort.key]; const d = x == null ? 1 : y == null ? -1 : x < y ? -1 : x > y ? 1 : 0; return sort.dir === 'asc' ? d : -d; });
  const toggle = (k) => setSort(sort && sort.key === k ? { key: k, dir: sort.dir === 'asc' ? 'desc' : 'asc' } : { key: k, dir: 'asc' });
  const head = (c) => c.unit ? `${c.label} (${c.unit})` : c.label;
  const csv = () => [table.columns.map((c) => csvCell(head(c))).join(','), ...rows.map((r) => table.columns.map((c) => csvCell(r[c.key])).join(','))].join('\n');
  return (
    <section className="kv-report__table">
      <div className="kv-report__tbar"><h4 className="kv-report__tname">{table.title}</h4>
        <div className="kv-field kv-report__filter"><span className="kv-field__unit kv-field__unit--lead"><Icon name="filter" size={14} /></span><input aria-label={`Filter ${table.title}`} placeholder="Filter rows" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <Button variant="ghost" size="sm" onClick={() => { const a = document.createElement('a'); a.href = 'data:text/csv;charset=utf-8,' + encodeURIComponent(csv()); a.download = `${table.id}.csv`; a.click(); }}><Icon name="download" size={14} />CSV</Button>
        {q ? <span className="kv-att__hidden">Filter hides {table.rows.length - rows.length}</span> : null}
      </div>
      <div className="kv-trend__table kv-trend__table--auto"><table className="kv-table">
        <thead><tr>{table.columns.map((c) => (
          <th key={c.key} className={c.type === 'number' ? 'kv-num-col' : undefined} aria-sort={sort && sort.key === c.key ? (sort.dir === 'asc' ? 'ascending' : 'descending') : 'none'}>
            <button type="button" className="kv-th-btn" onClick={() => toggle(c.key)}>{head(c)}{sort && sort.key === c.key ? <Icon name={sort.dir === 'asc' ? 'arrow-up' : 'arrow-down'} size={12} /> : null}</button>
          </th>))}</tr></thead>
        <tbody>{rows.map((r, i) => <tr key={i}>{table.columns.map((c) => (
          <td key={c.key} className={c.type === 'number' ? 'kv-num kv-num-col' : undefined}>
            {c.type === 'point' ? (r[c.key] ? <PointDisplay size="cell" {...r[c.key]} /> : <span className="kv-pt__never">never read</span>)
              : c.type === 'number' ? (r[c.key] == null ? <span className="kv-pt__age">no basis</span> : fmtNum(r[c.key], c.precision ?? 0))
              : c.type === 'link' ? <a className="kv-link" href={r[c.key + 'Href'] || '#'}>{r[c.key]}</a> : r[c.key]}
          </td>))}</tr>)}</tbody>
        {table.columns.some((c) => c.total) ? <tfoot><tr>{table.columns.map((c, i) => (
          <td key={c.key} className={c.type === 'number' ? 'kv-num kv-num-col' : undefined}>
            {i === 0 ? 'Total' : c.total ? fmtNum(rows.reduce((s, r) => s + (r[c.key] || 0), 0), c.precision ?? 0) : ''}</td>))}</tr></tfoot> : null}
      </table></div>
    </section>
  );
}

// ---------- TimeRangePicker ----------
export const RANGE_PRESETS = ['Last 8 h', 'Last 24 h', 'Since yesterday 17:00', 'Last 7 days', 'Last 30 days', 'This week against last week'];
export function TimeRangePicker({ value = 'Last 24 h', zone = 'EST', presets = RANGE_PRESETS, open: openProp, onChange }) {
  const [open, setOpen] = React.useState(!!openProp);
  const [sel, setSel] = React.useState(value);
  const pick = (p) => { setSel(p); onChange && onChange(p); setOpen(false); };
  return (
    <div className="kv-pop-wrap">
      <button type="button" className="kv-select-trigger" aria-haspopup="listbox" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="calendar-clock" size={14} /><span>{sel}</span><span className="kv-select-trigger__aux">{zone}</span><Icon name="chevron-down" size={14} />
      </button>
      {open ? <div className="kv-pop" role="listbox" aria-label="Time range">
        {presets.map((p) => <button type="button" key={p} role="option" aria-selected={p === sel} className="kv-pop__item" onClick={() => pick(p)}>
          <span className="kv-pop__check">{p === sel ? <Icon name="check" size={16} strokeWidth={3} /> : null}</span>{p}</button>)}
        <div className="kv-pop__foot"><button type="button" className="kv-pop__item"><span className="kv-pop__check" />Custom range…</button>
          <div className="kv-pop__note">Times are site time ({zone}).</div></div>
      </div> : null}
    </div>
  );
}

// ---------- QueryBar ----------
export function QueryBar({ mode: modeProp = 'filter', value = '', result, error, onRun }) {
  const [mode, setMode] = React.useState(modeProp);
  const [q, setQ] = React.useState(value);
  return (
    <div className="kv-query">
      <div className="kv-query__row">
        <div className="kv-seg" role="radiogroup" aria-label="Search mode">
          {[['search', 'Names'], ['filter', 'Filter']].map(([k, l]) => <button key={k} type="button" role="radio" aria-checked={mode === k} className="kv-seg__item" onClick={() => setMode(k)}>{l}</button>)}
        </div>
        <div className={cx('kv-field', 'kv-query__field', error && 'kv-field--invalid')}>
          <span className="kv-field__unit kv-field__unit--lead"><Icon name={mode === 'filter' ? 'filter' : 'search'} size={14} /></span>
          <input className={mode === 'filter' ? 'kv-query__code' : undefined} aria-label={mode === 'filter' ? 'Filter expression' : 'Search by name'} aria-invalid={!!error || undefined}
            value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') onRun && onRun(q, mode); }}
            placeholder={mode === 'filter' ? 'equip and ahu and supply and air and temp and sensor' : 'AHU-3, supply air temp, pt_…'} />
        </div>
        <Button onClick={() => onRun && onRun(q, mode)}>Run</Button>
      </div>
      {error ? <div className="kv-hint kv-hint--error" role="alert"><Icon name="triangle-alert" size={14} />{error}</div>
        : result ? <div className="kv-query__result"><span>{result}</span></div> : null}
    </div>
  );
}
