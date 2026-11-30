import { ChevronRight, LoaderCircle } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { type Block, blocks, from, spoken, took } from "../lib/timeline";
import type { Conversation as Held, Item, Sending } from "../lib/zero";

export function Conversation({ conversation, sending }: { conversation: Held; sending: Sending[] }) {
  const working = conversation.status === "working" || conversation.status === "starting";
  const shown = blocks(conversation.items, working);
  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);

  // Kept at the end while the reply streams, unless the user scrolled up to read.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && pinned.current) el.scrollTop = el.scrollHeight;
  });
  useEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [conversation.id]);

  return (
    <div
      ref={scroller}
      onScroll={(e) => {
        const el = e.currentTarget;
        pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
      }}
      className="min-h-0 flex-1 overflow-y-auto"
    >
      <div className="mx-auto flex max-w-3xl flex-col gap-6 px-5 pt-6 pb-10 md:px-10">
        {shown.map((block) => (
          <BlockView key={block.type === "work" ? block.id : block.item.id} block={block} />
        ))}
        {sending.map((s) => (
          <Bubble key={s.id} text={s.text} fresh />
        ))}
      </div>
    </div>
  );
}

function BlockView({ block }: { block: Block }) {
  switch (block.type) {
    case "user":
      return <Given item={block.item} />;
    case "answer":
      return block.item.kind.type === "agent" ? <Answer text={spoken(block.item.kind.text)} /> : null;
    case "step":
      return <Step item={block.item} />;
    case "work":
      return <Work block={block} />;
  }
}

function Given({ item }: { item: Item }) {
  if (item.kind.type !== "user") return null;
  const given = from(item.kind.text);
  // Zero's or another agent's message to the task: a line of the conversation, not the user's bubble.
  if (given) {
    return (
      <p className="line-clamp-2 text-sm text-muted" title={given.text}>
        <span className="font-medium">{given.from === "zero" ? "Zero" : given.from}:</span> {given.text}
      </p>
    );
  }
  return <Bubble text={item.kind.text} />;
}

function Bubble({ text, fresh }: { text: string; fresh?: boolean }) {
  return (
    <div className={`${fresh ? "arrive " : ""}max-w-[85%] self-end rounded-2xl bg-bubble px-4 py-2.5 text-[15px] leading-normal whitespace-pre-wrap [overflow-wrap:anywhere]`}>
      {text}
    </div>
  );
}

function Answer({ text }: { text: string }) {
  return (
    <div className="prose-zero max-w-[68ch] text-[15px]">
      <Markdown remarkPlugins={[remarkGfm]}>{text}</Markdown>
    </div>
  );
}

function Step({ item }: { item: Item }) {
  const kind = item.kind;
  if (kind.type === "table") {
    return (
      <div className="prose-zero text-[15px]">
        {kind.title && <p className="font-medium">{kind.title}</p>}
        <table>
          <thead>
            <tr>{kind.columns.map((c) => <th key={c}>{c}</th>)}</tr>
          </thead>
          <tbody>
            {kind.rows.map((row, r) => (
              <tr key={r}>{row.map((cell, c) => <td key={c}>{cell}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  return kind.type === "notice" ? <p className="text-sm text-muted">{kind.text}</p> : null;
}

// A turn's work under one line: "Worked for 8m", opened for its steps; while live, its latest words and step show.
function Work({ block }: { block: Extract<Block, { type: "work" }> }) {
  const [open, setOpen] = useState(false);
  const now = useNow(block.live);
  const seconds = block.start ? ((block.live ? now : (block.end ?? now)) - block.start) / 1000 : undefined;
  const label = took(block.live ? "Working" : "Worked", seconds, block.live);
  const steps = block.items;
  // While it works: its words so far and what it is running now, as the Mac shows them under the line.
  const words = [...steps].reverse().find((i) => i.kind.type === "agent");
  const last = steps[steps.length - 1];
  const live = block.live && !open ? [words, last !== words ? last : undefined].filter((i): i is Item => !!i) : [];

  return (
    <div className="flex flex-col gap-3">
      <button
        type="button"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        disabled={!steps.length}
        className="relative flex h-7 items-center gap-1 self-start rounded-md before:absolute before:-inset-x-2 before:-inset-y-2 text-sm text-muted tabular-nums transition-colors duration-150 hover:text-ink disabled:hover:text-muted"
      >
        {label}
        {steps.length > 0 && (
          <ChevronRight aria-hidden className={`size-4 transition-transform duration-200 ease-out ${open ? "rotate-90" : ""}`} />
        )}
      </button>
      {open && (
        <ol className="flex flex-col gap-2.5 border-l border-line pl-4">
          {steps.map((item) => (
            <li key={item.id}>
              <StepLine item={item} />
            </li>
          ))}
        </ol>
      )}
      {live.map((item) => (
        <StepLine key={item.id} item={item} />
      ))}
    </div>
  );
}

function StepLine({ item }: { item: Item }) {
  const kind = item.kind;
  const running = item.status === "running";
  switch (kind.type) {
    case "agent":
      return <Answer text={kind.text} />;
    case "reasoning":
    case "plan":
      return <p className="line-clamp-3 text-sm text-muted whitespace-pre-wrap">{kind.text}</p>;
    case "command":
      return (
        <p className={`flex items-center gap-2 font-mono text-[13px] ${kind.exitCode ? "text-red" : "text-muted"}`}>
          {running && <LoaderCircle aria-label="Running" className="size-3.5 shrink-0 animate-spin" />}
          <span className="truncate" title={kind.command}>
            $ {kind.description || kind.command}
          </span>
        </p>
      );
    case "tool":
      return (
        <p className="flex items-center gap-2 truncate text-sm text-muted">
          {running && <LoaderCircle aria-label="Running" className="size-3.5 shrink-0 animate-spin" />}
          {kind.name}
          {kind.detail && <span className="truncate text-faint"> · {kind.detail}</span>}
        </p>
      );
    case "fileChange":
      return (
        <p className="truncate text-sm text-muted">
          Edited {kind.changes.map((c) => c.path.split("/").pop()).join(", ")}
        </p>
      );
    case "notice":
      return <p className={`text-sm ${kind.error ? "text-red" : "text-muted"}`}>{kind.text}</p>;
    default:
      return null;
  }
}

function useNow(ticking: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [ticking]);
  return ticking ? now : Date.now();
}
