import * as React from 'react';
import { Icon, cx } from './primitives.jsx';
import { QualityTag, ControlBadge, OutcomeTag } from './status.jsx';
import { useView, NORMAL_LEVELS } from './view.jsx';

const fmt = (v, precision, stateText) => {
  if (stateText) return stateText;
  if (typeof v !== 'number') return String(v);
  return new Intl.NumberFormat(undefined, { minimumFractionDigits: precision, maximumFractionDigits: precision }).format(v);
};

// One point display, three sizes, same five facts in the same order:
// value, unit, quality, age, who is in control. Then any marks, then a write outcome.
export function PointDisplay({ size = 'cell', name, value, unit, precision = 1, stateText, quality = 'ok', age, live = true, control,
  pending = false, outcome, outcomeLevel, outcomeDetail, marks = [], loading = false, onOpen, showControl, outOfUse, manual }) {
  const view = useView();
  const ctlShown = control && (showControl || view === 'detailed' || !NORMAL_LEVELS.includes(control.level) || control.shadowing);
  const neverRead = quality === 'never-read';
  const showAge = !live || (age && quality !== 'ok');
  const valueEl = outOfUse ? <span className="kv-pt__never">invalid</span>
    : loading ? <span className="kv-pt__never" aria-label="loading">…</span>
    : neverRead ? <span className="kv-pt__never">never read</span>
    : <span className="kv-pt__value">{fmt(value, precision, stateText)}</span>;
  const unitEl = !neverRead && !loading && !outOfUse && unit && !stateText ? <span className="kv-pt__unit">{unit}</span> : null;
  const shownOutcome = outcome || (pending ? 'pending' : null);
  const meta = (
    <>
      {!neverRead && !loading && !outOfUse ? <QualityTag quality={quality} /> : null}
      {!live ? <span className="kv-pt__age kv-pt__notlive"><Icon name="circle-pause" size={12} />not live · {age || 'age unknown'}</span>
        : showAge ? <span className="kv-pt__age"><Icon name="clock" size={12} /> {age}</span> : null}
      {ctlShown ? <ControlBadge {...control} /> : null}
      {outOfUse ? <span className="kv-tag kv-tone--warn"><Icon name="ban" size={12} />Taken out of use<span className="kv-ctl__until">· review {outOfUse.review}</span></span> : null}
      {manual ? <span className="kv-tag kv-tone--quiet"><Icon name="pencil" size={12} />Entered by {manual.by}<span className="kv-ctl__until">· {manual.at}</span></span> : null}
      {marks.map((m) => <span key={m.word} className="kv-tag kv-tone--quiet"><Icon name={m.icon || 'info'} size={12} />{m.word}</span>)}
      {shownOutcome ? <OutcomeTag outcome={shownOutcome} level={outcomeLevel} detail={outcomeDetail} /> : null}
    </>
  );
  const cls = cx('kv-pt', 'kv-pt--' + size, !live && 'kv-pt--notlive', onOpen && 'kv-pt--button');
  const label = [name, outOfUse ? 'invalid, taken out of use' : loading ? 'loading' : neverRead ? 'never read' : fmt(value, precision, stateText), !neverRead && !stateText ? unit : '', !live ? 'not live' : ''].filter(Boolean).join(' ');
  const Tag = onOpen ? 'button' : size === 'cell' ? 'span' : 'div';
  const btn = onOpen ? { type: 'button', onClick: onOpen, 'aria-label': `${label}. Why is this value?`, title: 'Why is this value' } : {};
  if (size === 'cell') return <Tag className={cls} {...btn}><span>{valueEl}{unitEl}</span>{meta}</Tag>;
  return (
    <Tag className={cls} role={onOpen ? undefined : 'group'} aria-label={onOpen ? btn['aria-label'] : name} {...(onOpen ? { type: 'button', onClick: onOpen, title: 'Why is this value' } : {})}>
      {name ? <span className="kv-pt__name">{name}</span> : null}
      <span className="kv-pt__val">{valueEl}{unitEl}</span>
      <span className="kv-pt__meta">{meta}</span>
    </Tag>
  );
}

// Floor-plan marker: value always printed; band shown by border colour AND an arrow glyph.
export function FloorPlanMarker({ value, unit, precision = 1, band = 'in', label, stale = false, age }) {
  const icon = band === 'cold' ? 'down' : band === 'warm' ? 'up' : 'shape-dot';
  const words = { cold: 'below band', in: 'in band', warm: 'above band' };
  return (
    <span className={cx('kv-mk', stale ? 'kv-mk--stale' : 'kv-mk--' + band)} title={`${label || ''} ${stale ? 'not live, ' + age : words[band]}`.trim()}>
      <Icon name={stale ? 'clock' : icon} size={12} />
      {fmt(value, precision)}{unit ? <span aria-hidden="true">{unit}</span> : null}
      {label ? <span className="kv-mk__label">{label}</span> : null}
      {stale && age ? <span className="kv-mk__label">{age}</span> : null}
      <span className="kv-sr">{stale ? 'not live' : words[band]}</span>
    </span>
  );
}
