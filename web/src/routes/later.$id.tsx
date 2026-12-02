import { createFileRoute, Link, useNavigate } from "@tanstack/react-router";
import { Icon } from "../components/ui/icon";
import { useEffect, useState } from "react";
import { DeleteNote, pickUp } from "../components/Later";
import { startFrom } from "../components/NewTask";
import { Prose } from "../components/Prose";
import { PhoneBar } from "../components/PhoneBar";
import { CrumbLink, TopBar } from "../components/TopBar";
import { stamp } from "../lib/timeline";
import { errorText, type LaterItem, useZero, zero } from "../lib/zero";
import { ghost, primary } from "../components/ui/look";

export const Route = createFileRoute("/later/$id")({ component: LaterItemPage });

const pill = "inline-flex h-[22px] items-center rounded-full bg-selected px-2 text-[12px] font-medium text-muted";

// One item in full, as the Mac's: its note, the task it came from and when, its one main action (Resume task for a task
// saved whole, else Start a task from this), Keep for a suggestion, Done, and its removal: Dismiss a suggestion, Put back
// a task (on the board again, paused), Delete a note (asked first); then its links and everything behind it.
function LaterItemPage() {
  const { id } = Route.useParams();
  // A page of its own per item: nothing of the last one's (its item, an answer late for it) carries over.
  return <Item key={id} id={id} />;
}

function Item({ id }: { id: string }) {
  const status = useZero((s) => s.status);
  // Read again whenever the list is: zerod says Later changed.
  const listed = useZero((s) => s.later);
  const [item, setItem] = useState<LaterItem | null>(null);
  const [missing, setMissing] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const navigate = useNavigate();
  useEffect(() => {
    if (status !== "ready") return;
    if (!listed) zero.laterList().catch(() => {});
    zero.laterItem(id).then(
      (got) => {
        setItem(got);
        setMissing(null);
      },
      // Gone (deleted elsewhere, or never was): said so, not the item as it was.
      (e: Error) => {
        setItem(null);
        setMissing(e.message);
      },
    );
  }, [status, id, listed]);

  // Resume waits: the task's id is zerod's to give.
  async function act(what: string, run: () => Promise<unknown>) {
    setBusy(true);
    setError(null);
    try {
      await run();
    } catch (e) {
      setError(`Zero couldn't ${what}: ${errorText(e)}`);
    } finally {
      setBusy(false);
    }
  }
  // The rest shows at once, in the list this page reads (zero.guess); refused, it goes back and says why.
  function edit(what: string, fields: Record<string, unknown>) {
    setError(null);
    zero.later("edit", { item: id, ...fields }).then(
      (got) => setItem(got as LaterItem),
      (e) => setError(`Zero couldn't ${what}: ${errorText(e)}`),
    );
  }
  // Gone from the list at once, so back to it; refused, it comes back there and the Rail says why.
  function remove(what: string) {
    zero.later("delete", { item: id }).catch((e) => zero.fail(`Zero couldn't ${what}: ${errorText(e)}`));
    navigate({ to: "/later" });
  }

  // Done as the list has it: a click shows at once there (zero.guess), and here with it.
  const mine = listed?.find((i) => i.id === id);
  const done = mine?.done ?? item?.done;
  const suggested = mine?.suggested ?? item?.suggested;
  const waiting = !!item?.resume && !done;
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Later" back={{ to: "/later", label: "Later" }} />
      <TopBar crumbs={[<CrumbLink key="later" to="/later">Later</CrumbLink>]} title={missing ? "No such note" : (item?.note ?? null)} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-[832px] flex-col gap-4 px-4 pt-5 pb-10 md:px-9 md:pt-10">
          {missing ? (
            <p role="alert" className="pt-10 text-center text-[15px] text-muted">
              No such note: {missing}
            </p>
          ) : !item ? (
            <Icon name="loader" label="Loading" className="mx-auto mt-6 size-4 animate-spin text-muted" />
          ) : (
            <article aria-label={item.note} className="flex flex-col gap-4">
              <div className="flex flex-col gap-2">
                <h1 className={`text-[28px] leading-tight font-semibold text-balance ${done ? "text-muted line-through decoration-faint" : ""}`}>{item.note}</h1>
                <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px] text-muted">
                  {item.from && item.task && !waiting && (
                    <>
                      <Link to="/t/$id" params={{ id: item.from }} title="Open the task it came from" className="font-medium text-ink underline decoration-dashed decoration-faint underline-offset-4">
                        {item.task}
                      </Link>
                      <span aria-hidden>·</span>
                    </>
                  )}
                  <time dateTime={new Date(item.created * 1000).toISOString()} className="tabular-nums">
                    {suggested && !done ? "Suggested" : "Saved"} {stamp(item.created * 1000)}
                  </time>
                  {done && <span className={pill}>Done</span>}
                  {waiting && <span className={pill}>Task</span>}
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {waiting ? (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => act("resume it", async () => navigate({ to: "/t/$id", params: { id: await zero.resumeLater(item.id) } }))}
                    className={primary}
                  >
                    Resume task
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => {
                      startFrom(pickUp(item));
                      navigate({ to: "/new" });
                    }}
                    className={primary}
                  >
                    Start a task from this
                  </button>
                )}
                {suggested && (
                  <button type="button" onClick={() => edit("keep it", { keep: true })} title="Keep it in Later; otherwise it goes a week after it was saved" className={ghost}>
                    Keep
                  </button>
                )}
                {!waiting && !suggested && (
                  <button type="button" onClick={() => edit("mark it", { done: !done })} className={ghost}>
                    {done ? "Not done" : "Done"}
                  </button>
                )}
                <span className="flex-1" />
                {suggested ? (
                  <button type="button" onClick={() => remove("dismiss it")} className={ghost}>
                    Dismiss
                  </button>
                ) : waiting ? (
                  <button type="button" onClick={() => remove("put it back")} title="Back in the tasks, paused, and out of Later" className={ghost}>
                    Put back
                  </button>
                ) : (
                  <button type="button" onClick={() => setDeleting(true)} className={ghost}>
                    Delete…
                  </button>
                )}
              </div>
              {error && (
                <p role="alert" className="text-sm text-red">
                  {error}
                </p>
              )}
              {item.links.length > 0 && (
                <ul aria-label="Links" className="flex flex-col gap-0.5 text-sm">
                  {item.links.map((link) => (
                    // Room under the words: truncate clips, and the dashed underline sits 4 px below them.
                    <li key={link} className="truncate pb-1">
                      {/^https?:\/\//.test(link) ? (
                        <a href={link} target="_blank" rel="noreferrer" className="font-medium underline decoration-dashed decoration-faint underline-offset-4">
                          {link}
                        </a>
                      ) : (
                        link
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {item.files.length > 0 && (
                <ul aria-label="Files" className="flex flex-col gap-1 text-sm text-muted">
                  {item.files.map((file) => (
                    <li key={file} className="truncate">
                      {file.slice(file.lastIndexOf("/") + 1)}
                    </li>
                  ))}
                </ul>
              )}
              {item.artifact?.trim() && (
                <div className="prose-zero border-t border-stroke pt-4 text-[15px]">
                  <Prose text={item.artifact} />
                </div>
              )}
            </article>
          )}
        </div>
      </div>
      {item && <DeleteNote item={item} open={deleting} onOpenChange={setDeleting} onDeleted={() => navigate({ to: "/later" })} />}
    </div>
  );
}
