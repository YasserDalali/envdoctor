<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/header.png">
  <img src="docs/readme/light/header.png" width="100%" alt="envdoctor: Find missing and unused JS/TS env vars">
</picture>
</div>

Find environment variables your code reads but your env example file never
mentions, and variables listed there that nothing reads.

## demo

<table>
  <tr>
    <td><img src="docs/readme/demo.gif" width="100%" alt="envdoctor scans a TypeScript project and reports one missing variable, one unused variable, and one dynamic access."></td>
  </tr>
</table>

[Demo project](docs/readme/demo)

<details>
<summary>Sample output</summary>

```console
$ envdoctor
envdoctor 0.1.0

root        .
env file    .env.example (auto-detected)
scanned     42 JS/TS files

MISSING (2)  used in code, not in .env.example
  STRIPE_SECRET_KEY
    src/payments.ts:14
  REDIS_URL
    src/cache.ts:3

UNUSED (1)  in .env.example, never used in code
  LEGACY_FLAG  (.env.example:22)

DYNAMIC (1)  cannot be verified
  src/flags.ts:8  name  (computed key, not a string literal)

2 missing environment variables. Add them to .env.example.
```

</details>

## why

You add `process.env.STRIPE_KEY` to the code. It works on your laptop because
your local `.env` has it. Nobody adds it to the env example file, so nobody adds
it to the deploy environment either. The app boots, the first payment throws
`undefined is not a string`, and you find out from a customer.

envdoctor compares the names your code reads with the names your env example
file declares, and prints the difference before you deploy.

## install

From source:

```console
cargo install --path .
```

A release binary, no install step:

```console
cargo build --release
./target/release/envdoctor .
```

The release binary is 1.9 MiB on Linux x86_64 (`opt-level = "z"`, LTO, stripped).

## usage

```console
envdoctor [PATH] [OPTIONS]
```

| Option | What it does |
| --- | --- |
| `PATH` | Directory to scan. Defaults to `.`. |
| `-e, --env-file <PATH>` | Use this env file instead of auto-detection. |
| `--config <PATH>` | Config file to read. Defaults to `envdoctor.config.json`. |
| `--no-config` | Ignore the config file even if it exists. |
| `--json` | Print the report as JSON. |
| `-h, --help` | Show the help. |
| `-V, --version` | Show the version. |

Examples:

```console
envdoctor                     # scan the current directory
envdoctor ./apps/web          # scan one package
envdoctor --env-file .env.test  # compare against a different file
envdoctor --json > report.json  # machine readable output
```

### the env file

envdoctor looks for the first of these that exists, in this order:

`.env.example`, `.env.sample`, `.env.template`, `.env.dist`, `env.example`,
`.env.local.example`, `.env.development.example`

When more than one exists it uses the first in that list and says which one it
used, plus the others it found. `--env-file` or the config file overrides the
choice.

### the three lists

**MISSING** - used in code, not declared in the env example file. This is the
list that breaks a deploy. Every entry carries the `file:line` where it is used.

**UNUSED** - declared in the env example file, never used in code. Usually a
variable someone removed, or a typo in the code.

**DYNAMIC** - an access envdoctor cannot resolve without running the code, such
as `process.env[name]` or `Object.keys(process.env)`. It lists the location and
the expression so you can check it by hand. It never guesses a name.

### exit codes

| Code | Meaning |
| --- | --- |
| 0 | Nothing missing. UNUSED and DYNAMIC do not fail the run. |
| 1 | MISSING is not empty. |
| 2 | Bad input: no env file, unreadable path, broken config. |

## what counts as a use

- `process.env.STRIPE_KEY`
- `process.env["STRIPE_KEY"]`
- `import.meta.env.VITE_MODE`
- `const { API_URL, PORT = 3000 } = process.env`
- `const { VITE_A } = import.meta.env`

Files are parsed with the [oxc](https://oxc.rs) parser, the same Rust parser
used by oxlint, not with regular expressions. So `process.env.FOO` inside a
comment, a string or a type does not count, and minified code is read correctly.

Scanned files: `.js`, `.jsx`, `.ts`, `.tsx`, `.mjs`, `.cjs`, `.mts`, `.cts`.

Skipped: `.gitignore` rules (also outside a git repo), plus `node_modules`,
`dist`, `build`, `.next` and `.git`. Directories are skipped during the walk,
so their contents are never opened.

## config file

Optional. Put `envdoctor.config.json` in the directory you run from:

```json
{
  "envFile": ".env.sample",
  "root": ".",
  "ignore": ["fixtures", "src/generated"]
}
```

Every key is optional. `--env-file` beats `envFile`, and the CLI `PATH` beats
`root`. `ignore` entries are directory names or path prefixes, not globs.

## CI

Fail the build when a variable is used but not declared:

```yaml
name: env doctor
on: [push, pull_request]
jobs:
  envdoctor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: cargo install envdoctor
      - run: envdoctor
```

Or keep the report without failing the build:

```yaml
      - run: envdoctor || true
```

## limits

These are the honest ones.

- **Dynamic access is not resolved.** `process.env[key]`, `process.env[`PREFIX_${x}`]`
  and `Object.keys(process.env)` end up in DYNAMIC, never in MISSING. A variable
  read only that way can still be missing at deploy time.
- **The whole object passed around is not followed.** `const env = process.env`
  then `env.STRIPE_KEY` is reported as one DYNAMIC entry, not as a use of
  `STRIPE_KEY`.
- **One example file per run.** If a repo keeps separate examples per package,
  run envdoctor once per package or point `--env-file` at each one.
- **Names only.** Values are never read or compared, so a key declared with an
  empty value still counts as declared.
- **`process.env` only, in these two shapes.** `globalThis.process.env.X` and a
  renamed import such as `import { env } from "process"` are not matched.
- **Rest destructuring** (`const { A, ...rest } = process.env`) reports A and one
  DYNAMIC entry for `rest`.
- **Ignore entries are prefixes or names**, not full globs.
- **Unparseable files** print a warning and their results may be incomplete.
  A file that fails to parse is never silently dropped.

## speed

Measured on this machine, single threaded, release build:

| What | Time |
| --- | --- |
| `envdoctor --help` (40 runs) | 0.6 ms median |
| 3,000 files / 21 MB scanned (7 runs) | 44 ms median |
| 2 file project (25 runs) | 1.1 ms median |

The speed comes from the parser and from reading each file once, not from
tricky code.

## tests

```console
cargo test
```

39 unit tests cover each detection form, the ignore rules, the multiple example
file case, config parsing, the JSON shape and the exit code logic.

## license

MIT. See [LICENSE](LICENSE).

<!-- generated by scripts/build.py from readme.json. Edit the JSON, then run: python3 scripts/build.py -->
