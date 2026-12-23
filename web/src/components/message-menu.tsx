import {
  createContext,
  type ReactElement,
  type ReactNode,
  useCallback,
  useContext,
  useState,
} from "react";
import { useCopied } from "../lib/copy";
import { padTitle, quoted } from "../lib/message";
import { errorText, zero } from "../lib/zero";
import { RowMenu } from "./ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// Quote in reply: the words into the task's composer, which its page gives (t.$id.tsx).
export const Quoting = createContext<((text: string) => void) | null>(null);

// 32 px, radius 8, an 18 px icon (Paper Reply). On a phone 44 px tall to hit, around the same look. The row sets the
// icons' colour; the pointer's button (or the open menu's) fills and darkens.
const tile =
  "relative after:absolute after:-inset-y-1.5 after:inset-x-0 md:after:hidden flex size-8 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover hover:text-ink data-popup-open:bg-hover data-popup-open:text-ink";

// Under a message, as ChatGPT's. Under a reply: Copy and "…" (Quote in reply, Save to a scratchpad, Copy link to
// message, Share, Rewind to here), at rest faint on every reply, darker under the pointer, then its time
// (`time`); under the user's own (`mine`): Copy and Rewind to here, on hover only, its room kept. Always shown on a
// touch screen. The parent is `group/message`.
// `link`: the task's page at it. `rewind`: going back to it (yours) or to past it (a reply, rewind.tsx).
export function MessageActions({
  text,
  link,
  rewind,
  mine,
  time,
}: {
  text: string;
  link?: string;
  rewind?: () => void;
  mine?: boolean;
  time?: ReactNode;
}) {
  const quote = useContext(Quoting);
  const [copied, copyText] = useCopied();
  const [said, setSaid] = useState<string | null>(null);
  const copy = useCallback(() => copyText(text), [copyText, text]);
  const copyLink = useCallback(
    () => link && navigator.clipboard?.writeText(link).catch(() => undefined),
    [link]
  );
  const save = useCallback(() => {
    setSaid(null);
    zero
      .pad("create", {
        title: padTitle(text),
        folder: "Saved",
        content: text,
        workspace: zero.state.workspace,
      })
      .then(
        // Said for a moment, as Copied is; a failure stays until the next try.
        () => {
          setSaid("Saved to Scratchpads › Saved");
          return setTimeout(() => setSaid(null), 3000);
        },
        (e) => setSaid(`Zero couldn't save it: ${errorText(e)}`)
      );
  }, [text]);
  const quoteIt = useCallback(() => quote?.(quoted(text)), [quote, text]);
  const shown = mine
    ? "-mr-[7px] text-muted opacity-0 group-hover/message:opacity-100 focus-within:opacity-100 has-data-popup-open:opacity-100 pointer-coarse:opacity-100"
    : "-ml-[7px] text-faint group-hover/message:text-muted focus-within:text-muted has-data-popup-open:text-muted";
  return (
    <>
      <span
        className={`flex items-center transition-[opacity,color] duration-150 ${shown}`}
      >
        <button
          aria-label={copied ? "Copied" : "Copy message"}
          className={tile}
          onClick={copy}
          title="Copy"
          type="button"
        >
          <Icon className="size-[18px]" name={copied ? "check" : "copy"} />
        </button>
        {mine && rewind ? (
          <button
            aria-label="Rewind to here"
            className={tile}
            onClick={rewind}
            title="Rewind to here (Esc twice)"
            type="button"
          >
            <Icon className="size-[18px]" name="undo" />
          </button>
        ) : null}
        {mine ? null : (
          <DropdownMenu>
            <DropdownMenuTrigger
              aria-label="Message actions"
              className={tile}
              title="More"
            >
              <Icon className="size-[18px]" name="dots" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start">
              {quote && (
                <DropdownMenuItem onClick={quoteIt}>
                  <Icon name="quote" />
                  Quote in reply
                </DropdownMenuItem>
              )}
              <DropdownMenuItem onClick={save}>
                <Icon name="note-3" />
                Save to a scratchpad
              </DropdownMenuItem>
              {link ? (
                <DropdownMenuItem onClick={copyLink}>
                  <Icon name="link" />
                  Copy link to message
                </DropdownMenuItem>
              ) : null}
              <ShareItem text={text} url={link} />
              {rewind ? (
                <>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem onClick={rewind}>
                    <Icon name="undo" />
                    Rewind to here
                  </DropdownMenuItem>
                </>
              ) : null}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </span>
      {time && !mine ? (
        <span className="text-faint shrink-0 pl-1.5 text-[13px] leading-[18px] whitespace-nowrap tabular-nums opacity-0 transition-opacity duration-150 group-focus-within/message:opacity-100 group-hover/message:opacity-100 group-has-data-popup-open/message:opacity-100 pointer-coarse:opacity-100">
          {time}
        </span>
      ) : null}
      {said ? (
        <span className="text-muted truncate pl-1.5 text-[13px]" role="status">
          {said}
        </span>
      ) : null}
    </>
  );
}

/** A message's right-click: Copy message, Copy link to message (`link`: the task's page at it), Rewind to here (yours),
 *  under what the click is on (selected words, a link, an image). A long press selects, as text does. */
export function MessageRowMenu({
  text,
  link,
  rewind,
  children,
}: {
  text: string;
  link?: string;
  rewind?: () => void;
  children: ReactElement;
}) {
  const copyText = useCallback(
    () => navigator.clipboard?.writeText(text).catch(() => undefined),
    [text]
  );
  const copyLink = useCallback(
    () => link && navigator.clipboard?.writeText(link).catch(() => undefined),
    [link]
  );
  const items = (
    <>
      <DropdownMenuItem onClick={copyText}>
        <Icon name="copy" />
        Copy message
      </DropdownMenuItem>
      {link ? (
        <DropdownMenuItem onClick={copyLink}>
          <Icon name="link" />
          Copy link to message
        </DropdownMenuItem>
      ) : null}
      <ShareItem text={text} url={link} />
      {rewind ? (
        <DropdownMenuItem onClick={rewind}>
          <Icon name="undo" />
          Rewind to here
        </DropdownMenuItem>
      ) : null}
    </>
  );
  return (
    <RowMenu items={items} text>
      {children}
    </RowMenu>
  );
}
