#!/usr/bin/env node
// envdoctor in JavaScript: the same scan, the same report, for the benchmark.
//
// The Rust tool parses every file with oxc. This one parses with the TypeScript
// compiler, which is the parser a JS tool would use, so both sides do the same
// work: walk the tree, read each file once, parse it, visit the syntax tree.
//
//   node bench/js/envdoctor.mjs <path> [--env-file <path>] [--json]
import { readFileSync, readdirSync, statSync, existsSync } from "node:fs";
import { join, relative, sep, extname, dirname } from "node:path";
import ignore from "ignore";

// The parser is loaded on demand: --help and a bad path never pay for it.
let ts = null;
const loadParser = async () => {
  if (!ts) ts = (await import("typescript")).default;
  return ts;
};

const VERSION = "0.1.0";
const SKIP_DIRS = new Set(["node_modules", "dist", "build", ".next", ".git"]);
const SOURCE_EXTS = new Set([".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".mts", ".cts"]);
const CANDIDATES = [
  ".env.example", ".env.sample", ".env.template", ".env.dist",
  "env.example", ".env.local.example", ".env.development.example",
];

function parseArgs(argv) {
  const out = { path: ".", envFile: null, config: "envdoctor.config.json", noConfig: false, json: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--json") out.json = true;
    else if (arg === "--no-config") out.noConfig = true;
    else if (arg === "--help" || arg === "-h") out.help = true;
    else if (arg === "--version" || arg === "-V") out.version = true;
    else if (arg === "--env-file" || arg === "-e") out.envFile = argv[++i];
    else if (arg.startsWith("--env-file=")) out.envFile = arg.slice(11);
    else if (arg === "--config") out.config = argv[++i];
    else out.path = arg;
  }
  return out;
}

function loadConfig(path) {
  if (!existsSync(path)) return {};
  const text = readFileSync(path, "utf8");
  try {
    return JSON.parse(text);
  } catch (err) {
    throw new Error(`invalid JSON in \`${path}\`: ${err.message}`);
  }
}

function detectEnvFile(root) {
  const found = CANDIDATES.filter((name) => {
    try {
      return statSync(join(root, name)).isFile();
    } catch {
      return false;
    }
  });
  if (found.length === 0) return null;
  return { name: found[0], path: join(root, found[0]), others: found.slice(1) };
}

function parseEnvFile(text) {
  const entries = [];
  const seen = new Set();
  text.split("\n").forEach((raw, index) => {
    const line = index + 1;
    const trimmed = raw.trim();
    if (trimmed === "" || trimmed.startsWith("#")) return;
    let body = trimmed;
    if (body.startsWith("export ")) body = body.slice(7).trimStart();
    else if (body.startsWith("export\t")) body = body.slice(7).trimStart();
    const eq = body.indexOf("=");
    if (eq < 0) return;
    const name = body.slice(0, eq).trim();
    if (name === "" || !/^[A-Za-z0-9_.-]+$/.test(name)) return;
    if (seen.has(name)) return;
    seen.add(name);
    entries.push({ name, line });
  });
  return entries;
}

// ---------------------------------------------------------------- walk
function sourceFiles(root, patterns) {
  const files = [];
  const warnings = [];
  const ig = ignore();
  // gitignore files from the root down, as the `ignore` crate reads them
  const gitignores = [".gitignore", ".git/info/exclude"];
  for (const name of gitignores) {
    const path = join(root, name);
    if (existsSync(path)) ig.add(readFileSync(path, "utf8"));
  }
  if (patterns.length) ig.add(patterns);

  const walk = (dir) => {
    let items;
    try {
      items = readdirSync(dir, { withFileTypes: true });
    } catch (err) {
      warnings.push(`cannot walk \`${dir}\`: ${err.message}`);
      return;
    }
    for (const item of items) {
      const path = join(dir, item.name);
      const rel = relative(root, path).split(sep).join("/");
      if (item.isDirectory()) {
        if (SKIP_DIRS.has(item.name)) continue;
        if (rel && ig.ignores(rel)) continue;
        walk(path);
      } else if (item.isFile() && SOURCE_EXTS.has(extname(item.name).toLowerCase())) {
        if (rel && ig.ignores(rel)) continue;
        files.push(path);
      }
    }
  };
  walk(root);
  files.sort();
  return { files, warnings };
}

// ---------------------------------------------------------------- scan
function scanSource(file, source) {
  const kind = file.endsWith(".tsx") ? ts.ScriptKind.TSX
    : file.endsWith(".jsx") ? ts.ScriptKind.JSX
    : file.endsWith(".js") || file.endsWith(".mjs") || file.endsWith(".cjs") ? ts.ScriptKind.JS
    : ts.ScriptKind.TS;
  const sf = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, false, kind);
  const env = [];
  const dynamic = [];
  const done = new Set();
  const lineOf = (pos) => sf.getLineAndCharacterOfPosition(pos).line + 1;
  const textOf = (node) => source.slice(node.getStart(sf), node.getEnd()).trim();

  const isEnvObject = (node) => {
    if (!ts.isPropertyAccessExpression(node)) return false;
    if (node.name.text !== "env") return false;
    const target = node.expression;
    if (ts.isIdentifier(target)) return target.text === "process";
    return target.kind === ts.SyntaxKind.MetaProperty
      && target.keywordToken === ts.SyntaxKind.ImportKeyword;
  };
  const isEnvValue = (node) => {
    let current = node;
    for (;;) {
      if (ts.isParenthesizedExpression(current)) current = current.expression;
      else if (ts.isPropertyAccessExpression(current)) return isEnvObject(current);
      else return false;
    }
  };
  const addEnv = (name, pos) => env.push({ file, line: lineOf(pos), name });
  const addDynamic = (pos, expression, reason) => dynamic.push({ file, line: lineOf(pos), expression, reason });

  const visit = (node) => {
    if (ts.isPropertyAccessExpression(node)) {
      if (isEnvObject(node)) {
        const key = node.getStart(sf);
        if (!done.has(key)) addDynamic(node.getStart(sf), textOf(node), "the whole env object is used");
      } else if (isEnvValue(node.expression)) {
        addEnv(node.name.text, node.getStart(sf));
        done.add(node.expression.getStart(sf));
      }
    } else if (ts.isElementAccessExpression(node)) {
      if (isEnvValue(node.expression)) {
        const arg = node.argumentExpression;
        if (arg && ts.isStringLiteral(arg)) addEnv(arg.text, node.getStart(sf));
        else addDynamic(node.getStart(sf), arg ? textOf(arg) : "", "computed key, not a string literal");
        done.add(node.expression.getStart(sf));
      }
    } else if (ts.isVariableDeclaration(node)) {
      if (ts.isObjectBindingPattern(node.name) && node.initializer && isEnvValue(node.initializer)) {
        for (const element of node.name.elements) {
          if (element.dotDotDotToken) continue;
          const key = element.propertyName ?? element.name;
          if (ts.isIdentifier(key)) addEnv(key.text, element.getStart(sf));
          else if (ts.isStringLiteral(key)) addEnv(key.text, element.getStart(sf));
        }
        if (node.name.elements.some((element) => element.dotDotDotToken)) {
          addDynamic(node.initializer.getStart(sf), "…rest", "rest destructuring");
        }
        done.add(node.initializer.getStart(sf));
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  const syntaxErrors = Array.isArray(sf.parseDiagnostics) ? sf.parseDiagnostics.length : 0;
  return { env, dynamic, syntaxErrors };
}

async function scanTree(root, patterns) {
  await loadParser();
  const { files, warnings } = sourceFiles(root, patterns);
  const result = { filesScanned: 0, env: [], dynamic: [], warnings };
  for (const path of files) {
    const file = relative(root, path).split(sep).join("/");
    let text;
    try {
      text = readFileSync(path, "utf8");
    } catch (err) {
      result.warnings.push(`${file}: cannot read (${err.message})`);
      continue;
    }
    const scan = scanSource(file, text);
    result.filesScanned++;
    if (scan.syntaxErrors > 0) {
      result.warnings.push(`${file}: ${scan.syntaxErrors} syntax error(s), results for this file may be incomplete`);
    }
    result.env.push(...scan.env);
    result.dynamic.push(...scan.dynamic);
  }
  return result;
}

// ---------------------------------------------------------------- report
function build(root, envPath, envSource, others, entries, scan) {
  const declared = new Set(entries.map((entry) => entry.name));
  const used = new Map();
  for (const hit of scan.env) {
    if (!used.has(hit.name)) used.set(hit.name, new Map());
    used.get(hit.name).set(`${hit.file}:${hit.line}`, { file: hit.file, line: hit.line });
  }
  const missing = [...used.keys()].sort().filter((name) => !declared.has(name)).map((name) => ({
    name,
    occurrences: [...used.get(name).values()].sort((a, b) =>
      a.file === b.file ? a.line - b.line : a.file < b.file ? -1 : 1),
  }));
  const unused = entries.filter((entry) => !used.has(entry.name)).map((entry) => ({ name: entry.name, line: entry.line }));
  const seen = new Set();
  const dynamic = [];
  for (const hit of scan.dynamic) {
    const key = `${hit.file}\u0000${hit.line}\u0000${hit.expression}`;
    if (seen.has(key)) continue;
    seen.add(key);
    dynamic.push({ file: hit.file, line: hit.line, expression: hit.expression, reason: hit.reason });
  }
  dynamic.sort((a, b) => (a.file === b.file ? a.line - b.line : a.file < b.file ? -1 : 1));
  return {
    root,
    env_file: relative(root, envPath).split(sep).join("/"),
    env_file_source: envSource,
    other_env_files: others,
    files_scanned: scan.filesScanned,
    missing,
    unused,
    dynamic,
    warnings: scan.warnings,
  };
}

function render(report) {
  const out = [];
  out.push(`envdoctor ${VERSION}`, "");
  out.push(`root        ${report.root}`);
  const source = report.env_file_source === "flag" ? "set with --env-file"
    : report.env_file_source === "config" ? "set in envdoctor.config.json" : "auto-detected";
  out.push(`env file    ${report.env_file} (${source})`);
  if (report.other_env_files.length) out.push(`also found  ${report.other_env_files.join(", ")} (not used)`);
  out.push(`scanned     ${report.files_scanned} JS/TS files`);
  out.push("", `MISSING (${report.missing.length})  used in code, not in ${report.env_file}`);
  if (report.missing.length === 0) out.push("  none");
  for (const variable of report.missing) {
    out.push(`  ${variable.name}`);
    for (const place of variable.occurrences) out.push(`    ${place.file}:${place.line}`);
  }
  out.push("", `UNUSED (${report.unused.length})  in ${report.env_file}, never used in code`);
  if (report.unused.length === 0) out.push("  none");
  for (const variable of report.unused) out.push(`  ${variable.name}  (${report.env_file}:${variable.line})`);
  out.push("", `DYNAMIC (${report.dynamic.length})  cannot be verified`);
  if (report.dynamic.length === 0) out.push("  none");
  for (const access of report.dynamic) out.push(`  ${access.file}:${access.line}  ${access.expression}  (${access.reason})`);
  for (const warning of report.warnings) out.push("", `warning: ${warning}`);
  if (report.warnings.length) out.push("");
  out.push("");
  if (report.missing.length === 0) out.push("No missing environment variables.");
  else if (report.missing.length === 1) out.push(`1 missing environment variable. Add it to ${report.env_file}.`);
  else out.push(`${report.missing.length} missing environment variables. Add them to ${report.env_file}.`);
  return out.join("\n") + "\n";
}

// ---------------------------------------------------------------- main
async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.help) {
    console.log(`envdoctor ${VERSION}\n\nUsage: envdoctor [PATH] [OPTIONS]\n\n  PATH  directory to scan, default .\n\nOptions:\n  -e, --env-file <PATH>  use this env file, skip detection\n      --config <PATH>    config file, default envdoctor.config.json\n      --no-config        ignore the config file\n      --json             print the report as JSON\n  -h, --help             show this help\n  -V, --version          show the version`);
    return 0;
  }
  if (args.version) {
    console.log(`envdoctor ${VERSION}`);
    return 0;
  }
  let cfg = {};
  if (!args.noConfig) {
    try {
      cfg = loadConfig(args.config);
    } catch (err) {
      console.error(`envdoctor: ${err.message}`);
      return 2;
    }
  }
  const root = args.path;
  try {
    if (!statSync(root).isDirectory()) throw new Error("not a directory");
  } catch {
    console.error(`envdoctor: \`${root}\` is not a directory`);
    return 2;
  }
  let envPath = null;
  let envSource = "auto";
  let others = [];
  if (args.envFile) {
    envPath = existsSync(args.envFile) ? args.envFile : join(root, args.envFile);
    envSource = "flag";
    const detected = detectEnvFile(root);
    if (detected) others = [detected.name, ...detected.others];
  } else if (cfg.envFile) {
    envPath = join(root, cfg.envFile);
    envSource = "config";
  } else {
    const detected = detectEnvFile(root);
    if (!detected) {
      console.error(`envdoctor: no env example file found under \`${root}\` (looked for ${CANDIDATES.join(", ")}). Pass --env-file <path> to point at yours.`);
      return 2;
    }
    envPath = detected.path;
    others = detected.others;
  }
  let envText;
  try {
    envText = readFileSync(envPath, "utf8");
  } catch (err) {
    console.error(`envdoctor: cannot read env file \`${envPath}\`: ${err.message}`);
    return 2;
  }
  const entries = parseEnvFile(envText);
  const scan = await scanTree(root, cfg.ignore ?? []);
  const report = build(root, envPath, envSource, others, entries, scan);
  process.stdout.write(args.json ? JSON.stringify(report, null, 2) + "\n" : render(report));
  return report.missing.length === 0 ? 0 : 1;
}

main().then((code) => { process.exitCode = code; });
