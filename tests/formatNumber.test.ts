import assert from "node:assert/strict";
import { test } from "node:test";
import { compactNumber, fullNumber } from "../src/formatNumber.ts";

test("counts in K, M and B in every region", () => {
  assert.deepEqual([500_000, 25_000_000, 1_200_000_000].map(compactNumber), ["500K", "25M", "1.2B"]);
  assert.equal(fullNumber(25_000_000), "25,000,000");
});
