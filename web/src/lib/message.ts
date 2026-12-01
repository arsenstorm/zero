// A message as a quote, as the Mac's DraftBox.quote: each line after "> ", room after it for the reply.
export const quoted = (text: string) => `${text.split("\n").map((line) => `> ${line}`).join("\n")}\n\n`;

// A scratchpad's name from a message (ConversationView.save): its first line, 60 characters at most, a slash made
// one that names no folder, without Markdown's marks at its ends.
export function padTitle(text: string) {
  const first = (text.split("\n").find((line) => line.trim()) ?? "").slice(0, 60).replaceAll("/", "∕");
  return first.replace(/^[#>\s]+|[#>\s]+$/g, "") || "Saved";
}
