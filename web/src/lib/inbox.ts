import type { Ask } from "./zero";

// What kind of ask a row of the Inbox holds, as its icon: a command to run, a Linear or Slack write, an approval, or a
// question.
export function askIcon(ask: Ask) {
  if (ask.kind === "run") {
    return "terminal";
  }
  if (ask.linear) {
    return "ticket";
  }
  if (ask.kind === "approve" && ask.title.startsWith("Post to Slack")) {
    return "slack";
  }
  if (ask.kind === "approve" || ask.kind === "permission") {
    return "shield";
  }
  return "hand-3";
}

// A run Zero ran without a card: who ran it, its whole line (the ask's answer) on hover.
const ranBy: Record<string, string> = {
  rule: "Ran by your rule",
  reviewer: "Ran by Zero's reviewer",
};
const runEnds: Record<string, string> = {
  lost: "Lost",
  stopped: "Stopped",
  timeout: "Timed out",
};

// How an answered one ended, when not simply answered: as a pill beside it.
export function ended(ask: Ask) {
  if (ask.state === "declined") {
    return "Declined";
  }
  if (ask.state === "expired") {
    return "Expired";
  }
  if (ask.kind !== "run") {
    return null;
  }
  const end = runEnds[ask.status ?? ""];
  if (end) {
    return end;
  }
  const ran = ranBy[ask.approvedBy ?? ""] ?? "Ran";
  return ask.exitCode ? `${ran}, exited ${ask.exitCode}` : ran;
}
