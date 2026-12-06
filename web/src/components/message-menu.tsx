import {
  createContext,
  type ReactElement,
  useCallback,
  useContext,
  useState,
} from "react";
import { padTitle, quoted } from "../lib/message";
import { errorText, zero } from "../lib/zero";
import { RowMenu } from "./ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  ShareItem,
} from "./ui/dropdown-menu";
import { Icon } from "./ui/icon";

// Quote in reply: the words into the task's composer, which its page gives (t.$id.tsx).
export const Quoting = createContext<((text: string) => void) | null>(null);

// On a phone 44 px tall to hit, around the same look.
const tile =
  "relative after:absolute after:-inset-y-2 after:inset-x-0 md:after:hidden flex size-7 items-center justify-center rounded-md text-muted transition-colors duration-150 hover:bg-hover hover:text-ink md:size-5";

// Under a message (yours or an answer), as the Mac's MessageBlock: Rewind (yours), Copy, and a menu with Copy, Quote in reply and Save
// to a scratchpad. Shown on hover, focus or while its menu is open, always on a touch screen; its room is kept, so
// nothing moves as the pointer passes. The parent is `group/message`.
// `rewind`: one of yours, gone back to (rewind.tsx).
export function MessageActions({
  text,
  rewind,
}: {
  text: string;
  rewind?: () => void;
}) {
  const quote = useContext(Quoting);
  const [copied, setCopied] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const copy = useCallback(
    () =>
      navigator.clipboard?.writeText(text).then(
        () => {
          setCopied(true);
          return setTimeout(() => setCopied(false), 1500);
        },
        () => undefined
      ),
    [text]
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
  return (
    <>
      <span className="flex items-center opacity-0 transition-opacity duration-150 group-hover/message:opacity-100 focus-within:opacity-100 has-data-popup-open:opacity-100 pointer-coarse:opacity-100">
        {rewind ? (
          <button
            aria-label="Rewind to here"
            className={tile}
            onClick={rewind}
            title="Rewind to here (Esc twice)"
            type="button"
          >
            <Icon className="size-[13px]" name="undo" />
          </button>
        ) : null}
        <button
          aria-label={copied ? "Copied" : "Copy message"}
          className={tile}
          onClick={copy}
          title="Copy"
          type="button"
        >
          <Icon className="size-[13px]" name={copied ? "check" : "copy"} />
        </button>
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label="Message actions"
            className={tile}
            title="More"
          >
            <Icon className="size-[13px]" name="dots" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            <DropdownMenuItem onClick={copy}>
              <Icon name="copy" />
              Copy
            </DropdownMenuItem>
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
          </DropdownMenuContent>
        </DropdownMenu>
      </span>
      {said ? (
        <span className="text-muted truncate text-[13px]" role="status">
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
