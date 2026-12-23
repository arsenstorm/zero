import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import {
  type ChangeEvent,
  type KeyboardEvent,
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { copyName, DeleteLoop } from "../components/loops";
import { PhoneBar } from "../components/phone-bar";
import { StatePill } from "../components/state-icon";
import { BarMenu, CrumbLink, TopBar } from "../components/top-bar";
import {
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "../components/ui/dropdown-menu";
import { Icon } from "../components/ui/icon";
import { barButton, button } from "../components/ui/look";
import { pageColumn } from "../components/ui/page";
import { Skeleton } from "../components/ui/skeleton";
import { ListEmpty } from "../components/view";
import type { Loop, LoopUse } from "../lib/loops";
import { firstLine } from "../lib/plain";
import { taskTo } from "../lib/task-url";
import { withKeys } from "../lib/with-keys";
import { stamp } from "../lib/words";
import { errorText, taskName, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/loops/$name")({ component: LoopPage });

// zerod's word for a loop it has no file for (loops.rs).
const NO_LOOP = /^No loop named /u;

// A page of its own per loop: nothing of the last one's (its text, a write late for it) carries over.
function LoopPage() {
  const { name } = Route.useParams();
  return <LoopView key={name} name={name} />;
}

const sample: Loop = {
  name: "a-loop",
  description: "What this loop is for, in a line",
  body: "A line of a loop, about as long as one is.\n\nAnother line.\n",
  workspace: "",
  children: [],
  uses: [],
};

// One loop, as the Mac's LoopEditor: its description and words, written 600 ms after the last keystroke, one write at a
// time; the loops it names and the sessions that ran it under them. A `loops` event reads it again: taken whole when
// nothing here is unsaved, else only its names and runs.
function LoopView({ name }: { name: string }) {
  const status = useZero((s) => s.status);
  const seen = useZero((s) => s.loopsSeen);
  const [loop, setLoop] = useState<Loop | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const [description, setDescription] = useState("");
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  // What zerod has and what's typed, kept beside the state: a write's answer and the timer read them after renders.
  const saved = useRef({ description: "", text: "" });
  const typed = useRef({ description: "", text: "" });
  const writing = useRef<boolean>(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // Reads only refs: one function for the page's life.
  const unsaved = useCallback(
    () =>
      typed.current.description !== saved.current.description ||
      typed.current.text !== saved.current.text,
    []
  );

  const took = (got: Loop) => {
    saved.current = { description: got.description, text: got.body };
    typed.current = { ...saved.current };
    setDescription(got.description);
    setText(got.body);
    setLoop(got);
  };

  // Read on the first "ready", again on each `loops` event and after a reconnect. Its fields are taken only when
  // nothing here is unsaved and they say something else than what's typed: zerod trims a description, and taking its
  // copy of a write ate a space typed after it. Otherwise only its Names and Run by.
  const read = () =>
    zero.loop(name).then(
      (got) => {
        const same =
          got.description === typed.current.description.trim() &&
          got.body === typed.current.text;
        if (loaded.current && (unsaved() || writing.current || same)) {
          setLoop(got);
        } else {
          took(got);
        }
        loaded.current = true;
      },
      (e) => setMissing(errorText(e))
    );
  const loaded = useRef<boolean>(false);
  // Connected: read, and what waits written. Run as the link comes back, with what this page holds then.
  const connected = useEffectEvent(() => {
    read();
    // Typed while the link was down: written now it's back, and the line that said it couldn't goes.
    if (loaded.current && unsaved()) {
      write();
    }
  });
  useEffect(() => {
    if (status === "ready") {
      connected();
    }
  }, [status]);
  const changed = useEffectEvent(read);
  useEffect(() => {
    if (seen && loaded.current) {
      changed();
    }
  }, [seen]);

  const write = useCallback(
    async function save() {
      clearTimeout(timer.current);
      if (writing.current || !unsaved()) {
        return;
      }
      writing.current = true;
      const now = { ...typed.current };
      try {
        setLoop(await zero.saveLoop(name, now.description, now.text));
        saved.current = now;
        setProblem(null);
      } catch (e) {
        setProblem((e as Error).message);
      } finally {
        writing.current = false;
      }
      // Typed while it was out: written next.
      if (saved.current === now && unsaved()) {
        save();
      }
    },
    [name, unsaved]
  );
  const change = useCallback(
    (part: "description" | "text", value: string) => {
      typed.current = { ...typed.current, [part]: value };
      (part === "text" ? setText : setDescription)(value);
      clearTimeout(timer.current);
      timer.current = setTimeout(write, 600);
    },
    [write]
  );
  const changeDescription = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => change("description", e.target.value),
    [change]
  );
  const changeText = useCallback(
    (e: ChangeEvent<HTMLTextAreaElement>) => change("text", e.target.value),
    [change]
  );

  // Leaving it (another loop, another page, the tab closed) writes what waits at once.
  useEffect(() => {
    const flush = () => {
      if (!unsaved() || writing.current) {
        return;
      }
      clearTimeout(timer.current);
      // Refused (the link down): the page is gone, so the Rail says the text wasn't saved.
      zero
        .saveLoop(name, typed.current.description, typed.current.text)
        .catch((e) =>
          zero.fail(
            `Zero couldn't save @${name} as you left it: ${errorText(e)}`
          )
        );
      saved.current = { ...typed.current };
    };
    addEventListener("pagehide", flush);
    return () => {
      removeEventListener("pagehide", flush);
      return flush();
    };
  }, [name, unsaved]);

  if (missing && !loop) {
    return (
      <div className="flex h-full flex-col">
        <PhoneBar back={{ to: "/loops", label: "Loops" }} title="Loop" />
        <TopBar
          crumbs={[
            <CrumbLink key="loops" to="/loops">
              Loops
            </CrumbLink>,
          ]}
          title={`@${name}`}
        />
        {NO_LOOP.test(missing) ? (
          <ListEmpty
            detail="It may have been renamed or deleted."
            role="alert"
            rows={0}
            title="No such loop"
          >
            <Link className={button} to="/loops">
              Loops
            </Link>
          </ListEmpty>
        ) : (
          <ListEmpty
            detail={missing}
            role="alert"
            rows={0}
            title="Zero can't open this loop"
          >
            <Link className={button} to="/loops">
              Loops
            </Link>
          </ListEmpty>
        )}
      </div>
    );
  }
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        actions={<LoopMenu name={name} />}
        back={{ to: "/loops", label: "Loops" }}
        title={`@${name}`}
      />
      <TopBar
        crumbs={[
          <CrumbLink key="loops" to="/loops">
            Loops
          </CrumbLink>,
        ]}
        menu={<LoopMenu name={name} />}
        title={`@${name}`}
      />
      <div className="relative min-h-0 flex-1 overflow-y-auto">
        <Skeleton data={loop} label="Loading the loop" sample={sample}>
          {(l) => (
            <article
              className={pageColumn("detail", "md:max-w-[816px] md:pt-3")}
            >
              <header className="flex flex-col gap-1.5">
                <h1 className="line-clamp-2 min-w-0 text-2xl leading-[29px] font-normal break-all">
                  @{l.name}
                </h1>
                <input
                  aria-label="Description"
                  className="text-muted placeholder:text-faint h-6 min-w-0 bg-transparent text-base outline-none"
                  data-1p-ignore
                  onBlur={write}
                  onChange={changeDescription}
                  onKeyDown={blurOnEnter}
                  placeholder="What this loop is for, in a line"
                  value={loop ? description : l.description}
                />
                {/* Its room kept: a failed save never pushes the text down while the user types. */}
                <p
                  className="text-red h-5 truncate text-sm"
                  role="alert"
                  title={problem ?? undefined}
                >
                  {problem}
                </p>
              </header>
              <textarea
                aria-label="Markdown"
                className="placeholder:text-faint field-sizing-content min-h-60 w-full flex-1 resize-none bg-transparent p-0 pt-2 pb-6 font-mono text-base leading-6 outline-none md:text-sm pointer-coarse:text-base"
                onBlur={write}
                onChange={changeText}
                placeholder="Write in Markdown…"
                spellCheck
                value={loop ? text : l.body}
              />
              {(l.children.length > 0 || l.uses.length > 0) && (
                <Footer loop={l} />
              )}
            </article>
          )}
        </Skeleton>
      </div>
    </div>
  );
}

// Return ends the description: the field lets go, which writes it.
function blurOnEnter(e: KeyboardEvent<HTMLInputElement>) {
  return e.key === "Enter" && e.currentTarget.blur();
}

// The loop's ⋯ beside its name: Copy name, then Delete (asked first), and Copy name as a button of its own beside it.
function LoopMenu({ name }: { name: string }) {
  const navigate = useNavigate();
  const [deleting, setDeleting] = useState(false);
  const copyIt = useCallback(() => copyName(name), [name]);
  const startDeleting = useCallback(() => setDeleting(true), []);
  const stopDeleting = useCallback(() => setDeleting(false), []);
  const gone = useCallback(() => navigate({ to: "/loops" }), [navigate]);
  return (
    <span className="flex items-center gap-1">
      <BarMenu
        items={
          <>
            <DropdownMenuItem onClick={copyIt}>
              <Icon name="copy" />
              Copy name
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={startDeleting}>
              <Icon name="trash" />
              Delete
            </DropdownMenuItem>
          </>
        }
      />
      <button
        aria-label="Copy name"
        className={`${barButton} max-md:hidden`}
        onClick={copyIt}
        title={`Copy @${name} to name it in a message`}
        type="button"
      >
        <Icon className="size-[15px]" name="copy" />
      </button>
      {deleting ? (
        <DeleteLoop gone={gone} name={name} onClose={stopDeleting} />
      ) : null}
    </span>
  );
}

// The loops it names, and the sessions that ran it, the latest five first.
function Footer({ loop }: { loop: Loop }) {
  const hidden = loop.uses.length - 5;
  return (
    <footer className="border-border-subtle flex flex-col gap-5 border-t pt-5">
      {loop.children.length > 0 && (
        <section className="flex flex-col gap-2">
          <h2 className="text-muted text-sm leading-[18px] font-medium">
            Names
          </h2>
          <ul className="flex flex-wrap gap-1.5">
            {loop.children.map((child) => (
              <li className="min-w-0" key={child}>
                <Link
                  className="bg-code hover:bg-hover block truncate rounded-xl px-2.5 py-1 text-xs font-medium transition-colors duration-150 pointer-coarse:h-11 pointer-coarse:px-3 pointer-coarse:text-[14px] pointer-coarse:leading-9"
                  params={{ name: child }}
                  to="/loops/$name"
                >
                  @{child}
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}
      {loop.uses.length > 0 && (
        <section className="flex flex-col gap-1">
          <h2 className="text-muted text-sm leading-[18px] font-medium">
            Run by
          </h2>
          <ul className="flex flex-col">
            {withKeys(
              [...loop.uses].reverse().slice(0, 5),
              (use) => `${use.session} ${use.role} ${use.at}`
            ).map(({ key, item: use }) => (
              <Use key={key} use={use} />
            ))}
          </ul>
          {hidden > 0 && (
            <p className="text-faint text-xs">
              {hidden === 1 ? "1 more run" : `${hidden} more runs`}
            </p>
          )}
        </section>
      )}
    </footer>
  );
}

// A session that ran it: its title (a link while it's in Zero's lists), its role, its state and when; one height with a
// state or none, so the footer never moves as a task is put away.
function Use({ use }: { use: LoopUse }) {
  const row = useZero((s) => s.rows.find((r) => r.session === use.session));
  const member = useZero((s) =>
    s.rows.flatMap((r) => r.team ?? []).find((m) => m.session === use.session)
  );
  const rows = useZero((s) => s.rows);
  const tasks = useZero((s) => s.tasks);
  // Still in Zero's lists: a link to it; put away, its name as the Inbox says it, in words.
  const known = !!row || tasks.some((t) => t.id === use.session);
  const title = taskName(use.session, rows, tasks);
  const state = row ? (row.own ?? row.state) : member?.state;
  return (
    <li className="flex h-8 items-center gap-3 text-sm">
      <span className="flex min-w-0 flex-1 items-center gap-2">
        {known ? (
          <Link
            className="decoration-faint hover:decoration-muted truncate font-medium underline decoration-dashed underline-offset-4"
            {...taskTo(use.session)}
            title={title}
          >
            {firstLine(title)}
          </Link>
        ) : (
          <span className="text-faint truncate">{title}</span>
        )}
        <span className="text-faint shrink-0 text-xs">{use.role}</span>
      </span>
      <span className="w-[120px] shrink-0 max-md:hidden">
        {state ? <StatePill state={state} /> : null}
      </span>
      <span className="text-faint shrink-0 text-xs tabular-nums">
        {stamp(use.at)}
      </span>
    </li>
  );
}
