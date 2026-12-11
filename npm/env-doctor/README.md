<img src="https://raw.githubusercontent.com/YasserDalali/envdoctor/main/docs/readme/light/header.png" width="100%" alt="Catch the env var your example file never declares.">

One command compares the names your code reads with the names the env example file declares, scans 3,000 files in 0.29 s, and exits 1 when a name is used but not declared.

## What it does

`process.env.STRIPE_KEY` works on your laptop, because your local `.env` has it. Nobody adds it to the env example file, so nobody adds it to the deploy environment. The app boots, the first payment throws, and a customer tells you. envdoctor prints the difference first.

It prints four lists:

- **MISSING**, used in code, not declared. The list that breaks a deploy. Every entry carries the file and the line where the name is read.
- **EMPTY**, declared with no value. It fails the run by default, and `--empty warn` keeps it a warning.
- **UNUSED**, declared, never read. A variable someone removed, or a name the code spells differently.
- **DYNAMIC**, cannot be verified. It prints the location and the expression, and never guesses a name.

## Sample output

```console
$ envdoctor
envdoctor 0.1.0

root        .
env file    .env.example (auto-detected)
scanned     3 JS/TS files

MISSING (2)  used in code, not in .env.example
  REDIS_URL
    src/cache.ts:1
  STRIPE_SECRET_KEY
    src/payments.ts:1

EMPTY (0)  declared with no value in .env.example
  none

UNUSED (2)  in .env.example, never used in code
  VITE_MODE  (.env.example:1)
  LEGACY_FLAG  (.env.example:2)

DYNAMIC (1)  cannot be verified
  src/flags.ts:2  name  (computed key, not a string literal)

2 missing environment variables. Add them to .env.example.
```

## Install

```bash
npm install -g @yasserdalali/env-doctor
```

Run it once without installing:

```bash
npx @yasserdalali/env-doctor
```

Prebuilt binaries ship for Linux x64, macOS Intel, macOS Apple silicon and Windows x64. Everywhere else, build from source:

```bash
cargo install envdoctor
```

## Usage

```bash
# scan the current directory
envdoctor

# scan one package
envdoctor ./apps/web

# compare against a different env file
envdoctor --env-file .env.test

# write the report as JSON
envdoctor --json > report.json
```

### Flags

- `PATH`: directory to scan, default `.`
- `-e, --env-file <PATH>`: use this env file, skip detection
- `--config <PATH>`: config file, default `envdoctor.config.json`
- `--no-config`: ignore the config file
- `--json`: print the report as JSON
- `-h, --help`: show the help
- `-V, --version`: show the version

### Env file order

`.env.example`, `.env.sample`, `.env.template`, `.env.dist`, `env.example`, `.env.local.example`, `.env.development.example`.

First match wins, and envdoctor names the file it used and the others it found. `--env-file` or the config key `envFile` overrides it.

### Exit codes

- `0`: nothing missing
- `1`: MISSING is not empty
- `2`: bad input, such as no env file, an unreadable path or a broken config

UNUSED and DYNAMIC never fail the run.

## Config file

Optional `envdoctor.config.json`, in the directory you run from:

```json
{
  "envFile": ".env.sample",
  "root": ".",
  "ignore": ["fixtures", "src/generated"],
  "emptyKeys": "fail"
}
```

A key declared with an empty value fails the run, the same as a missing one. Keep it a warning instead:

```bash
envdoctor --empty warn
```

Or set `"emptyKeys": "warn"` in `envdoctor.config.json`.

## In CI

Fail the build when a name is used but not declared:

```yaml
name: env doctor
on: [push, pull_request]
jobs:
  envdoctor:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: npm install -g env-doctor
      - run: envdoctor
```

Keep the report without failing the build:

```bash
envdoctor || true
```

## What counts as a use

```js
process.env.STRIPE_KEY
process.env["STRIPE_KEY"]
import.meta.env.VITE_MODE
const { API_URL, PORT = 3000 } = process.env
const { VITE_A } = import.meta.env
```

Parsed with oxc, the Rust parser oxlint uses, not with regular expressions. A name in a comment, a string or a type does not count.

Scanned: `.js`, `.jsx`, `.ts`, `.tsx`, `.mjs`, `.cjs`, `.mts`, `.cts`.

Skipped before they are opened: `.gitignore` rules even outside a repo, plus `node_modules`, `dist`, `build`, `.next` and `.git`.

## Numbers

Measured on a local machine, one process per run, against the same tool written in JavaScript:

- 3,000 files, 21 MB, 7 runs: 0.29 s, against 4.0 s in JavaScript
- 2 file project, 25 runs: 1.4 ms, against 0.48 s in JavaScript
- `envdoctor --help`, 40 runs: 1.0 ms, against 48 ms in JavaScript

The JavaScript port is the same tool: same walk, same report, TypeScript's compiler as the parser, and its output diffs clean against the Rust binary on the corpus. 39 unit tests. To reproduce, see the `bench/rust-vs-javascript` branch (`bench/make-corpus.py`, then `bench/bench.mjs`).

MIT licensed. See [LICENSE](https://github.com/YasserDalali/envdoctor/blob/main/LICENSE).

<img src="https://raw.githubusercontent.com/YasserDalali/envdoctor/main/docs/readme/light/footer.png" width="100%" alt="envdoctor 0.1.0, MIT, 71 tests.">
