import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { LaterMenu, pickUp, resume } from "../components/Later";
import { startFrom } from "../components/NewTask";
import { PhoneBar } from "../components/PhoneBar";
import { Prose } from "../components/Prose";
import { CrumbLink, TopBar } from "../components/TopBar";
import { Anchor } from "../components/ui/anchor";
import { primary } from "../components/ui/look";
import { Skeleton } from "../components/ui/skeleton";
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

const pill =
  "inline-flex h-[22px] items-center rounded-full bg-selected px-2 text-[12px] font-medium text-muted";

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
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-4 px-4 pt-5 pb-10 md:px-9 md:pt-10">
          {missing ? (
            <p
              className="text-muted pt-10 text-center text-[15px]"
              role="alert"
            >
              Zero can't open this note: {missing}
            </p>
          ) : (
            // Until zerod has it (a note just made, or read on opening): its shape, from a sample.
            <Skeleton data={item} label="Loading the note" sample={sample}>
              {(shown) => (
                <article
                  aria-label={shown.note}
                  className="flex flex-col gap-4"
                >
                  <div className="flex flex-col gap-2">
                    <h1
                      className={`text-[28px] leading-tight font-semibold text-balance ${done ? "text-muted decoration-faint line-through" : ""}`}
                    >
                      {shown.note}
                    </h1>
                    <p className="text-muted flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px]">
                      {shown.from && shown.task && !waiting && (
                        <>
                          <Link
                            className="text-ink decoration-faint font-medium underline decoration-dashed underline-offset-4"
                            params={{ id: shown.from }}
                            title="Open the task it came from"
                            to="/t/$id"
                          >
                            {/* A resumed task's name is the title: the link says what became of it (C-3). */}
                            {shown.resume ? "Resumed" : shown.task}
                          </Link>
                          <span aria-hidden>·</span>
                        </>
                      )}
                      <time
                        className="tabular-nums"
                        dateTime={new Date(shown.created * 1000).toISOString()}
                      >
                        {suggested && !done ? "Suggested" : "Saved"}{" "}
                        {stamp(shown.created * 1000)}
                      </time>
                      {done && !shown.resume && (
                        <span className={pill}>Done</span>
                      )}
                      {waiting ? <span className={pill}>Task</span> : null}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {waiting ? (
                      <button
                        className={primary}
                        onClick={() => resume(shown, navigate)}
                        type="button"
                      >
                        Resume task
                      </button>
                    ) : (
                      <button
                        className={primary}
                        onClick={() => {
                          startFrom(pickUp(shown));
                          navigate({ to: "/new" });
                        }}
                        type="button"
                      >
                        Start a task from this
                      </button>
                    )}
                  </div>
                  {shown.links.length > 0 && (
                    <ul
                      aria-label="Links"
                      className="flex flex-col gap-0.5 text-sm"
                    >
                      {shown.links.map((link) => (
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
                  )}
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
                    <div className="prose-zero border-stroke border-t pt-4 text-[15px]">
                      <Prose text={shown.artifact} />
                    </div>
                  )}
                </article>
              )}
            </Skeleton>
          )}
        </div>
      </div>
    </div>
  );
}
