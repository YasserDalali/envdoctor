#!/usr/bin/env node
// Run the same commands against the Rust binary and the JavaScript port and
// print the median wall time of each. One process per run, so startup counts.
//
//   node bench/bench.mjs [--corpus bench/corpus] [--runs 7]
import { spawnSync } from "node:child_process";
import { existsSync, statSync, readdirSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const flag = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};
const corpus = flag("--corpus", "bench/corpus");
const runs = Number(flag("--runs", 7));
const rust = flag("--rust", "./target/release/envdoctor");
const js = flag("--js", "bench/js/envdoctor.mjs");

function timeOne(command, argv) {
  const start = process.hrtime.bigint();
  spawnSync(command, argv, { stdio: "ignore" });
  return Number(process.hrtime.bigint() - start) / 1e6;
}

function measure(label, command, argv, count) {
  for (let i = 0; i < Math.min(3, count); i++) timeOne(command, argv); // warm the page cache
  const times = [];
  for (let i = 0; i < count; i++) times.push(timeOne(command, argv));
  times.sort((a, b) => a - b);
  const median = times[Math.floor(times.length / 2)];
  return { label, median, min: times[0], runs: count };
}

const node = process.execPath;
const rows = [
  measure("--help", rust, ["--help"], 40),
  measure("--help", node, [js, "--help"], 40),
  measure("3,000 files", rust, [corpus, "--json"], runs),
  measure("3,000 files", node, [js, corpus, "--json"], runs),
  measure("2 files", rust, ["docs/readme/demo"], 25),
  measure("2 files", node, [js, "docs/readme/demo"], 25),
];

const fmt = (ms) => (ms >= 100 ? Math.round(ms) : Math.round(ms * 10) / 10);
for (const row of rows) {
  console.log(`${row.label.padEnd(12)} ${fmt(row.median).toString().padStart(7)} ms   (min ${fmt(row.min)} ms, ${row.runs} runs)`);
}

// size on disk
const size = (path) => {
  if (!existsSync(path)) return 0;
  const st = statSync(path);
  if (!st.isDirectory()) return st.size;
  return readdirSync(path, { withFileTypes: true }).reduce((sum, item) =>
    sum + size(join(path, item.name)), 0);
};
console.log(`\nrust binary   ${(size(rust) / 1048576).toFixed(2)} MiB`);
console.log(`node modules  ${(size("bench/js/node_modules") / 1048576).toFixed(1)} MiB (typescript + ignore), plus node itself`);
