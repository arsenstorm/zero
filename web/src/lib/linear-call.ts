// A Linear write zerod couldn't say in words (its card's "Change Linear?"): the call read back here, so the card shows
// each change and its arguments instead of GraphQL. zerod's command is the document, then "\n\nvariables: " and its
// variables as JSON (server/integrations.rs `linear`).

export type Value =
  | string
  | number
  | boolean
  | null
  | Value[]
  | { [key: string]: Value };
export interface Change {
  args: Record<string, Value>;
  field: string;
}

const TOKEN =
  /\s+|,|#[^\n]*|"""(?:[^"\\]|\\"""|\\.|"(?!""))*"""|"(?:[^"\\\n]|\\.)*"|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|\.\.\.|[_A-Za-z]\w*|[{}()[\]:$!=@]/uy;
const SKIPPED = /^(?:\s|,|#)/u;
const NUMBER = /^-?\d/u;

function tokens(text: string): string[] | null {
  const out: string[] = [];
  TOKEN.lastIndex = 0;
  while (TOKEN.lastIndex < text.length) {
    const found = TOKEN.exec(text);
    if (!found) {
      return null;
    }
    if (!SKIPPED.test(found[0])) {
      out.push(found[0]);
    }
  }
  return out;
}

// A block string's lines, their common indent and blank first and last lines gone (GraphQL's rule, in short).
function block(raw: string) {
  const lines = raw.replaceAll('\\"""', '"""').split("\n");
  const indents = lines
    .slice(1)
    .filter((l) => l.trim())
    .map((l) => l.length - l.trimStart().length);
  const cut = indents.length ? Math.min(...indents) : 0;
  const kept = [lines[0], ...lines.slice(1).map((l) => l.slice(cut))];
  while (kept.length && !kept[0]?.trim()) {
    kept.shift();
  }
  while (kept.length && !kept.at(-1)?.trim()) {
    kept.pop();
  }
  return kept.join("\n");
}

class Reader {
  private at = 0;
  private readonly list: string[];
  private readonly variables: Record<string, Value>;
  constructor(list: string[], variables: Record<string, Value>) {
    this.list = list;
    this.variables = variables;
  }

  peek() {
    return this.list[this.at];
  }
  take(expected?: string) {
    const token = this.list[this.at];
    if (token === undefined || (expected && token !== expected)) {
      throw new Error("Not a call");
    }
    this.at += 1;
    return token;
  }
  // Skipped whole: a variable list, a directive's arguments, a selection set.
  skipBalanced(open: string, close: string) {
    let depth = 0;
    do {
      const token = this.take();
      depth += Number(token === open) - Number(token === close);
    } while (depth > 0);
  }

  value(): Value {
    const token = this.take();
    if (token === "$") {
      return this.variables[this.take()] ?? null;
    }
    if (token === "[") {
      const list: Value[] = [];
      while (this.peek() !== "]") {
        list.push(this.value());
      }
      this.take("]");
      return list;
    }
    if (token === "{") {
      const object: Record<string, Value> = {};
      while (this.peek() !== "}") {
        const key = this.take();
        this.take(":");
        object[key] = this.value();
      }
      this.take("}");
      return object;
    }
    if (token.startsWith('"""')) {
      return block(token.slice(3, -3));
    }
    if (token.startsWith('"')) {
      return JSON.parse(token) as string;
    }
    if (NUMBER.test(token)) {
      return Number(token);
    }
    const words: Record<string, Value> = {
      true: true,
      false: false,
      null: null,
    };
    return token in words ? (words[token] ?? null) : token;
  }

  directives() {
    while (this.peek() === "@") {
      this.take();
      this.take();
      if (this.peek() === "(") {
        this.skipBalanced("(", ")");
      }
    }
  }

  field(): Change {
    let field = this.take();
    if (this.peek() === ":") {
      this.take();
      field = this.take();
    }
    const args: Record<string, Value> = {};
    if (this.peek() === "(") {
      this.take();
      while (this.peek() !== ")") {
        const name = this.take();
        this.take(":");
        args[name] = this.value();
      }
      this.take(")");
    }
    this.directives();
    if (this.peek() === "{") {
      this.skipBalanced("{", "}");
    }
    return { field, args };
  }

  mutation(): Change[] {
    this.take("mutation");
    if (this.peek() !== "(" && this.peek() !== "{" && this.peek() !== "@") {
      this.take();
    }
    if (this.peek() === "(") {
      this.skipBalanced("(", ")");
    }
    this.directives();
    this.take("{");
    const changes: Change[] = [];
    while (this.peek() !== "}") {
      changes.push(this.field());
    }
    this.take("}");
    return changes;
  }
}

const VARIABLES = "\n\nvariables: ";

/** The changes a Linear call makes, in order, each with its arguments; null for anything that isn't one mutation. */
export function linearCall(command: string): Change[] | null {
  const split = command.indexOf(VARIABLES);
  const document = split < 0 ? command : command.slice(0, split);
  let variables: Record<string, Value> = {};
  if (split >= 0) {
    try {
      variables = JSON.parse(command.slice(split + VARIABLES.length));
    } catch {
      return null;
    }
  }
  const list = tokens(document);
  if (list?.[0] !== "mutation") {
    return null;
  }
  try {
    const reader = new Reader(list, variables);
    const changes = reader.mutation();
    return reader.peek() === undefined && changes.length ? changes : null;
  } catch {
    return null;
  }
}

export const str = (v: Value | undefined) => (typeof v === "string" ? v : "");

// What one change does, in words, for the changes Linear's agents make most; any other by its own name.
export function changeWords({ field, args }: Change) {
  const input = (args.input ?? {}) as Record<string, Value>;
  const id = str(args.id);
  const issue = str(input.issueId) || str(args.issueId) || id;
  const words: Record<string, string> = {
    issueUpdate: `Update ${id || "an issue"}`,
    commentCreate: input.parentId
      ? `Reply on ${issue || "an issue"}`
      : `Comment on ${issue || "an issue"}`,
    commentUpdate: "Edit a comment",
    commentDelete: "Delete a comment",
    issueCreate: "Create an issue",
    issueArchive: `Archive ${id || "an issue"}`,
    issueDelete: `Delete ${id || "an issue"}`,
    issueAddLabel: `Add a label to ${id || "an issue"}`,
    issueRemoveLabel: `Remove a label from ${id || "an issue"}`,
    attachmentLinkURL: `Link to ${issue || "an issue"}`,
    attachmentCreate: `Attach to ${issue || "an issue"}`,
  };
  return words[field] ?? field;
}

// Its arguments as rows: `input`'s fields at the top (the wrapper says nothing), the rest by their path; the issue the
// words name left out. Long or written text apart, drawn as it will show.
export function changeRows({ args }: Change) {
  const rows: { key: string; value: Value }[] = [];
  const walk = (path: string, value: Value) => {
    if (value && typeof value === "object" && !Array.isArray(value)) {
      for (const [key, inner] of Object.entries(value)) {
        walk(path ? `${path} ${key}` : key, inner);
      }
      return;
    }
    rows.push({ key: path, value });
  };
  for (const [key, value] of Object.entries(args)) {
    walk(key === "input" ? "" : key, value);
  }
  return rows.filter((r) => r.key !== "id" && r.key !== "issueId");
}
