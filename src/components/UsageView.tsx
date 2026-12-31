import { useEffect, useMemo, useState } from "react";
import { compactNumber, fullNumber } from "../formatNumber";
import { readUsage, type SessionList, type UsageRow } from "../api";
import { keyOf } from "../keyOf";
import {
  MEASURES,
  PERIODS,
  buckets,
  byModel,
  sourceOf,
  startOf,
  topProjects,
  total,
  withoutTokens,
  type Measure,
  type Period,
} from "../usage";
import { useStored } from "../useStored";
import { UsageChart } from "./UsageChart";

const ALL = "all";
const TOP_PROJECTS = 10;

const short = (n: number) => (n < 10_000 ? fullNumber(n) : compactNumber(n));

export function UsageView({ data, onClose }: { data: SessionList | null; onClose: () => void }) {
  const [rows, setRows] = useState<UsageRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [period, setPeriod] = useStored<Period>(
    "usagePeriod",
    "30",
    PERIODS.map((p) => p.id),
  );
  const [measure, setMeasure] = useStored<Measure>(
    "usageMeasure",
    "prompts",
    MEASURES.map((m) => m.id),
  );
  const [source, setSource] = useState(ALL);
  const [asTable, setAsTable] = useState(false);

  useEffect(() => {
    if (!data) return;
    let stale = false;
    readUsage().then(
      (r) => {
        if (stale) return;
        setRows(r);
        setError(null);
      },
      (e) => {
        if (!stale) setError(String(e));
      },
    );
    return () => {
      stale = true;
    };
  }, [data]);

  const allSources = data?.sources ?? [];
  const sources = source === ALL ? allSources : allSources.filter((s) => s.id === source);
  const sessions = useMemo(() => new Map(data?.sessions.map((s) => [keyOf(s), s])), [data]);
  const today = new Date();
  const start = startOf(period, today);
  const selected = (rows ?? []).filter(
    (r) => r.day >= start && (source === ALL || sourceOf(r) === source),
  );

  const measureLabel = MEASURES.find((m) => m.id === measure)?.label ?? "";
  const columns = buckets(
    selected,
    period,
    measure,
    sources.map((s) => s.id),
    today,
  );
  const projects = topProjects(selected, sessions, measure, TOP_PROJECTS);
  const largest = Math.max(...projects.map((p) => p.value));
  const models = byModel(selected);
  const input = total(selected, "input");
  const cached = selected.reduce((sum, r) => sum + r.cacheRead, 0);
  const missing = withoutTokens(selected);
  const per = period === "year" || period === "all" ? "month" : "day";
  const title = `${measureLabel} per ${per}`;

  return (
    <div className="usage">
      <header>
        <button onClick={onClose}>← Sessions</button>
        <select
          aria-label="Period"
          value={period}
          onChange={(e) => setPeriod(e.target.value as Period)}
        >
          {PERIODS.map((p) => (
            <option key={p.id} value={p.id}>
              {p.label}
            </option>
          ))}
        </select>
        <select aria-label="Tool" value={source} onChange={(e) => setSource(e.target.value)}>
          <option value={ALL}>All tools</option>
          {allSources.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </select>
      </header>

      <main>
        {error && <p role="alert">Could not read usage: {error}</p>}
        {!rows && !error && <p className="empty">Reading sessions…</p>}
        {rows && (
          <>
            <div className="tiles" role="group" aria-label="Show">
              {MEASURES.map((m) => {
                const value = total(selected, m.id);
                return (
                  <button
                    key={m.id}
                    aria-pressed={measure === m.id}
                    title={fullNumber(value)}
                    onClick={() => setMeasure(m.id)}
                  >
                    <span>{m.label}</span>
                    <strong>{short(value)}</strong>
                    <span>
                      {m.id === "input" && input > 0
                        ? `${Math.round((cached / input) * 100)}% read from cache`
                        : "\u00a0"}
                    </span>
                  </button>
                );
              })}
            </div>

            {selected.length === 0 ? (
              <p className="empty">Nothing in this period.</p>
            ) : (
              <>
                <section>
                  <div className="section-head">
                    <h2>{title}</h2>
                    <button onClick={() => setAsTable(!asTable)}>
                      {asTable ? "Show as chart" : "Show as table"}
                    </button>
                  </div>
                  {asTable ? (
                    <table>
                      <thead>
                        <tr>
                          <th>{per === "day" ? "Day" : "Month"}</th>
                          {sources.map((s) => (
                            <th key={s.id}>{s.label}</th>
                          ))}
                          {sources.length > 1 && <th>Total</th>}
                        </tr>
                      </thead>
                      <tbody>
                        {[...columns].reverse().map((b) => (
                          <tr key={b.key}>
                            <td>{b.name}</td>
                            {sources.map((s) => (
                              <td key={s.id}>{fullNumber(b.bySource[s.id])}</td>
                            ))}
                            {sources.length > 1 && <td>{fullNumber(b.total)}</td>}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  ) : (
                    <UsageChart title={title} buckets={columns} sources={sources} />
                  )}
                </section>

                {projects.length > 0 && (
                  <section>
                    <h2>{measureLabel} by project</h2>
                    <ul className="bars">
                      {projects.map((p) => (
                        <li key={p.key} title={`${p.label}: ${fullNumber(p.value)}`}>
                          <span className="bar-label">{p.label}</span>
                          <span className="bar-track">
                            <span
                              className="bar"
                              data-rest={p.key === "other" || undefined}
                              style={{ width: `${(p.value / largest) * 85}%` }}
                            />
                            {short(p.value)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </section>
                )}

                {models.length > 0 && (
                  <section>
                    <h2>Tokens by model</h2>
                    <table>
                      <thead>
                        <tr>
                          <th>Model</th>
                          <th>Requests</th>
                          <th>Input</th>
                          <th>Of which from cache</th>
                          <th>Output</th>
                        </tr>
                      </thead>
                      <tbody>
                        {models.map((m) => (
                          <tr key={m.model}>
                            <td>{m.model}</td>
                            <td>{fullNumber(m.requests)}</td>
                            <td>{fullNumber(m.input)}</td>
                            <td>{fullNumber(m.cacheRead)}</td>
                            <td>{fullNumber(m.output)}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </section>
                )}
              </>
            )}
            <p className="hint">
              {missing > 0 &&
                `Token counts are missing for ${missing} of these sessions, mostly because the tool deleted the conversation. `}
              Counts come from the session files on this computer and may differ from what your
              provider reports.
            </p>
          </>
        )}
      </main>
    </div>
  );
}
