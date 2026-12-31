const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
const date = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });

const day = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "2-digit" });

/** Short enough for a narrow column. */
export const formatDay = (ms: number) => day.format(ms);

export function formatTime(ms: number): string {
  const then = new Date(ms);
  const yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);

  let day = date.format(then);
  if (then.toDateString() === new Date().toDateString()) day = "Today";
  else if (then.toDateString() === yesterday.toDateString()) day = "Yesterday";
  return `${day}, ${time.format(then)}`;
}
