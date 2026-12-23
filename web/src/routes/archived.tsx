import { createFileRoute } from "@tanstack/react-router";
import { ArchivedTasks } from "../components/archived";
import { PhoneBar } from "../components/phone-bar";
import { Page } from "../components/ui/page";
import { ListHead, listColumn } from "../components/view";

export const Route = createFileRoute("/archived")({ component: ArchivedPage });

// Archived tasks as a page: a phone's, and where a link to them goes (components/archived.tsx has the list).
function ArchivedPage() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Archived tasks" />
      <Page className={`${listColumn} gap-3 md:gap-5`} width="list">
        <ListHead title="Archived tasks" />
        <ArchivedTasks />
      </Page>
    </div>
  );
}
