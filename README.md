<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/header.png"/><img src="docs/readme/light/header.png" width="100%" alt="Catch the env var your example file never declares."/></picture>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/demo-dark.gif"/>
  <img src="docs/readme/demo-light.gif" width="100%" alt="envdoctor scans a TypeScript project and reports one missing variable, one unused variable, and one dynamic access."/>
</picture>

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

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/s01.png"/><img src="docs/readme/light/s01.png" width="100%" alt="01 what it makes"/></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/lists.png"/><img src="docs/readme/light/lists.png" width="100%" alt="The three lists: MISSING, UNUSED and DYNAMIC"/></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/s02.png"/><img src="docs/readme/light/s02.png" width="100%" alt="02 the options"/></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/options.png"/><img src="docs/readme/light/options.png" width="100%" alt="Flags, env file order and exit codes"/></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/s03.png"/><img src="docs/readme/light/s03.png" width="100%" alt="03 how it reads"/></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/reads.png"/><img src="docs/readme/light/reads.png" width="100%" alt="What counts as a use, the parser, and what is skipped"/></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/s04.png"/><img src="docs/readme/light/s04.png" width="100%" alt="04 commands"/></picture>
Install and build from a clone:

```bash
# install the CLI
cargo install --path .

# build the release binary
cargo build --release

# run the release binary on the current directory
./target/release/envdoctor .
```

Run it:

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

Optional envdoctor.config.json, in the directory you run from:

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
# or set "emptyKeys": "warn" in envdoctor.config.json
envdoctor --empty warn
```

In CI, fail the build when a name is used but not declared:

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

## How it compares

The tools people already use here answer a different question. Every cell below comes from that project's own docs or repo, checked 11 Dec 2026.

| Tool | What it checks | Compares code to the example file | File and line | Fails CI | Language | Install |
| --- | --- | --- | --- | --- | --- | --- |
| envdoctor | Code against the env example, empty values, dynamic lookups | Yes, it is the whole job | Yes | Exit 1 on MISSING | Rust | npm, cargo |
| [dotenv-linter](https://github.com/dotenv-linter/dotenv-linter) | The env files: duplicates, order, quoting, spacing | No | Yes | Yes | Rust | cargo, brew, script |
| [dotenv-safe](https://github.com/motdotla/dotenv-safe) | Every sample key present after load | No | No | Only if it throws | JavaScript | npm |
| [sync-dotenv](https://github.com/luqmanoop/sync-dotenv) | Keys in `.env` missing from `.env.example` | No | No | No, it writes them | JavaScript | npm |
| [varlock](https://github.com/dmno-dev/varlock) | Values against a schema: types, required, leaks | No | No | Yes | TypeScript | npm, brew |
| [t3-env](https://github.com/t3-oss/t3-env) | Values against a TypeScript schema | No | No | No, it throws at boot | TypeScript | npm |

What none of the others do is read your code. They lint an env file, or validate values against a schema you keep by hand. envdoctor starts from the code and tells you the example file is behind.

The other direction matters too. dotenv-linter catches problems inside the env file that envdoctor never looks at, such as ordering, quoting and duplicates, and varlock and t3-env check value types, which envdoctor does not do at all. Run one of those next to it if you need that.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/s05.png"/><img src="docs/readme/light/s05.png" width="100%" alt="05 the numbers"/></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/numbers.png"/><img src="docs/readme/light/numbers.png" width="100%" alt="Measured times, tests and binary size"/></picture>

<img src="docs/readme/cto.png" width="100%" alt="For teams: put the env check in CI, before a missing key reaches production"/>

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/readme/dark/footer.png"/><img src="docs/readme/light/footer.png" width="100%" alt="Status: 0.1.0"/></picture>

MIT licensed. See [LICENSE](LICENSE).

<!-- generated by scripts/build.py from readme.json. Edit the JSON, then run: python3 scripts/build.py -->
