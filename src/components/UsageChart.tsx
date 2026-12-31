import { useState, type KeyboardEvent } from "react";
import { compactNumber, fullNumber } from "../formatNumber";
import type { SourceInfo } from "../api";
import { axis, type Bucket } from "../usage";

interface Props {
  title: string;
  buckets: Bucket[];
  sources: SourceInfo[];
}

const AXIS_LABELS = 8;

/** Columns stacked by tool. The same numbers are available as a table. */
export function UsageChart({ title, buckets, sources }: Props) {
  const [active, setActive] = useState<number | null>(null);
  const { top, step } = axis(Math.max(...buckets.map((b) => b.total)));
  const ticks = Array.from({ length: Math.round(top / step) + 1 }, (_, i) => i * step);
  const labelEvery = Math.ceil(buckets.length / AXIS_LABELS);
  const shown = active === null ? undefined : buckets[active];

  const onKeyDown = (e: KeyboardEvent) => {
    const move = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!move) return;
    e.preventDefault();
    const next = (active ?? (move > 0 ? -1 : buckets.length)) + move;
    setActive(Math.min(Math.max(next, 0), buckets.length - 1));
  };

  return (
    <div className="chart">
      {sources.length > 1 && (
        <ul className="legend">
          {sources.map((s) => (
            <li key={s.id}>
              <span className={`swatch fill-${s.id}`} />
              {s.label}
            </li>
          ))}
        </ul>
      )}
      <div
        className="plot"
        role="group"
        aria-label={`${title}. Use the left and right arrow keys to read each column.`}
        tabIndex={0}
        onKeyDown={onKeyDown}
        onBlur={() => setActive(null)}
        onPointerLeave={() => setActive(null)}
      >
        {ticks.map((t) => (
          <div key={t} className="tick" style={{ bottom: `${(t / top) * 100}%` }}>
            <span>{top >= 10_000 ? compactNumber(t) : fullNumber(t)}</span>
          </div>
        ))}
        <div className="columns">
          {buckets.map((b, i) => (
            <div
              key={b.key}
              className="column"
              data-active={active === i || undefined}
              onPointerEnter={() => setActive(i)}
            >
              <div className="stack" style={{ height: `${(b.total / top) * 100}%` }}>
                {/* The first tool is at the bottom. */}
                {[...sources].reverse().map(
                  (s) =>
                    b.bySource[s.id] > 0 && (
                      <div
                        key={s.id}
                        className={`fill-${s.id}`}
                        style={{ flexGrow: b.bySource[s.id] }}
                      />
                    ),
                )}
              </div>
              {i % labelEvery === 0 && <span className="column-label">{b.label}</span>}
            </div>
          ))}
        </div>
        {shown && active !== null && (
          <div
            className="tooltip"
            role="status"
            style={
              active < buckets.length / 2
                ? { left: `${((active + 1) / buckets.length) * 100}%` }
                : { right: `${(1 - active / buckets.length) * 100}%` }
            }
          >
            <p>{shown.name}</p>
            {sources.map((s) => (
              <p key={s.id}>
                <span className={`line-key fill-${s.id}`} />
                <strong>{fullNumber(shown.bySource[s.id])}</strong> {s.label}
              </p>
            ))}
            {sources.length > 1 && (
              <p>
                <strong>{fullNumber(shown.total)}</strong> in total
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
