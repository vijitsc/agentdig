import assert from "node:assert/strict";
import { test } from "node:test";
import { splitPath } from "../src/paths.ts";

test("splits a path into folder and name", () => {
  assert.deepEqual(splitPath("E:\\code\\main.c"), ["E:\\code", "main.c"]);
  assert.deepEqual(splitPath("/home/me/main.c"), ["/home/me", "main.c"]);
  assert.deepEqual(splitPath("main.c"), ["", "main.c"]);
});
