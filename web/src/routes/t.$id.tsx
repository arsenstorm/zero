import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { AskCard } from "../components/AskCard";
import { Composer } from "../components/Composer";
import { Conversation } from "../components/Conversation";
import { IssueStrip } from "../components/IssueStrip";
import { PhoneBar } from "../components/PhoneBar";
import { StateIcon } from "../components/StateIcon";
import { TaskMenu } from "../components/TaskMenu";
import { Workers } from "../components/Workers";
import { taskName } from "../lib/timeline";
import { askTask, nameOf, placeOf, teamOf, useZero, waiting, zero } from "../lib/zero";

export const Route = createFileRoute("/t/$id")({ component: TaskPage });

function TaskPage() {
  const { id } = Route.useParams();
  const status = useZero((s) => s.status);
  const conversation = useZero((s) => s.conversations[id]);
  const row = useZero((s) => s.rows.find((r) => r.session === id));
  const tasks = useZero((s) => s.tasks);
  // A worker: its lead's row, for its name and the worker's own state there.
  const lead = useZero((s) => {
    const at = placeOf(s.tasks, id);
    return at ? s.rows.find((r) => r.session === at.lead) : undefined;
  });
  const asks = useZero((s) => s.asks);
  const sending = useZero((s) => s.sending);
  // As the Mac's dock, but an approval's copy in the inbox shows here as the approval itself; a provider question's
  // copy stays, as the web draws no card of its own for those.
  const approvals = conversation?.approvals ?? [];
  const open = asks.filter(
    (a) => askTask(a) === id && waiting(a) && !approvals.some((p) => p.id === a.request),
  );
  const mine = sending.filter((s) => s.session === id);

  // Opened: its latest items fetched, once connected.
  const [missing, setMissing] = useState<string | null>(null);
  useEffect(() => {
    setMissing(null);
    if (status === "ready") zero.recent(id).catch((e: Error) => setMissing(e.message));
  }, [id, status]);
  // Archived while open (from the Mac, or another tab): its conversation leaves the store, and so does the page.
  const loaded = useRef<string | null>(null);
  useEffect(() => {
    if (conversation) loaded.current = id;
    else if (loaded.current === id && status === "ready") setMissing("it was archived.");
  }, [id, status, !conversation]);

  const own = tasks.find((t) => t.id === id);
  const name = row?.task ?? (conversation ? taskName(conversation) : own ? nameOf(own) : "");
  const state = row ? (row.own ?? row.state) : lead?.team?.find((m) => m.session === id)?.state;
  const working = conversation?.status === "working" || conversation?.status === "starting";
  const busy = working || conversation?.status === "waiting";
  return (
    <div className="flex h-full flex-col">
      <PhoneBar
        title={name}
        lead={lead?.task}
        actions={
          <>
            {row && <Workers lead={row} />}
            {conversation && <TaskMenu id={id} name={name} workers={teamOf(tasks, id).length} />}
          </>
        }
      >
        {state && <StateIcon state={state} />}
      </PhoneBar>
      {conversation ? (
        <div className="relative flex min-h-0 flex-1 flex-col">
          <Conversation conversation={conversation} sending={mine} />
          {conversation.issues?.length ? <IssueStrip key={id} issues={conversation.issues} /> : null}
        </div>
      ) : missing ? (
        <p role="alert" className="flex-1 px-6 pt-10 text-center text-[15px] text-muted">
          Zero can't open this task: {missing}
        </p>
      ) : (
        <div className="flex-1" aria-busy="true" />
      )}
      {!missing && (
        <div className="mx-auto flex w-full max-w-[832px] flex-col gap-3 px-3 pb-[max(12px,env(safe-area-inset-bottom))] md:px-9 md:pb-6">
          <AskCard asks={open} approvals={approvals} session={id} said={conversation?.items.findLast((i) => i.kind.type === "agent")?.id} />
          <Composer
            key={id}
            label="Message"
            placeholder={working ? "Steer it while it works" : "Reply"}
            onSend={(text, images, previews) => zero.send(id, text, images, previews)}
            upload={(file) => zero.upload(file)}
            onStop={busy ? () => zero.interrupt(id) : undefined}
          />
        </div>
      )}
    </div>
  );
}
