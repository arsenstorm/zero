// The few words-helpers every page needs (the sidebar, the rail, the store): apart from lib/timeline.ts, which is the
// conversation's and loads with a task's page, not with the first screen.
// A message an agent or Zero gave the task ("<!-- from: zero -->\n…"): who from, and its words.
export function from(text: string): { from: string; text: string } | null {
  const match = /^<!-- from: (.+?) -->\n?/u.exec(text);
  return match ? { from: match[1], text: text.slice(match[0].length) } : null;
}

// An answer without the ending line the agent gives Zero ("[zero: done]").
export const spoken = (text: string) =>
  text.replace(/\n*\[zero: [^\]]*\]\s*$/u, "").trimEnd();

// When something happened, as the Mac's `When.stamp` says it: the time today, the day too before ("Oct 7 at 5:39 PM"), the year once it
// isn't this one; in the user's own clock and words.
export function stamp(at: number, now = Date.now(), locale?: string) {
  const day = new Date(at);
  const today = new Date(now);
  const time = day.toLocaleTimeString(locale, {
    hour: "numeric",
    minute: "2-digit",
  });
  if (day.toDateString() === today.toDateString()) {
    return time;
  }
  const options: Intl.DateTimeFormatOptions = {
    month: "short",
    day: "numeric",
  };
  if (day.getFullYear() !== today.getFullYear()) {
    options.year = "numeric";
  }
  return `${day.toLocaleDateString(locale, options)} at ${time}`;
}

// A tool as people say it (the Mac's ToolNames.name): "mcp__linear-server__list_comments" is "Linear · list comments".
export function toolName(raw: string) {
  if (raw === "Agent" || raw === "Task") {
    return "Subagent";
  }
  if (!raw.startsWith("mcp__")) {
    return raw;
  }
  const parts = raw.slice(5).split("__");
  if (parts.length < 2) {
    return raw;
  }
  const server =
    parts[0].replace("-server", "").split(/[_-]/u).filter(Boolean).pop() ??
    parts[0];
  return `${server[0].toUpperCase()}${server.slice(1).toLowerCase()} · ${parts.slice(1).join(" ").replaceAll("_", " ")}`;
}

// A given message in its parts (the Mac's ConversationItem.parts): zerod joins the reports that waited, each with its
// own from-line; split at every such line outside a fence, each part keeping its sender.
export interface Part {
  from: string;
  text: string;
}
export function parts(first: string, text: string): Part[] {
  const pieces: { from: string; lines: string[] }[] = [
    { from: first, lines: [] },
  ];
  let fenced = false;
  for (const line of text.split("\n")) {
    if (line.startsWith("```")) {
      fenced = !fenced;
    }
    const sender = fenced ? null : /^<!-- from: (.+?) -->/u.exec(line);
    if (sender) {
      pieces.push({ from: sender[1], lines: [] });
    } else {
      pieces[pieces.length - 1].lines.push(line);
    }
  }
  const kept = pieces
    .map((p) => ({ from: p.from, text: p.lines.join("\n").trim() }))
    .filter((p) => p.text);
  return kept.length ? kept : [{ from: first, text }];
}
