import { createFileRoute } from "@tanstack/react-router";
import { ArchivedTasks } from "../components/archived";
import { PhoneBar } from "../components/phone-bar";
import { pageTitle } from "../components/ui/look";
import { Page } from "../components/ui/page";

export const Route = createFileRoute("/archived")({ component: ArchivedPage });

// Archived tasks as a page: a phone's, and where a link to them goes (components/archived.tsx has the list).
function ArchivedPage() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Archived tasks" />
      <Page className="gap-4" width="list">
        <h1 className={`${pageTitle} max-md:hidden`}>Archived tasks</h1>
        <ArchivedTasks />
      </Page>
    </div>
  );
}
