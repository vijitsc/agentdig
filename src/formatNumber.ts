// Not in the format of the user's region, such as lakh and crore in India: AI
// tools and price lists count tokens in K, M and B everywhere.
const full = new Intl.NumberFormat("en-US");
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });

export const fullNumber = (n: number) => full.format(n);
export const compactNumber = (n: number) => compact.format(n);
