import { useCallback, useEffect, useRef, useState } from "react";
import {
  budgetChoices,
  idleChoices,
  type LimitRow,
  type Limits,
  limitRows,
  limitsLine,
  workChoices,
} from "../lib/machine-limits";
import { outcome } from "../lib/settings";
import { useZero, zero } from "../lib/zero";
import { Choice, Row, Section } from "./settings";

type Change = Partial<
  Pick<Limits, "memoryBudget" | "heavyWorkOn" | "serverIdleMinutes">
>;

// Settings › Machines: how much memory each machine's tasks may use, and the machine their heavy work goes to instead
// (zerod's budget.rs). Any machine's, set from here. zerod says no change of them: read every 10 s while on the page.
export function MachineLimits() {
  const ready = useZero((s) => s.status === "ready");
  const devices = useZero((s) => s.devices);
  const [all, setAll] = useState<Limits[]>([]);
  const [error, setError] = useState<string | null>(null);
  // A read sent before the last change was saved answers with the limits before it: dropped.
  const changed = useRef<number>(0);
  const read = useCallback(() => {
    const at = changed.current;
    return zero.call("machineLimits").then(
      (list) => {
        if (at === changed.current) {
          setAll(list as Limits[]);
        }
      },
      // A zerod from before the op: no section.
      () => undefined
    );
  }, []);
  useEffect(() => {
    if (!ready) {
      return;
    }
    read();
    const every = setInterval(read, 10_000);
    return () => clearInterval(every);
  }, [ready, read]);
  const rows = limitRows(all, devices ?? []);
  const save = useCallback(
    async (row: LimitRow, change: Change) => {
      changed.current += 1;
      // Shown at once; refused, the read after it puts it back.
      setAll((was) => [
        ...was.filter((l) => l.device !== row.key),
        { ...row.limits, ...change },
      ]);
      await outcome(
        zero.call("setMachineLimits", {
          args: { ...change, ...(row.me ? {} : { machine: row.key }) },
        }),
        "set its limits",
        setError
      );
      changed.current += 1;
      read();
    },
    [read]
  );
  if (!rows.length) {
    return null;
  }
  return (
    <Section title="Memory and heavy work">
      {rows.map((row) => (
        <Machine key={row.key} row={row} rows={rows} save={save} />
      ))}
      <li
        className="text-muted py-3 text-sm text-pretty"
        role={error ? "alert" : undefined}
      >
        {error ??
          "Heavy work means browsers, tests, builds and dev servers. Agents are told to run it where you choose. An unused dev server sleeps, and opening its zero.test address wakes it. A localhost address doesn't. On a machine where zero.test addresses don't work yet, servers never sleep."}
      </li>
    </Section>
  );
}

function Machine({
  row,
  rows,
  save,
}: {
  row: LimitRow;
  rows: LimitRow[];
  save: (row: LimitRow, change: Change) => void;
}) {
  const budget = useCallback(
    (bytes: number) => save(row, { memoryBudget: bytes || null }),
    [save, row]
  );
  const work = useCallback(
    (key: string) => save(row, { heavyWorkOn: key || null }),
    [save, row]
  );
  const idle = useCallback(
    (minutes: number) => save(row, { serverIdleMinutes: minutes }),
    [save, row]
  );
  return (
    <Row detail={limitsLine(row.limits)} title={row.name}>
      {/* A line of their own under the name: beside it, three leave it and its limit no room. */}
      <div className="flex w-full flex-wrap gap-2">
        <Choice
          choices={budgetChoices(row.limits.memoryBudget)}
          label={`Memory for tasks on ${row.name}`}
          onChange={budget}
          value={row.limits.memoryBudget ?? 0}
        />
        {rows.length > 1 || row.limits.heavyWorkOn ? (
          <Choice
            choices={workChoices(row, rows)}
            label={`Where heavy work from ${row.name} runs`}
            onChange={work}
            value={row.limits.heavyWorkOn ?? ""}
          />
        ) : null}
        <Choice
          choices={idleChoices(row.limits.serverIdleMinutes ?? 15)}
          label={`When dev servers on ${row.name} sleep`}
          onChange={idle}
          value={row.limits.serverIdleMinutes ?? 15}
        />
      </div>
    </Row>
  );
}
