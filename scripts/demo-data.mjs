// Creates invented sessions, for screenshots and for trying AgentDig safely:
//   node scripts/demo-data.mjs <new folder>
// It prints the environment variables that make AgentDig use them.
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.resolve(process.argv[2] ?? "");
if (!process.argv[2] || existsSync(root)) {
  console.error("Give the path of a folder that doesn't exist yet.");
  process.exit(1);
}
const project = (name) => path.join(root, name);
const write = (file, text) => {
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, text);
};

// The same numbers every time.
let seed = 7;
const random = (min, max) => {
  seed = (seed * 16807) % 2147483647;
  return min + (seed % (max - min + 1));
};
const uuid = () => {
  const hex = Array.from({ length: 32 }, () => random(0, 15).toString(16)).join("");
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})/, "$1-$2-$3-$4-");
};

/** What was said: strings are prompts, the rest are parts of replies. */
const say = (text) => ({ text });
const edit = (file, before, after) => ({ edit: file, before, after });
const shell = (command, output) => ({ shell: command, output });

const agent = (task, prompt, parts) => ({ agent: task, prompt, parts });

const FEATURED = [
  "The forecast sometimes shows yesterday's temperature after midnight. Can you find out why?",
  say("I'll look at how forecasts are cached first."),
  shell("rg -n \"cache\" src", "src/forecast.ts:14:  const cached = cache.get(city);\nsrc/forecast.ts:21:  cache.set(city, forecast);"),
  say(
    "The cache is keyed by city only, so a forecast fetched at 23:55 is still served after midnight.\n\n" +
      "| Fetched | Read | Shown |\n|---|---|---|\n| 23:55 | 23:58 | Today, correct |\n| 23:55 | 00:05 | **Yesterday** |\n\n" +
      "I'll add the local date to the key.",
  ),
  edit("src/forecast.ts", "  const cached = cache.get(city);", "  const cached = cache.get(cacheKey(city, today));"),
  edit("src/forecast.ts", "  cache.set(city, forecast);", "  cache.set(cacheKey(city, today), forecast);"),
  edit("test/forecast.test.ts", "", 'test("refreshes after midnight", () => {});'),
  shell("npm test", "14 passed, 0 failed"),
  say(
    "Fixed. The date is now part of the key:\n\n```ts\nfunction cacheKey(city: string, date: Date) {\n" +
      "  // Local date, so the cache turns over at the user's midnight.\n  return `${city}:${date.toLocaleDateString(\"sv\")}`;\n}\n```\n\n" +
      "All 14 tests pass, including a new one that crosses midnight.",
  ),
  "Great. Does this also cover users who travel to another time zone?",
  say("Yes. The date is taken from the device's clock, so the key changes with the **local** date wherever they are."),
];

/** As the edits leave it, so that its lines can be traced. */
const FORECAST = `import { cache } from "./cache";
import { cacheKey } from "./cacheKey";

export async function forecastFor(city: string, today = new Date()) {
  const cached = cache.get(cacheKey(city, today));
  if (cached) return cached;
  const forecast = await download(city);
  cache.set(cacheKey(city, today), forecast);
  return forecast;
}

export const hourlyRain = (forecast: Forecast) => forecast.hours.map((h) => h.rain);
`;

const chat = (prompt, reply, file, line = "new") => [
  prompt,
  ...(file ? [edit(file, "old", line)] : []),
  say(reply),
];

const SESSIONS = [
  ["claude", "weather-app", "fix/midnight-cache", 0, "Forecast shows yesterday after midnight", FEATURED],
  ["codex", "weather-app", "main", 1, "Add hourly rain chart", chat("Add a chart of hourly rain.", "Added the chart below the forecast.", "src/forecast.ts", "export const hourlyRain = (forecast: Forecast) => forecast.hours.map((h) => h.rain);")],
  ["claude", "recipe-box", "main", 1, "Import recipes from a web page", chat("Let me paste a link to import a recipe.", "The importer reads the page's recipe metadata.", "src/import.py")],
  ["claude", "home-lab", "main", 3, "Back up the photo server nightly", [
    "Set up a nightly backup.",
    agent("Compare backup tools", "Compare restic and Borg for a nightly backup of 200 GB of photos.", [
      shell("restic version && borg --version", "restic 0.18.0\nborg 1.4.1"),
      say("Both fit. **restic** can also copy to cloud storage, so it leaves more options open."),
    ]),
    edit("backup.sh", "", "restic backup /srv/photos"),
    say("The backup runs at 02:00 with restic and keeps seven copies."),
  ]],
  ["codex", "recipe-box", "feature/units", 4, "Convert cups to grams", chat("Convert volumes to weights.", "Conversions depend on the ingredient, so I added a table.", "src/units.py")],
  ["claude", "chess-clock", "main", 6, "Clock drifts in long games", chat("The clock is two seconds off after an hour.", "It now measures elapsed time instead of counting ticks.", "src/clock.rs")],
  ["claude", "weather-app", "main", 9, "Choose units per country", chat("Default to Fahrenheit in the US.", "Units now follow the region setting.", "src/units.ts")],
  ["codex", "chess-clock", "main", 12, "Add increment per move", chat("Support a five-second increment.", "Each move now adds the increment.", "src/clock.rs")],
  ["claude", "recipe-box", "main", 15, "Search ingredients I have at home", chat("Find recipes from what I have.", "Results are sorted by missing ingredients.", "src/search.py")],
  ["codex", "home-lab", "main", 19, "Explain this nginx configuration", chat("What does this configuration do?", "It forwards two host names to separate services.")],
  ["claude", "chess-clock", "main", 23, "Bigger buttons for small phones", chat("The buttons are hard to hit.", "They now fill each half of the screen.", "src/ui.rs")],
  ["claude", "home-lab", "main", 27, "Alert when a disk is nearly full", chat("Warn me before a disk fills up.", "You get a message at 85% and 95%.", "monitor.sh")],
];

