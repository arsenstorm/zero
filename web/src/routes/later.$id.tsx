import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";
import { LaterMenu, pickUp, resume } from "../components/later";
import { startFrom } from "../components/new-task";
import { PhoneBar } from "../components/phone-bar";
import { Prose } from "../components/prose";
import { CrumbLink, TopBar } from "../components/top-bar";
import { Anchor } from "../components/ui/anchor";
import { Icon } from "../components/ui/icon";
import { button, primary, tag } from "../components/ui/look";
import { Page } from "../components/ui/page";
import { Skeleton } from "../components/ui/skeleton";
import { ListEmpty } from "../components/view";
import { taskTo } from "../lib/task-url";
import { stamp } from "../lib/words";
import { type LaterItem, useZero, zero } from "../lib/zero";

const HTTPS = /^https?:\/\//u;

export const Route = createFileRoute("/later/$id")({
  component: LaterItemPage,
});

const sample: LaterItem = {
  id: "",
  note: "A note about what's to be done",
  artifact: "A line of what's behind it, about as long as one is.",
  links: [],
  files: [],
  created: 0,
  done: false,
  suggested: false,
  link: "",
};

// One item in full, as the Mac's: its note, the task it came from and when, its one main action (Resume task for a task
// saved whole, else Start a task from this), Keep for a suggestion, Done, and its removal: Dismiss a suggestion, Put back
// a task (on the board again, paused), Delete a note (asked first); then its links and everything behind it.
function LaterItemPage() {
  const { id } = Route.useParams();
  // A page of its own per item: nothing of the last one's (its item, an answer late for it) carries over.
  return <Item id={id} key={id} />;
}

function Item({ id }: { id: string }) {
  const status = useZero((s) => s.status);
  // Read again whenever the list is: zerod says Later changed.
  const listed = useZero((s) => s.later);
  const [item, setItem] = useState<LaterItem | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const navigate = useNavigate();
  useEffect(() => {
    if (status !== "ready") {
      return;
    }
    if (!listed) {
      zero.laterList().catch(() => undefined);
    }
    zero.laterItem(id).then(
      (got) => {
        setItem(got);
        setMissing(null);
      },
      // Gone (deleted elsewhere, or never was): said so, not the item as it was.
      (e: Error) => {
        setItem(null);
        setMissing(e.message);
      }
    );
  }, [status, id, listed]);

  // Done as the list has it: a click shows at once there (zero.guess), and here with it.
  const mine = listed?.find((i) => i.id === id);
  const done = mine?.done ?? item?.done;
  const suggested = mine?.suggested ?? item?.suggested;
  const waiting = !!item?.resume && !done;
  // Keep, Done, Dismiss, Put back and Delete are its ⋯'s, as its row's in the list; the page keeps its one main action.
  const menu = item && (
    <LaterMenu item={{ ...item, done: !!done, suggested: !!suggested }} />
  );
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        actions={menu}
        back={{ to: "/later", label: "Later" }}
        title="Later"
      />
      <TopBar
        crumbs={[
          <CrumbLink key="later" to="/later">
            Later
          </CrumbLink>,
        ]}
        menu={menu}
        title={missing ? "Note" : (item?.note ?? null)}
      />
      <Page className="gap-6 md:max-w-[816px] md:pt-5" width="detail">
        {missing ? (
          <ListEmpty
            detail={missing}
            role="alert"
            rows={0}
            title="Zero can't open this note"
          >
            <Link className={button} to="/later">
              Later
            </Link>
          </ListEmpty>
        ) : (
          // Until zerod has it (a note just made, or read on opening): its shape, from a sample.
          <Skeleton data={item} label="Loading the note" sample={sample}>
            {(shown) => (
              <Note
                done={!!done}
                navigate={navigate}
                shown={shown}
                suggested={!!suggested}
                waiting={waiting}
              />
            )}
          </Skeleton>
        )}
      </Page>
    </div>
  );
}

interface Shown {
  done: boolean;
  shown: LaterItem;
  suggested: boolean;
  waiting: boolean;
}

// The item in full: its note and where it came from, its one main action, its links, its files, what's behind it.
function Note({
  shown,
  done,
  suggested,
  waiting,
  navigate,
}: Shown & { navigate: ReturnType<typeof useNavigate> }) {
  const resumeIt = useCallback(
    () => resume(shown, navigate),
    [shown, navigate]
  );
  const start = useCallback(() => {
    startFrom(pickUp(shown));
    navigate({ to: "/new" });
  }, [shown, navigate]);
  return (
    <article aria-label={shown.note} className="flex flex-col gap-6">
      <div className="flex flex-col gap-5">
        <NoteHead
          done={done}
          shown={shown}
          suggested={suggested}
          waiting={waiting}
        />
        <div className="flex flex-wrap items-center gap-2">
          <button
            className={primary}
            onClick={waiting ? resumeIt : start}
            type="button"
          >
            <Icon className="size-[18px]" name="media-play" />
            {waiting ? "Resume task" : "Start a task from this"}
          </button>
        </div>
      </div>
      <NoteLinks links={shown.links} />
      {shown.files.length > 0 && (
        <ul
          aria-label="Files"
          className="text-muted flex flex-col gap-1 text-sm"
        >
          {shown.files.map((file) => (
            <li className="truncate" key={file}>
              {file.slice(file.lastIndexOf("/") + 1)}
            </li>
          ))}
        </ul>
      )}
      {shown.artifact?.trim() && (
        <div className="prose-zero border-border-subtle border-t pt-6 text-base">
          <Prose text={shown.artifact} />
        </div>
      )}
    </article>
  );
}

// Its note, struck once done, over the task it came from (not for a task saved whole: Resume is its action), when it
// was saved or suggested, and its pills.
function NoteHead({ shown, done, suggested, waiting }: Shown) {
  return (
    <div className="flex flex-col gap-2">
      <h1
        className={`text-2xl leading-[30px] font-normal text-balance ${done ? "text-muted decoration-faint line-through" : ""}`}
      >
        {shown.note}
      </h1>
      <p className="text-muted flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        {shown.from && shown.task && !waiting && (
          <>
            <Link
              className="text-ink decoration-faint font-medium underline decoration-dashed underline-offset-4"
              {...taskTo(shown.from)}
              title="Open the task it came from"
            >
              {/* A resumed task's name is the title: the link says what became of it (C-3). */}
              {shown.resume ? "Resumed" : shown.task}
            </Link>
            <span aria-hidden className="text-faint">
              ·
            </span>
          </>
        )}
        <time
          className="tabular-nums"
          dateTime={new Date(shown.created * 1000).toISOString()}
        >
          {suggested && !done ? "Suggested" : "Saved"}{" "}
          {stamp(shown.created * 1000)}
        </time>
        {done && !shown.resume && <span className={tag}>Done</span>}
        {waiting ? <span className={tag}>Task</span> : null}
      </p>
    </div>
  );
}

// Its links, a web one as a link.
function NoteLinks({ links }: { links: string[] }) {
  if (!links.length) {
    return null;
  }
  return (
    <ul aria-label="Links" className="flex flex-col gap-0.5 text-sm">
      {links.map((link) => (
        // Room under the words: truncate clips, and the dashed underline sits 4 px below them.
        <li className="truncate pb-1" key={link}>
          {HTTPS.test(link) ? (
            <Anchor
              className="decoration-faint font-medium underline decoration-dashed underline-offset-4"
              href={link}
            >
              {link}
            </Anchor>
          ) : (
            link
          )}
        </li>
      ))}
    </ul>
  );
}
