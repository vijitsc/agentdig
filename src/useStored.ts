import { useState } from "react";

/** State that is remembered between launches. Values no longer valid are ignored. */
export function useStored<T extends string>(key: string, initial: T, valid: readonly T[]) {
  const [value, setValue] = useState<T>(
    () => valid.find((v) => v === localStorage.getItem(key)) ?? initial,
  );
  const store = (next: T) => {
    localStorage.setItem(key, next);
    setValue(next);
  };
  return [value, store] as const;
}
