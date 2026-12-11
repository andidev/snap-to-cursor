/**
 * Repo checks for translations: the .ftl files are valid and agree with English, every message
 * id is used and every id used exists, and no JSX shows a hard-coded string.
 */
import { parse as parseFtl, Junk, Message } from "@fluent/syntax";
import { parse as parseTsx } from "@babel/parser";

export interface Problem {
  file: string;
  message: string;
}

/** Product names that are never translated. */
const ALLOWED = new Set(["SnapToCursor", "MCP", "PNG", "JPEG", "GIF", "MP4"]);
const LABELLED = new Set(["aria-label", "title", "placeholder", "alt"]);
const LETTER = /\p{L}/u;

/** Every object nested anywhere in `node` (an AST), depth first. */
function* walk(node: unknown): Generator<Record<string, unknown>> {
  if (Array.isArray(node)) {
    for (const n of node) yield* walk(n);
  } else if (node && typeof node === "object") {
    const obj = node as Record<string, unknown>;
    yield obj;
    for (const [key, value] of Object.entries(obj)) {
      if (key !== "loc" && key !== "span") yield* walk(value);
    }
  }
}

/** Message ids in `source`, each with the variables it uses. */
function messages(source: string): Map<string, Set<string>> {
  const out = new Map<string, Set<string>>();
  for (const entry of parseFtl(source, {}).body) {
    if (!(entry instanceof Message)) continue;
    const vars = new Set<string>();
    for (const n of walk(entry)) {
      if (n.type === "VariableReference") vars.add((n.id as { name: string }).name);
    }
    out.set(entry.id.name, vars);
  }
  return out;
}

/** `files` maps `<tag>/<name>.ftl` to its source. */
export function checkFtl(files: Record<string, string>): Problem[] {
  const problems: Problem[] = [];
  // Where each `<tag>:<id>` is first defined: an id is one message per language.
  const seen = new Map<string, string>();
  for (const [file, source] of Object.entries(files)) {
    for (const id of messages(source).keys()) {
      const key = `${file.split("/")[0]}:${id}`;
      const first = seen.get(key);
      if (first) problems.push({ file, message: `${id} is also in ${first}` });
      else seen.set(key, file);
    }
    for (const entry of parseFtl(source, {}).body) {
      if (entry instanceof Junk) {
        problems.push({ file, message: `does not parse: ${entry.content.trim()}` });
      }
    }
    const [tag, name] = file.split("/");
    if (tag === "en") continue;
    const english = messages(files[`en/${name}`] ?? "");
    for (const [id, vars] of messages(source)) {
      const en = english.get(id);
      if (!en) {
        problems.push({ file, message: `${id} is not in en/${name}` });
        continue;
      }
      for (const v of vars) {
        if (!en.has(v)) problems.push({ file, message: `${id} uses $${v}, which English does not` });
      }
    }
  }
  return problems;
}

