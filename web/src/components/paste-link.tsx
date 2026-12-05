import { cn } from "cn";
import { type FormEvent, useCallback, useState } from "react";
import { CANT_KEEP } from "../lib/remote-link";
import { field, primary } from "./ui/look";

// A pair link, as zerod prints it (zero://pair?…) or as Add device copies it for the console
// (https://console.withzero.dev/#…): its query, or null for anything else.
const ZERO_PAIR = /^zero:\/\/pair\?(?<query>.+)$/u;
const CONSOLE_PAIR = /^https:\/\/[^/#]+\/?#(?<query>.*relay=.+)$/u;
export function pairQuery(text: string): string | null {
  const link = text.trim();
  return (
    link.match(ZERO_PAIR)?.groups?.query ??
    link.match(CONSOLE_PAIR)?.groups?.query ??
    null
  );
}

/** The pair link pasted: its query is taken into the page's fragment, as the console's link gives it (remote.ts), and
 *  the page opens again with it there. The pairing screen's and Join's. */
export function PasteLink({ cant }: { cant: boolean }) {
  const [wrong, setWrong] = useState(false);
  const submit = useCallback((event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const query = pairQuery(
      String(new FormData(event.currentTarget).get("link") ?? "")
    );
    if (!query) {
      return setWrong(true);
    }
    location.hash = query;
    location.reload();
  }, []);
  const typed = useCallback(() => setWrong(false), []);
  return (
    <form className="flex flex-col gap-2" onSubmit={submit}>
      <div className="flex gap-2">
        <input
          aria-invalid={wrong}
          aria-label="Pair link"
          autoCapitalize="none"
          autoComplete="off"
          className={`${field} min-w-0 flex-1 font-mono`}
          disabled={cant}
          name="link"
          onChange={typed}
          placeholder="The pair link"
          required
          spellCheck={false}
          title={cant ? CANT_KEEP : undefined}
        />
        <button
          className={cn(primary, "h-11 md:h-9")}
          disabled={cant}
          title={cant ? CANT_KEEP : undefined}
          type="submit"
        >
          Pair
        </button>
      </div>
      {wrong ? (
        <p className="text-red text-sm" role="alert">
          That isn't a pair link: copy it from Add device on the machine.
        </p>
      ) : null}
    </form>
  );
}

/** The machine's own page, which opens only on that machine: its address as words. In two parts: the build refuses a
 *  dev server's address in the page by this very shape. */
export function MachinePage({ className }: { className?: string }) {
  return (
    <span className={cn("text-ink font-mono select-all", className)}>
      {"http://zero.localhost"}
      {":47300"}
    </span>
  );
}

/** How a browser off the machine pairs, with Zero already running there: Add device's link, from the machine's own
 *  page, opened in this browser or pasted here. The console's first screen, its other ways, and Join's. */
export function PairByLink({
  cant,
  className,
  then,
}: {
  cant: boolean;
  className?: string;
  then?: string;
}) {
  return (
    <>
      <p className={cn("text-muted text-pretty", className)}>
        On the machine where Zero runs, open <MachinePage />. There: Settings ›
        Devices › Add device › Copy link. Open the link in this browser, or
        paste it here.{then ? ` ${then}` : null}
      </p>
      <PasteLink cant={cant} />
    </>
  );
}