const jsonl = (entries) => entries.map((e) => JSON.stringify(e)).join("\n") + "\n";
const labels = {};

for (const [tool, name, branch, daysAgo, title, parts] of SESSIONS) {
  const cwd = project(name);
  mkdirSync(cwd, { recursive: true });
  const id = uuid();
  let time = Date.now() - daysAgo * 86_400_000 - random(20, 90) * 60_000;
  const next = () => new Date((time += random(5, 60) * 1000)).toISOString();
  // More questions, so that the usage charts have something to show.
  const more = Array.from({ length: random(1, 9) }, () => chat("Anything else to check?", "No, that covers it."));
  const all = [...parts, ...(parts === FEATURED ? [] : more.flat())];

  if (tool === "claude") {
    let parentUuid = null;
    let entries = [{ type: "custom-title", customTitle: title, sessionId: id }];
    const add = (type, message, more) => {
      const entry = { type, uuid: uuid(), parentUuid, timestamp: next(), cwd, gitBranch: branch, sessionId: id, message, ...more };
      parentUuid = entry.uuid;
      entries.push(entry);
    };
    const reply = (block) =>
      add("assistant", {
        id: uuid(),
        model: "claude-opus-5-6",
        content: [block],
        usage: {
          input_tokens: random(5, 900),
          cache_read_input_tokens: random(9_000, 60_000),
          cache_creation_input_tokens: random(500, 6_000),
          output_tokens: random(150, 2_500),
        },
      });
    const addPart = (part) => {
      if (typeof part === "string") {
        add("user", { content: part });
      } else if (part.agent) {
        const [call, agentId] = [uuid(), uuid()];
        const input = { description: part.agent, prompt: part.prompt, subagent_type: "general-purpose" };
        reply({ type: "tool_use", id: call, name: "Agent", input });
        const main = entries;
        entries = [];
        [part.prompt, ...part.parts].forEach(addPart);
        const own = entries.map((e) => ({ ...e, isSidechain: true, agentId }));
        write(path.join(root, "claude", "projects", name, id, "subagents", `agent-${agentId}.jsonl`), jsonl(own));
        entries = main;
        const content = part.parts.at(-1).text;
        add("user", { content: [{ type: "tool_result", tool_use_id: call, content }] }, { toolUseResult: { agentId } });
      } else if (part.text) {
        reply({ type: "text", text: part.text });
      } else {
        const call = uuid();
        reply(
          part.edit
            ? { type: "tool_use", id: call, name: "Edit", input: { file_path: path.join(cwd, part.edit), old_string: part.before, new_string: part.after } }
            : { type: "tool_use", id: call, name: "Bash", input: { command: part.shell } },
        );
        add("user", { content: [{ type: "tool_result", tool_use_id: call, content: part.output ?? "Done" }] });
      }
    };
    all.forEach(addPart);
    write(path.join(root, "claude", "projects", name, `${id}.jsonl`), jsonl(entries));
  } else {
    const entries = [];
    const add = (type, payload) => entries.push({ timestamp: next(), type, payload });
    add("session_meta", { id, cwd, source: "cli", git: { branch } });
    add("turn_context", { cwd, model: "gpt-6.3-astra" });
    let total = 0;
    for (const part of all) {
      if (typeof part === "string") {
        add("response_item", { type: "message", role: "user", content: [{ type: "input_text", text: part }] });
        continue;
      }
      if (part.text) {
        add("response_item", { type: "message", role: "assistant", content: [{ type: "output_text", text: part.text }] });
      } else {
        const input = `*** Begin Patch\n*** Update File: ${part.edit}\n@@\n-${part.before}\n+${part.after}\n*** End Patch`;
        add("response_item", { type: "custom_tool_call", name: "apply_patch", call_id: `c${total}`, input });
        add("response_item", { type: "custom_tool_call_output", call_id: `c${total}`, output: `Success. Updated the following files:\nM ${part.edit}` });
      }
      const use = { input_tokens: random(12_000, 50_000), cached_input_tokens: random(6_000, 11_000), output_tokens: random(150, 2_500) };
      total += use.input_tokens + use.output_tokens;
      add("event_msg", { type: "token_count", info: { total_token_usage: { total_tokens: total }, last_token_usage: use } });
    }
    write(path.join(root, "codex", "sessions", `rollout-${id}.jsonl`), jsonl(entries));
    const index = path.join(root, "codex", "session_index.jsonl");
    writeFileSync(index, JSON.stringify({ id, thread_name: title }) + "\n", { flag: "a" });
  }
  if (parts === FEATURED) {
    labels[`claude:${id}`] = { favourite: true, title: null, tags: ["bug"], note: "The fix is in cacheKey()." };
  } else if (title.startsWith("Clock drifts")) {
    labels[`claude:${id}`] = { favourite: true, title: null, tags: ["bug", "timing"], note: "" };
  }
}

write(path.join(project("weather-app"), "src", "forecast.ts"), FORECAST);
write(path.join(root, "agentdig", "labels.json"), JSON.stringify(labels, null, 2));
// The daily task is shared by every copy of AgentDig, so the demo leaves it alone.
write(path.join(root, "agentdig", "settings.json"), JSON.stringify({ dailyArchive: false }));

console.log(`CLAUDE_CONFIG_DIR=${path.join(root, "claude")}
CODEX_HOME=${path.join(root, "codex")}
AGENTDIG_HOME=${path.join(root, "agentdig")}`);
