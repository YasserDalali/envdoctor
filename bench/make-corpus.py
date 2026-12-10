#!/usr/bin/env python3
"""Generate the benchmark corpus: 3,000 JS/TS files, about 21 MB.

Deterministic: same seed, same bytes. Every file carries the access forms the
scanner has to handle, plus ordinary code so the parse is realistic.

    python3 bench/make-corpus.py [--files 3000] [--target-bytes 22020096] [--out bench/corpus]
"""
import argparse
import random
from pathlib import Path

NAMES = [
    "API_URL", "DATABASE_URL", "STRIPE_SECRET_KEY", "STRIPE_WEBHOOK_SECRET",
    "REDIS_URL", "JWT_SECRET", "S3_BUCKET", "S3_REGION", "SENDGRID_KEY",
    "OPENAI_API_KEY", "PORT", "NODE_ENV", "LOG_LEVEL", "SENTRY_DSN",
    "SMTP_HOST", "SMTP_PORT", "GOOGLE_CLIENT_ID", "FEATURE_FLAGS",
]

VERBS = ["load", "save", "sync", "fetch", "render", "validate", "parse", "flush", "queue", "drain"]
NOUNS = ["account", "invoice", "session", "tenant", "record", "payload", "snapshot", "cursor", "batch", "event"]


def block(rnd, i, js=False):
    """One ordinary module body. js=True emits the same shape without type syntax,
    so a .js file in the corpus is valid JavaScript and not a parse error."""
    name = rnd.choice(NAMES)
    other = rnd.choice(NAMES)
    verb = rnd.choice(VERBS)
    noun = rnd.choice(NOUNS)
    shape = i % 6
    if js:
        return block_js(rnd, i, name, other, verb, noun, shape)
    if shape == 0:
        body = f"""export async function {verb}{noun.title()}{i}(input: string): Promise<string> {{
  const base = process.env.{name} ?? "http://localhost:3000";
  const url = `${{base}}/{noun}/${{input}}`;
  const response = await fetch(url, {{ headers: {{ "x-tenant": input }} }});
  if (!response.ok) throw new Error(`{noun} ${{input}} failed: ${{response.status}}`);
  return response.text();
}}"""
    elif shape == 1:
        body = f"""export function {verb}{noun.title()}{i}(items: readonly string[]): Record<string, number> {{
  const out: Record<string, number> = {{}};
  // the key comes from the environment, never from the caller
  const prefix = process.env.{name} || "";
  for (const item of items) {{
    out[`${{prefix}}:${{item}}`] = (out[item] ?? 0) + item.length;
  }}
  return out;
}}"""
    elif shape == 2:
        body = f"""export interface {noun.title()}Options{i} {{
  retries: number;
  timeoutMs: number;
  label?: string;
}}

export const {noun}Defaults{i}: {noun.title()}Options{i} = {{
  retries: 3,
  timeoutMs: Number(process.env.{name} ?? 5000),
}};

export function with{name.title().replace('_', '')}{i}(options: Partial<{noun.title()}Options{i}>) {{
  return {{ ...{noun}Defaults{i}, ...options }};
}}"""
    elif shape == 3:
        body = f"""const {{ {name}, {other} = "fallback" }} = process.env;

export function describe{i}(): string {{
  const table = process.env["{name}"] ?? "none";
  const flag = process.env["{other}"] ?? "off";
  return [table, flag, {name}, {other}].filter(Boolean).join(":");
}}"""
    elif shape == 4:
        body = f"""export class {noun.title()}Store{i} {{
  readonly key: string;
  constructor(private readonly source: string) {{
    this.key = `${{process.env.{name} ?? "default"}}:${{source}}`;
  }}

  async put(value: unknown): Promise<void> {{
    const serialised = JSON.stringify(value);
    if (serialised.length > 1_000_000) {{
      throw new RangeError("payload too large for " + this.key);
    }}
    await Promise.resolve(this.key + serialised.length);
  }}
}}"""
    else:
        body = f"""export function pick{i}<T extends Record<string, unknown>>(row: T, keys: (keyof T)[]): Partial<T> {{
  const picked: Partial<T> = {{}};
  for (const key of keys) {{
    if (row[key] !== undefined) picked[key] = row[key];
  }}
  // computed access: the scanner must report this, not guess a name
  const dynamic = process.env[String(row.{noun} ?? "{name}")];
  return dynamic === undefined ? picked : {{ ...picked, dynamic }};
}}"""
    return body


