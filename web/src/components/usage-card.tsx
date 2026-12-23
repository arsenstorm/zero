import { byCli, middle, type Usage, usageDetails } from "../lib/rail";
import type { SignIn } from "../lib/zero";
import { UsageRing } from "./rail";
import { floating } from "./ui/look";

interface Row {
  signin: SignIn;
  usage: Usage;
}

// The rail's usage card, loaded on the ring's first hover: every account's use, by agent. `flat`: inside a menu (the
// phone drawer's account menu), the menu its card.
export default function UsageCard({
  rows,
  now,
  flat = false,
}: {
  rows: Row[];
  now: number;
  flat?: boolean;
}) {
  return (
    <div
      className={
        flat
          ? "flex flex-col gap-2.5 px-2.5 py-1.5"
          : `${floating} flex w-[max(234px,calc(var(--sidebar-width)-16px))] flex-col gap-2.5 p-3`
      }
    >
      {byCli(rows).map((group) => (
        <section
          aria-label={cliName(group[0].signin.cli)}
          className="flex flex-col gap-1"
          key={group[0].signin.cli}
        >
          <h3 className="text-muted text-[11px] font-medium">
            {cliName(group[0].signin.cli)}
          </h3>
          {group.map(({ signin, usage }) => (
            <UsageAccount
              key={signin.id}
              now={now}
              signin={signin}
              usage={usage}
            />
          ))}
        </section>
      ))}
    </div>
  );
}

const cliName = (cli: string) =>
  ({ claude: "Claude Code", codex: "Codex", opencode: "OpenCode" })[cli] ?? cli;

// An account in the usage card: its ring and name; its windows, their resets and how old the figures are, on hover.
function UsageAccount({ signin, usage, now }: Row & { now: number }) {
  const details = usageDetails(usage, now);
  return (
    <div className="flex h-8 items-center gap-2" title={details}>
      <UsageRing cli={signin.cli} now={now} usage={usage} />
      <span className="truncate text-[12px] font-medium" title={signin.label}>
        {middle(signin.label)}
      </span>
      <span className="sr-only">{details}</span>
    </div>
  );
}
