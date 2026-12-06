import { createFileRoute } from "@tanstack/react-router";
import { ArchivedTasks } from "../components/archived";
import { PhoneBar } from "../components/phone-bar";

export const Route = createFileRoute("/archived")({ component: ArchivedPage });

// Archived tasks as a page: a phone's, and where a link to them goes (components/archived.tsx has the list).
function ArchivedPage() {
  return (
    <div className="flex h-full flex-col">
      <PhoneBar title="Archived tasks" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full max-w-[832px] flex-col gap-4 px-3 pt-4 pb-10 md:px-9 md:pt-10">
          <h1 className="text-[28px] leading-tight font-semibold max-md:hidden">
            Archived tasks
          </h1>
          <ArchivedTasks />
        </div>
      </div>
    </div>
  );
}
