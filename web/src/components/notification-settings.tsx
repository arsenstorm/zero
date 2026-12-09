import { useCallback, useState } from "react";
import type { AlertKind } from "../lib/alerts";
import {
  allow,
  type Permission,
  turn,
  turnKind,
  useKind,
  usePermission,
} from "../lib/notify";
import type { SettingId } from "../lib/settings-index";
import { Row, Section, Switch } from "./settings";

// The browser's notifications, this browser's own (lib/notify.ts): one switch for the browser's permission, asked for
// here on a click, never at load; then one per kind, each kept here too. While the browser's switch is off, the kinds'
// are off and disabled, the reason on hover.
const why: Record<Exclude<Permission, "on">, string> = {
  off: "Turn on Show notifications first.",
  ask: "Turn on Show notifications first: the browser asks you.",
  blocked:
    "The browser blocks them for this page: allow them in its site settings, left of the address.",
  unsupported: "This browser can't show notifications.",
};
// The browser's switch's own hover.
const own: Partial<Record<Permission, string>> = {
  ask: "The browser asks you first.",
  blocked: why.blocked,
  unsupported: why.unsupported,
};
const kinds: [SettingId, AlertKind, string][] = [
  ["notifyNeeds", "needsYou", "Notify when a task needs you"],
  ["notifyDone", "finished", "Notify when a task finishes"],
  ["notifyStuck", "trouble", "Notify when a task gets stuck"],
];

export function NotificationsSection() {
  const permission = usePermission();
  const [asking, setAsking] = useState(false);
  const change = useCallback(
    (on: boolean) => {
      if (permission !== "ask") {
        return turn(on);
      }
      setAsking(true);
      allow().finally(() => setAsking(false));
    },
    [permission]
  );
  const blocked = permission === "blocked" || permission === "unsupported";
  return (
    <Section title="Notifications" untitled>
      <Row
        detail="In this browser, while you're away from this page."
        title="Show notifications"
      >
        <Switch
          disabled={asking || blocked}
          label="Show notifications"
          on={permission === "on"}
          onChange={change}
          title={own[permission]}
        />
      </Row>
      {kinds.map(([id, kind, label]) => (
        <KindRow
          id={id}
          key={kind}
          kind={kind}
          label={label}
          reason={permission === "on" ? null : why[permission]}
        />
      ))}
    </Section>
  );
}

function KindRow({
  id,
  kind,
  label,
  reason,
}: {
  id: SettingId;
  kind: AlertKind;
  label: string;
  reason: string | null;
}) {
  const on = useKind(kind);
  const flip = useCallback((next: boolean) => turnKind(kind, next), [kind]);
  return (
    <Row setting={id}>
      <Switch
        disabled={!!reason}
        label={label}
        on={on && !reason}
        onChange={flip}
        title={reason ?? undefined}
      />
    </Row>
  );
}
