import { createFileRoute } from "@tanstack/react-router";
import { useEffect } from "react";
import { AskCard } from "../components/AskCard";
import { Composer } from "../components/Composer";
import { Conversation } from "../components/Conversation";
import { PhoneBar } from "../components/PhoneBar";
import { StateIcon } from "../components/StateIcon";
import { taskName } from "../lib/timeline";
import { askTask, useZero, zero } from "../lib/zero";

export const Route = createFileRoute("/t/$id")({ component: TaskPage });

function TaskPage() {
  const { id } = Route.useParams();
  const status = useZero((s) => s.status);
  const conversation = useZero((s) => s.conversations[id]);
  const row = useZero((s) => s.rows.find((r) => r.session === id));
  const asks = useZero((s) => s.asks);
  const sending = useZero((s) => s.sending);
  const open = asks.filter((a) => askTask(a) === id && a.state === "waiting");
  const mine = sending.filter((s) => s.session === id);

  // Opened: its latest items fetched, once connected.
  useEffect(() => {
    if (status === "ready") zero.recent(id).catch(() => {});
  }, [id, status]);

  const title = row?.task ?? (conversation ? taskName(conversation) : "");
  const working = conversation?.status === "working" || conversation?.status === "starting";
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title={title}>{row && <StateIcon state={row.own ?? row.state} />}</PhoneBar>
      {conversation ? (
        <Conversation conversation={conversation} sending={mine} />
      ) : (
        <div className="flex-1" aria-busy="true" />
      )}
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-3 px-3 pb-[max(12px,env(safe-area-inset-bottom))] md:px-10 md:pb-6">
        <AskCard asks={open} />
        <Composer
          key={id}
          label="Message"
          placeholder={working ? "Steer it while it works" : "Reply"}
          onSend={(text) => zero.send(id, text)}
        />
      </div>
    </div>
  );
}