def block_js(rnd, i, name, other, verb, noun, shape):
    if shape == 0:
        return f"""export async function {verb}{noun.title()}{i}(input) {{
  const base = process.env.{name} ?? "http://localhost:3000";
  const url = `${{base}}/{noun}/${{input}}`;
  const response = await fetch(url, {{ headers: {{ "x-tenant": input }} }});
  if (!response.ok) throw new Error(`{noun} ${{input}} failed: ${{response.status}}`);
  return response.text();
}}"""
    if shape == 1:
        return f"""export function {verb}{noun.title()}{i}(items) {{
  const out = {{}};
  // the key comes from the environment, never from the caller
  const prefix = process.env.{name} || "";
  for (const item of items) {{
    out[`${{prefix}}:${{item}}`] = (out[item] ?? 0) + item.length;
  }}
  return out;
}}"""
    if shape == 2:
        return f"""export const {noun}Defaults{i} = {{
  retries: 3,
  timeoutMs: Number(process.env.{name} ?? 5000),
}};

export function with{name.title().replace('_', '')}{i}(options) {{
  return {{ ...{noun}Defaults{i}, ...options }};
}}"""
    if shape == 3:
        return f"""const {{ {name}, {other} = "fallback" }} = process.env;

export function describe{i}() {{
  const table = process.env["{name}"] ?? "none";
  const flag = process.env["{other}"] ?? "off";
  return [table, flag, {name}, {other}].filter(Boolean).join(":");
}}"""
    if shape == 4:
        return f"""export class {noun.title()}Store{i} {{
  constructor(source) {{
    this.source = source;
    this.key = `${{process.env.{name} ?? "default"}}:${{source}}`;
  }}

  async put(value) {{
    const serialised = JSON.stringify(value);
    if (serialised.length > 1_000_000) {{
      throw new RangeError("payload too large for " + this.key);
    }}
    await Promise.resolve(this.key + serialised.length);
  }}
}}"""
    return f"""export function pick{i}(row, keys) {{
  const picked = {{}};
  for (const key of keys) {{
    if (row[key] !== undefined) picked[key] = row[key];
  }}
  // computed access: the scanner must report this, not guess a name
  const dynamic = process.env[String(row.{noun} ?? "{name}")];
  return dynamic === undefined ? picked : {{ ...picked, dynamic }};
}}"""


def make_file(rnd, index, target, ext):
    parts = [
        f"// {index}: generated for the envdoctor benchmark. Not part of the package.",
        f"// A file of this size is typical of a real {rnd.choice(['React', 'Node', 'SvelteKit'])} module.",
        "",
    ]
    i = 0
    size = sum(len(p) + 1 for p in parts)
    while size < target:
        b = block(rnd, i, js=ext in ("js", "mjs", "cjs")) + "\n"
        parts.append(b)
        size += len(b.encode())
        i += 1
    return "\n".join(parts)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--files", type=int, default=3000)
    ap.add_argument("--target-bytes", type=int, default=20_600_000)
    ap.add_argument("--out", default="bench/corpus")
    args = ap.parse_args()

    rnd = random.Random(20261210)
    out = Path(args.out)
    per_file = args.target_bytes // args.files
    exts = ["ts", "ts", "ts", "tsx", "js", "mjs"]
    total = 0
    for index in range(args.files):
        folder = out / "src" / f"m{index // 50:03d}"
        folder.mkdir(parents=True, exist_ok=True)
        ext = exts[index % len(exts)]
        text = make_file(rnd, index, per_file, ext)
        path = folder / f"unit{index:04d}.{ext}"
        path.write_text(text)
        total += len(text.encode())

    (out / ".env.example").write_text(
        "\n".join(f"{name}=" for name in NAMES[:12]) + "\nLEGACY_FLAG=\nUNUSED_TOKEN=\n"
    )
    print(f"{args.files} files, {total/1e6:.1f} MB under {out}")


if __name__ == "__main__":
    main()
