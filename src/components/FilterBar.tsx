import { NO_FILTERS, countActive, type Filters } from "../filters";

interface Props {
  filters: Filters;
  /** Every branch in use. */
  branches: string[];
  onChange: (filters: Filters) => void;
}

export function FilterBar({ filters, branches, onChange }: Props) {
  const set = (change: Partial<Filters>) => onChange({ ...filters, ...change });

  return (
    <div className="filter-bar" role="group" aria-label="More filters">
      <span title="Sessions that were in use at any time in this period">
        <label>
          Active from
          <input
            type="date"
            value={filters.from}
            max={filters.to || undefined}
            onChange={(e) => set({ from: e.target.value })}
          />
        </label>
        <label>
          to
          <input
            type="date"
            value={filters.to}
            min={filters.from || undefined}
            onChange={(e) => set({ to: e.target.value })}
          />
        </label>
      </span>
      <label>
        Branch
        <select value={filters.branch} onChange={(e) => set({ branch: e.target.value })}>
          <option value="">Any</option>
          {branches.map((b) => (
            <option key={b}>{b}</option>
          ))}
        </select>
      </label>
      <label
        className="file-filter"
        title="Part of a path, or a full path to one file or folder. Changes made by shell commands aren't known."
      >
        Changed file
        <input
          type="text"
          placeholder="main.c or E:\project\src"
          value={filters.file}
          onChange={(e) => set({ file: e.target.value })}
        />
      </label>
      <button disabled={countActive(filters) === 0} onClick={() => onChange(NO_FILTERS)}>
        Clear
      </button>
    </div>
  );
}