const USE = /\b(?:t|en)\(\s*"([a-z][a-z0-9-]*)"|<T\s+id="([a-z][a-z0-9-]*)"/g;

/** What a translation must keep from English: its variables, markup tags and select keys. */
function shape(entry: Message): { vars: string[]; tags: string[]; selects: string[] } {
  const vars = new Set<string>();
  const tags: string[] = [];
  const selects: string[] = [];
  for (const n of walk(entry)) {
    if (n.type === "VariableReference") vars.add((n.id as { name: string }).name);
    if (n.type === "TextElement") tags.push(...((n.value as string).match(/<\/?[a-z]+>/g) ?? []));
    if (n.type === "SelectExpression") {
      const keys = (n.variants as { key: { name?: string; value?: string }; default: boolean }[]).map(
        (v) => `${v.default ? "*" : ""}${v.key.name ?? v.key.value}`,
      );
      selects.push(keys.join(","));
    }
  }
  return { vars: [...vars].sort(), tags: tags.sort(), selects: selects.sort() };
}

function shapes(source: string): Map<string, { vars: string[]; tags: string[]; selects: string[]; attrs: string[] }> {
  const out = new Map();
  for (const entry of parseFtl(source, {}).body) {
    if (entry instanceof Message) {
      out.set(entry.id.name, { ...shape(entry), attrs: entry.attributes.map((a) => a.id.name).sort() });
    }
  }
  return out;
}

/**
 * A shipped language is complete: every English message, each with English's variables, markup
 * tags, select keys and attributes. `files` maps `<tag>/<name>.ftl` to its source.
 */
export function checkComplete(files: Record<string, string>, shipped: readonly string[]): Problem[] {
  const problems: Problem[] = [];
  const names = Object.keys(files)
    .filter((f) => f.startsWith("en/"))
    .map((f) => f.slice(3));
  for (const tag of shipped.filter((t) => t !== "en")) {
    for (const name of names) {
      const file = `${tag}/${name}`;
      if (files[file] === undefined) {
        problems.push({ file, message: "is missing" });
        continue;
      }
      const mine = shapes(files[file]);
      for (const [id, en] of shapes(files[`en/${name}`])) {
        const got = mine.get(id);
        if (!got) {
          problems.push({ file, message: `${id} is not translated` });
          continue;
        }
        for (const k of ["vars", "tags", "selects", "attrs"] as const) {
          if (got[k].join("|") !== en[k].join("|")) {
            problems.push({ file, message: `${id} has ${k} [${got[k]}], English has [${en[k]}]` });
          }
        }
      }
    }
  }
  return problems;
}

/** `enFiles` are the English .ftl files; `code` maps source paths to their text. */
export function checkIdsUsed(
  enFiles: Record<string, string>,
  code: Record<string, string>,
): Problem[] {
  const defined = new Map<string, string>();
  for (const [file, source] of Object.entries(enFiles)) {
    for (const id of messages(source).keys()) defined.set(id, file);
  }
  const used = new Set<string>();
  const problems: Problem[] = [];
  for (const [file, text] of Object.entries(code)) {
    for (const m of text.matchAll(USE)) {
      const id = m[1] ?? m[2];
      used.add(id);
      if (!defined.has(id)) problems.push({ file, message: `${id} is used but not in English` });
    }
    // Rust often picks a message by its full literal ID and formats it later
    // (`tray_item(app, "quit", "tray-quit")`): such a literal counts as a use.
    if (file.endsWith(".rs")) {
      for (const m of text.matchAll(/"([a-z][a-z0-9-]*)"/g)) if (defined.has(m[1])) used.add(m[1]);
    }
  }
  for (const [id, file] of defined) {
    if (!used.has(id)) problems.push({ file, message: `${id} is never used` });
  }
  return problems;
}

function flagged(text: string): boolean {
  const trimmed = text.trim();
  return LETTER.test(trimmed) && !ALLOWED.has(trimmed);
}

/** `files` maps .tsx paths to their source. */
export function lintLiterals(files: Record<string, string>): Problem[] {
  const problems: Problem[] = [];
  for (const [file, source] of Object.entries(files)) {
    const ast = parseTsx(source, {
      sourceType: "module",
      plugins: ["jsx", "typescript"],
      errorRecovery: true,
    });
    for (const n of walk(ast.program)) {
      const line = (n.loc as { start: { line: number } } | undefined)?.start.line;
      const at = `${file}:${line}`;
      if (n.type === "JSXText" && flagged(n.value as string)) {
        problems.push({ file, message: `${at} text "${(n.value as string).trim()}"` });
      } else if (n.type === "JSXExpressionContainer") {
        const e = n.expression as Record<string, unknown>;
        if (e.type === "StringLiteral" && flagged(e.value as string)) {
          problems.push({ file, message: `${at} text "${e.value as string}"` });
        }
      } else if (n.type === "JSXAttribute") {
        const name = (n.name as { name: string }).name;
        const value = n.value as Record<string, unknown> | null;
        if (LABELLED.has(name) && value?.type === "StringLiteral" && flagged(value.value as string)) {
          problems.push({ file, message: `${at} ${name}="${value.value as string}"` });
        }
      }
    }
  }
  return problems;
}
