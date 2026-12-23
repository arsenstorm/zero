import {
  type ChangeEvent,
  type ClipboardEvent,
  type FormEvent,
  type KeyboardEvent as KeyEvent,
  lazy,
  type ReactNode,
  type Ref,
  Suspense,
  type SyntheticEvent,
  type UIEvent,
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { insertAt } from "../lib/add";
import { haptic } from "../lib/app-shell";
import { onHanded, takeHanded } from "../lib/handed";
import { keys, pressed } from "../lib/keys";
import { coarsePointer } from "../lib/media";
import { givenBack, keptWith, sendButton } from "../lib/message";
import {
  COMMANDS,
  sourcesReader,
  suggestions,
  suggestsFiles,
  take,
  type Word,
  wordAt,
} from "../lib/suggest";
import {
  compact,
  FILES,
  kindOf,
  namedIn,
  naming,
  removed,
  shifted,
  tokenOf,
} from "../lib/tokens";
import { CONTROLS, COVERS, FIELDS, keyGoes } from "../lib/typing";
import { MESSAGE_SIDE, useZero, zero } from "../lib/zero";
import {
  type Attached,
  Attachments,
  byPath,
  DropCover,
  keepFailure,
  kindOfPath,
  openPreview,
  pastedFiles,
  takeFiles,
  type Upload,
  uploading,
  useFileDrop,
} from "./attachments";
import { Suggestions, tray } from "./suggestions";
import { Icon } from "./ui/icon";
import { Popover, PopoverContent, PopoverTrigger } from "./ui/popover";
import { Tooltip, TooltipContent, TooltipTrigger } from "./ui/tooltip";

// The + menu, loaded as it first opens: not on the first screen.
const AddMenu = lazy(() => import("./add-menu"));

const MAC_IPHONE_IPAD = /Mac|iPhone|iPad/u;

// The box a message is written in: Enter sends (Shift+Enter for a new line, and on touch the return key is a
// new line, the button sends), the box emptied at once and given back if it couldn't go. While the agent works
// (`onStop`), the button stops it, words in the box or not, as the Mac's, and so does ⌘. (Ctrl+. elsewhere). Where it
// queues (`onQueue`), Enter queues the words for after the turn, and ⌘Enter (Ctrl+Enter elsewhere) sends them now, to
// steer it. On touch, where the return key is a new line, words in the box make the button Queue: the only way to send.
export function Composer({
  placeholder,
  onSend,
  onQueue,
  onStop,
  stopTip,
  confirm,
  ref,
  autoFocus,
  children,
  label,
  draft,
  upload,
  session,
  disabled,
  offline,
  onProblem,
  band,
  end,
  takes,
}: {
  placeholder: string;
  // With the paths of its images and their previews in this browser, where `upload` is given. `recorded`: called once
  // zerod has the message (its item is in the conversation), which may be well before the call answers.
  onSend: (
    text: string,
    images: string[],
    previews: string[],
    recorded?: () => void
  ) => unknown;
  onQueue?: (
    text: string,
    images: string[],
    previews: string[]
  ) => Promise<unknown>;
  onStop?: () => Promise<unknown>;
  // Stop's tip, when it says more than "Stop" (a message of the user's waits in the CLI).
  stopTip?: string;
  // Asked before the words leave the box (a paused task: resume, or queue); false keeps them there.
  confirm?: () => Promise<boolean>;
  // `put`: words (and kept images, by path and preview) back into the box, before what's written there.
  // `take`: those words out of the box again, if it still holds just them (a rewind undone).
  // `quote`: words after what's written there, a blank line between (the Mac's DraftBox.quote).
  ref?: Ref<{
    put: (text: string, images: { path: string; preview?: string }[]) => void;
    quote: (text: string) => void;
    take: (text: string) => void;
    focus: () => void;
  }>;
  autoFocus?: boolean;
  children?: ReactNode;
  label: string;
  // Where the words are kept beyond this box: a box that replaces it starts from them, the caret at their end.
  draft?: {
    get: () => string;
    set: (text: string) => void;
    images?: () => string[];
    setImages?: (paths: string[]) => void;
  };
  // Where given, files of any kind come in by paste, drop or the attach button, each kept on the Mac at once.
  upload?: Upload;
  // A task's box: its folder's files and folders can go in by path (the + menu).
  session?: string;
  // Off in place, its placeholder saying why (no line of its own: nothing moves).
  disabled?: boolean;
  // Sending off, typing on (the link lost): why, as the placeholder, or as a line under the words once there are some.
  offline?: string;
  // Where a refusal is said instead of a line under the words (the task page draws it out of the flow).
  onProblem?: (problem: string | null) => void;
  // The place chips under the box: where it works (a task's folder and branch, New task's picks).
  band?: ReactNode;
  // The row's right end, before Send: the model's chip.
  end?: ReactNode;
  // Whose files handed in from outside it attach here (lib/handed.ts): a task's id, or "new".
  takes?: string;
}) {
  // A draft's attachments each have their token in its words (one kept before the tokens gets them).
  const [text, setTextHere] = useState(() =>
    naming(draft?.get() ?? "", (draft?.images?.() ?? []).map(kindOfPath))
  );
  const setText = useCallback(
    (next: string) => {
      setTextHere(next);
      draft?.set(next);
    },
    [draft]
  );
  const [error, setError] = useState<string | null>(null);
  // Why the last attach left a file out: too large, or not a kind taken.
  const [refused, setRefused] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const begin = useSendTurns(setSending);
  const [adding, setAdding] = useState(false);
  // Words from the + menu, at the caret; the box focused after them.
  const insert = useCallback(
    (words: string) => {
      const el = box.current;
      const put = insertAt(
        text,
        el?.selectionStart ?? text.length,
        el?.selectionEnd ?? text.length,
        words
      );
      setText(put.text);
      setAdding(false);
      requestAnimationFrame(() => {
        box.current?.focus();
        box.current?.setSelectionRange(put.caret, put.caret);
      });
    },
    [text, setText]
  );
  const [files, setFiles] = useState<Attached[]>(() =>
    (draft?.images?.() ?? []).map((path) => byPath(path))
  );
  // The draft's images, by the paths they're kept under (one still uploading isn't kept yet).
  const paths = files.flatMap((a) => (a.path ? [a.path] : [])).join("\n");
  const keepImages = useEffectEvent((kept: string[]) =>
    draft?.setImages?.(kept)
  );
  // One come back by its path alone (a draft's after a reload): its picture from the machine. The files as they are
  // when the paths change: a picture coming in is no reason to read them again.
  // ponytail: this machine's only, and no picture for a video; another machine's task shows the empty tile.
  const readPictures = useEffectEvent(() => {
    for (const a of files) {
      if (a.preview || !a.path || kindOf(a.file.type) !== "Image") {
        continue;
      }
      zero.image(a.path, MESSAGE_SIDE, { session }).then(
        (preview) =>
          setFiles((all) =>
            all.map((b) =>
              b.id === a.id && !b.preview ? { ...b, preview } : b
            )
          ),
        () => undefined
      );
    }
  });
  useEffect(() => {
    keepImages(paths ? paths.split("\n") : []);
    readPictures();
  }, [paths]);
  const box = useRef<HTMLTextAreaElement | null>(null);
  // "/" or "@" at the start of the word at the caret: what it offers, over the box (lib/suggest.ts). Esc closes it
  // until the words or the caret change.
  const {
    word,
    setWord,
    setSelected,
    offered,
    loadingLoops,
    suggesting,
    at,
    listId,
    activeOption,
    look,
  } = useSuggest(session);
  const fieldId = useId();
  const pick = useCallback(
    (i: number) => {
      if (!(word && offered[i])) {
        return;
      }
      const put = take(text, word, offered[i].insert);
      setText(put.text);
      setWord(null);
      requestAnimationFrame(() => {
        box.current?.focus();
        box.current?.setSelectionRange(put.caret, put.caret);
      });
    },
    [word, offered, text, setText, setWord]
  );
  // Whether the key was the list's: arrows move, Tab or Return takes, Esc closes it and keeps the words.
  const suggestionKey = useCallback(
    (e: KeyEvent<HTMLTextAreaElement>) => {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const step = e.key === "ArrowDown" ? 1 : -1;
        setSelected(Math.max(0, Math.min(offered.length - 1, at + step)));
        return true;
      }
      if (offered.length && takesSuggestion(e)) {
        e.preventDefault();
        pick(at);
        return true;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setWord(null);
        return true;
      }
      return false;
    },
    [offered, at, pick, setSelected, setWord]
  );
  const picker = useRef<HTMLInputElement | null>(null);
  // The + menu opens over the whole card, at its width, as the Mac's.
  const card = useRef<HTMLFormElement | null>(null);
  const picks = useRef<HTMLDivElement | null>(null);
  const [cut, setCut] = useState<Cut>("none");
  // More words above what the box shows.
  const [above, setAbove] = useState(false);
  // Two rows (the words over the tools) once the words outgrow the pill's one line; one again once the box is empty.
  const [wide, setWide] = useState(false);
  // As the row or what's in it changes size (a longer model name, a turned phone), and as picks come or go.
  useEffect(() => {
    const row = picks.current;
    if (!row) {
      return;
    }
    const watch = new ResizeObserver(() => setCut(cutOf(row)));
    const observe = () => {
      watch.disconnect();
      watch.observe(row);
      for (const option of row.children) {
        watch.observe(option);
      }
    };
    observe();
    const changed = new MutationObserver(observe);
    changed.observe(row, { childList: true });
    return () => {
      changed.disconnect();
      watch.disconnect();
    };
  }, []);

  const settle = useCallback(
    (id: string, change: Partial<Attached>) =>
      setFiles((current) =>
        current.map((a) => (a.id === id ? { ...a, ...change } : a))
      ),
    []
  );
  // A failed upload's Retry: the same file again, from the parts not yet kept.
  const retry = useCallback(
    (id: string) => {
      const failed = files.find((a) => a.id === id);
      if (upload && failed) {
        settle(id, uploading(failed.file, id, upload, settle));
      }
    },
    [files, upload, settle]
  );
  // Whether any files were taken; one too large or not a kind taken is left, and said so.
  const attach = useCallback(
    (list: Iterable<File>) => {
      if (!upload) {
        return false;
      }
      const { added, refused: why } = takeFiles(list, upload, settle);
      if (why !== null || added.length) {
        setRefused(why);
      }
      if (!added.length) {
        return false;
      }
      setFiles((current) => [...current, ...added]);
      // Each leaves its token in the words at the caret: the sentence there is about it.
      insert(
        added
          .map((a, i) => tokenOf(files.length + i + 1, kindOf(a.file.type)))
          .join(" ")
      );
      return true;
    },
    [upload, files, insert, settle]
  );
  // Files handed in from outside (the iPhone app's share sheet): attached as soon as the box can upload them.
  const takeHandedFiles = useEffectEvent(() => {
    const handed = takes ? takeHanded(takes) : null;
    if (handed) {
      attach(handed);
    }
  });
  const uploads = !!upload;
  useEffect(() => {
    if (!(takes && uploads)) {
      return;
    }
    takeHandedFiles();
    return onHanded(takeHandedFiles);
  }, [takes, uploads]);
  const remove = useCallback(
    (id: string) => {
      const gone = files.find((a) => a.id === id);
      gone?.stop?.abort();
      if (gone?.preview) {
        URL.revokeObjectURL(gone.preview);
      }
      setFiles((all) => all.filter((a) => a.id !== id));
      const index = files.findIndex((a) => a.id === id);
      if (index >= 0) {
        setText(removed(text, index + 1));
      }
    },
    [files, text, setText]
  );

  // A tile clicked: its picture or video in a tab of its own (the page has no viewer); with ⌥, its token at the caret.
  const tileClick = useCallback(
    (id: string, withAlt: boolean) => {
      const index = files.findIndex((f) => f.id === id);
      const tile = files[index];
      if (!tile) {
        return;
      }
      if (withAlt) {
        insert(tokenOf(index + 1, kindOf(tile.file.type)));
      } else if (tile.preview) {
        openPreview(tile.preview);
      }
    },
    [files, insert]
  );
  // The attachments the words name: one whose token was deleted is out of the strip, and stays behind on a send.
  const named = namedIn(text);
  const shown = files.flatMap((a, i) => (named.has(i + 1) ? [a] : []));
  const problem = error ?? refused ?? keepFailure(files);
  const sayProblem = useEffectEvent((said: string | null) => onProblem?.(said));
  useEffect(() => sayProblem(problem), [problem]);
  const touch = isTouch();
  const mac = isApple();

  // Opened with words in it: the caret after them (whatever autoFocus says later, the caret is the user's then).
  const caretToEnd = useEffectEvent(() => {
    const el = box.current;
    if (el && autoFocus && !touch && el.value) {
      el.setSelectionRange(el.value.length, el.value.length);
    }
  });
  useLayoutEffect(() => caretToEnd(), []);

  // The Mac's height while empty, growing with the words up to the cap, then scrolling; the button's row stays below.
  // Measured with what holds it kept at its height: the box shrinking for that moment would let the page above grow,
  // and a conversation at its end would lose its place (its scroll cut back), a line down with each key. Fit again
  // only when the words in the box differ from those it was fit to: the page draws the composer with each streamed
  // line, and measuring forces a layout of the whole page.
  const fitTo = useRef<string | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    const holder = el?.parentElement;
    if (!(el && holder) || el.value === fitTo.current) {
      return;
    }
    fitTo.current = el.value;
    const was = el.scrollTop;
    holder.style.minHeight = `${holder.offsetHeight}px`;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
    holder.style.minHeight = "";
    // Past one line (26 px and its 10 px of padding), measured again at the full width.
    const grows = el.value ? wide || el.scrollHeight > 40 : false;
    if (grows !== wide) {
      fitTo.current = null;
      setWide(grows);
    }
    // Measuring scrolls the box back up: typing at the end, the line typed stays in view at its foot.
    el.scrollTop = el.selectionEnd === el.value.length ? el.scrollHeight : was;
    setAbove(el.scrollTop > 1);
  });

  async function stop() {
    setError(null);
    try {
      await onStop?.();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }
  const stopRef = useRef(stop);
  stopRef.current = stop;
  const stoppable = !!onStop;
  useEffect(() => {
    if (!stoppable) {
      return;
    }
    const key = (e: KeyboardEvent) => {
      if (pressed(e, keys.stop.chord)) {
        e.preventDefault();
        stopRef.current();
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [stoppable]);

  // The words as `put` last left them (its images' tokens added): what `take` takes back.
  const given = useRef("");
  // Typing with nothing focused goes into the box, as on the Mac: the box takes the focus in keydown, its caret at
  // the end, and the key's own default types it (lib/typing.ts decides; build-dev/web/mac-typing.md has the Mac's rule).
  useEffect(() => {
    if (disabled) {
      return;
    }
    const key = (e: KeyboardEvent) => {
      const el = box.current;
      const active = document.activeElement;
      if (e.defaultPrevented || !el || el.readOnly) {
        return;
      }
      const goes = keyGoes(
        {
          key: e.key,
          meta: e.metaKey,
          ctrl: e.ctrlKey,
          alt: e.altKey,
          composing: e.isComposing,
        },
        {
          field:
            !!(e.target as HTMLElement).closest?.(FIELDS) ||
            !!active?.closest(FIELDS),
          control: !!active?.matches(CONTROLS),
          cover: !!document.querySelector(COVERS),
          draft: !!el.value,
          picks: document.querySelectorAll("[data-ask] ol > li").length,
        }
      );
      // Backspace with nothing to delete does nothing at all (no browser Back).
      if (
        e.key === "Backspace" &&
        goes === "nothing" &&
        !el.value &&
        !document.querySelector(COVERS) &&
        !(e.target as HTMLElement).closest?.(FIELDS)
      ) {
        e.preventDefault();
        return;
      }
      if (goes !== "composer") {
        return;
      }
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, [disabled]);

  useImperativeHandle(ref, () => ({
    quote(words) {
      setText(text ? `${text}\n\n${words}` : words);
      box.current?.focus();
    },
    put(words, images) {
      const back = images.map(({ path, preview }) => byPath(path, preview));
      // Their images before those attached here: these tokens count on from them.
      const put = givenBack(
        naming(
          words,
          images.map(({ path }) => kindOfPath(path))
        ),
        shifted(text, back.length)
      );
      given.current = put;
      setText(put);
      setFiles((all) => [...back, ...all]);
      box.current?.focus();
    },
    focus: () => box.current?.focus(),
    take(words) {
      if (text !== words && text !== given.current) {
        return;
      }
      setText("");
      setFiles([]);
    },
  }));

  const button = sendButton({
    text,
    files: shown.length,
    sending,
    queue: !!onQueue,
    off: disabled ? placeholder : offline,
  });
  const tip = disabled ? { words: button.label } : sendTipOf(!!onQueue, mac);

  const submit = useCallback(
    async (event?: FormEvent, now = false) => {
      event?.preventDefault();
      const go = onQueue && !now ? onQueue : onSend;
      // As sent: the attachments the words still name, numbered from 1; one whose token was deleted stays behind.
      const { text: words, kept } = compact(text.trim(), files.length);
      if (!(words || kept.length) || sending || disabled || offline) {
        return;
      }
      if (confirm && !(await confirm())) {
        box.current?.focus();
        return;
      }
      setSending(true);
      setError(null);
      setRefused(null);
      const sent = kept.map((i) => files[i]);
      const turn = begin();
      try {
        // The words and images stay in the box until every image is kept on the Mac, so they go together.
        const keptPaths = await Promise.all(sent.map((a) => a.kept));
        turn.emptied();
        setText("");
        setFiles([]);
        // ponytail: a sent image's preview stays in memory until the page goes; revoke it once zerod's copy shows.
        await go(
          words,
          keptPaths,
          sent.map((a) => (kindOf(a.file.type) === "Image" ? a.preview : "")),
          turn.free
        );
      } catch (e) {
        // Before what was typed and attached while it was out, never over it; failed before the box let them go (an
        // image not kept), the box is as it was.
        if (turn.givesBack()) {
          setText(
            givenBack(words, shifted(box.current?.value ?? "", sent.length))
          );
          setFiles((current) => keptWith(sent, current));
        }
        setError(e instanceof Error ? e.message : String(e));
        haptic("error");
      } finally {
        turn.done();
        box.current?.focus();
      }
    },
    [
      onQueue,
      onSend,
      text,
      files,
      sending,
      disabled,
      offline,
      confirm,
      setText,
      begin,
    ]
  );

  // Files over it: the Mac's edge and "Drop to attach", gone as the drag leaves.
  const { dropping, handlers: dropHandlers } = useFileDrop(!!upload, attach);
  const blur = useCallback(() => setWord(null), [setWord]);
  const typed = useCallback(
    (e: ChangeEvent<HTMLTextAreaElement>) => {
      setText(e.target.value);
      look(e.target);
    },
    [setText, look]
  );
  // The lists are read ahead, so they draw whole as "/" or "@" is typed.
  const focus = useCallback(() => {
    if (!zero.state.loops) {
      zero.loopsList().catch(() => undefined);
    }
    sources.ahead(session, suggestsFiles());
  }, [session]);
  const keyDown = useCallback(
    (e: KeyEvent<HTMLTextAreaElement>) => {
      // The list's keys, as the Mac's: arrows move, Tab or Return takes, Esc closes it and keeps the words.
      if (suggesting && !e.nativeEvent.isComposing && suggestionKey(e)) {
        return;
      }
      const now = pressed(e, keys.sendNow.chord);
      if (
        (now || pressed(e, keys.send.chord)) &&
        !e.nativeEvent.isComposing &&
        !touch
      ) {
        e.preventDefault();
        submit(undefined, now);
      }
    },
    [suggesting, suggestionKey, touch, submit]
  );
  const paste = useCallback(
    (e: ClipboardEvent<HTMLTextAreaElement>) => {
      if (attach(pastedFiles(e.clipboardData))) {
        e.preventDefault();
      }
    },
    [attach]
  );
  const scrolled = useCallback(
    (e: UIEvent<HTMLTextAreaElement>) =>
      setAbove(e.currentTarget.scrollTop > 1),
    []
  );
  const selected = useCallback(
    (e: SyntheticEvent<HTMLTextAreaElement>) => look(e.currentTarget),
    [look]
  );
  const picksScrolled = useCallback(
    (e: UIEvent<HTMLDivElement>) => setCut(cutOf(e.currentTarget)),
    []
  );
  const picked = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => {
      attach(e.target.files ?? []);
      e.target.value = "";
    },
    [attach]
  );

  return (
    // The box: one pill (Paper Composer: +, the words, the tools), two rows once the words outgrow one line, or on a
    // phone; then the place chips under it (a task's folder and branch, New task's picks), quiet.
    <div className="relative">
      {/* Files dropped anywhere on the card attach (useFileDrop). */}
      <form
        className="bg-composer/95 shadow-composer relative isolate grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-1 rounded-[26px] p-2 backdrop-blur-md [grid-template-areas:'files_files_files'_'add_text_tools'_'lines_lines_lines'] data-wide:[grid-template-areas:'files_files_files'_'text_text_text'_'lines_lines_lines'_'add_._tools'] max-md:[grid-template-areas:'files_files_files'_'text_text_text'_'lines_lines_lines'_'add_._tools'] dark:shadow-[inset_0_0_1px_rgb(255_255_255/0.2)]"
        data-wide={wide || shown.length > 0 || undefined}
        {...dropHandlers}
        onSubmit={submit}
        ref={card}
      >
        {/* The card's empty area, under all it holds: a click there focuses the words, as the Mac's. Its buttons, fields and tiles sit above it and keep their own clicks. */}
        <label
          aria-hidden
          className="absolute inset-0 -z-10 rounded-[26px]"
          htmlFor={fieldId}
        >
          <span className="sr-only">{label}</span>
        </label>
        <div className="[grid-area:files] empty:hidden">
          <Attachments
            click={tileClick}
            remove={remove}
            retry={retry}
            shown={shown}
          />
        </div>
        <textarea
          aria-activedescendant={activeOption}
          aria-autocomplete="list"
          aria-controls={suggesting ? listId : undefined}
          aria-expanded={suggesting}
          aria-label={label}
          autoFocus={autoFocus && !touch}
          // One line at least, eight at most, then it scrolls inside, faded at the top (14 px, as the Mac's) with more above; never at its foot, where the line typed is.
          className={`placeholder:text-faint disabled:text-faint max-h-[8lh] min-h-[1lh] resize-none bg-transparent px-1 py-[5px] text-base leading-[26px] outline-none [grid-area:text] focus-visible:outline-none in-data-wide:px-2 in-data-wide:pt-1.5 max-md:px-2 max-md:pt-1.5 ${fadeAbove(above)}`}
          disabled={disabled}
          id={fieldId}
          onBlur={blur}
          onChange={typed}
          onFocus={focus}
          onKeyDown={keyDown}
          onPaste={paste}
          onScroll={scrolled}
          onSelect={selected}
          placeholder={offline ?? placeholder}
          readOnly={sending && files.length > 0}
          ref={box}
          role="combobox"
          rows={1}
          value={text}
        />
        <div className="px-2 [grid-area:lines] empty:hidden">
          <Lines
            offline={text ? offline : undefined}
            problem={onProblem ? null : problem}
          />
        </div>
        <Popover onOpenChange={setAdding} open={adding}>
          <PopoverTrigger
            aria-label="Add"
            className="hover:bg-hover data-popup-open:bg-hover relative flex size-9 shrink-0 items-center justify-center self-end rounded-full transition-colors duration-150 [grid-area:add] before:absolute before:-inset-1"
            disabled={disabled}
            title="Add files, folders or a scratchpad"
          >
            <Icon className="size-5" name="plus" />
          </PopoverTrigger>
          <PopoverContent
            anchor={card}
            className={`${tray} w-(--anchor-width) p-2 ring-0 backdrop-blur-none`}
            side="top"
          >
            <Suspense>
              <AddMenu
                images={
                  upload
                    ? () => {
                        setAdding(false);
                        return picker.current?.click();
                      }
                    : undefined
                }
                insert={insert}
                session={session}
              />
            </Suspense>
          </PopoverContent>
        </Popover>
        {upload ? (
          <input
            accept={FILES ? undefined : "image/*,video/*"}
            hidden
            multiple
            onChange={picked}
            ref={picker}
            type="file"
          />
        ) : null}
        <div className="flex min-w-0 items-center justify-end gap-1 self-end [grid-area:tools]">
          {/* The model, then the run mode (Paper's Model and Mode, 36 tall, 16 px). On a phone they scroll sideways should they not fit, faded where cut. */}
          <div
            className={`flex min-w-0 items-center gap-1 *:h-9 *:shrink-0 *:px-2.5 *:text-base max-md:[scrollbar-width:none] max-md:overflow-x-auto max-md:*:px-2 ${fades[cut]}`}
            data-picks
            onScroll={picksScrolled}
            ref={picks}
          >
            {end}
            {children}
          </div>
          <SendOrStop
            button={button}
            mac={mac}
            off={disabled}
            stop={onStop ? stop : undefined}
            stopTip={stopTip}
            tip={tip}
            wordsOnTouch={touch && !!(text.trim() || shown.length)}
          />
        </div>
        {suggesting ? (
          <Suggestions
            hover={setSelected}
            id={listId}
            items={offered}
            loading={loadingLoops}
            pick={pick}
            selected={at}
          />
        ) : null}
        {dropping ? <DropCover round="rounded-[26px]" /> : null}
      </form>
      {band ? (
        <div className="mt-1.5 flex h-9 items-center gap-1 px-1 md:h-8">
          {band}
        </div>
      ) : null}
    </div>
  );
}

// Under the words: a refusal (where the page doesn't say it), and why sending is off with words in the box.
function Lines({
  problem,
  offline,
}: {
  problem: string | null;
  offline?: string;
}) {
  return (
    <>
      {problem ? (
        <p className="text-red -mt-2 text-sm" role="alert">
          {problem}
        </p>
      ) : null}
      {offline ? (
        <p className="text-faint -mt-2 text-sm" role="status">
          {offline}
        </p>
      ) : null}
    </>
  );
}

// What "/" and "@" offer from zerod, per task (lib/suggest.ts), and the composers drawing them.
let sourcesSeen = 0;
const sourcesWatchers = new Set<() => void>();
const sources = sourcesReader(
  {
    commands: (session) => zero.call("commands", { session }),
    files: (session) => zero.call("files", { session }),
  },
  () => {
    sourcesSeen += 1;
    for (const watcher of sourcesWatchers) {
      watcher();
    }
  }
);
const watchSources = (watcher: () => void) => {
  sourcesWatchers.add(watcher);
  return () => sourcesWatchers.delete(watcher);
};
const seenSources = () => sourcesSeen;

// The word at the caret and what it offers: the row picked, and the list's id for the box's aria.
function useSuggest(session: string | undefined) {
  const [word, setWord] = useState<Word | null>(null);
  const [selected, setSelected] = useState(0);
  const loops = useZero((s) => s.loops);
  useSyncExternalStore(watchSources, seenSources, seenSources);
  const held = sources.get(session);
  // Hovering a row draws again: the 20,000 paths are matched only when the word or a list changed.
  const offered = useMemo(
    () =>
      word
        ? suggestions(
            word,
            loops ?? [],
            held?.commands ?? COMMANDS,
            suggestsFiles() ? held?.files : null
          )
        : [],
    [word, loops, held]
  );
  const loadingLoops = word?.symbol === "@" && !loops;
  const suggesting = !!word && (offered.length > 0 || loadingLoops);
  const at = Math.max(0, Math.min(selected, offered.length - 1));
  const listId = useId();
  const activeOption =
    suggesting && offered.length ? `${listId}-${at}` : undefined;
  const start = word?.start;
  const look = useCallback(
    (el: HTMLTextAreaElement) => {
      const next = wordAt(el.value, el.selectionStart, el.selectionEnd);
      setWord(next);
      // Another word starts at the first row; the same word keeps its pick.
      if (next?.start !== start) {
        setSelected(0);
      }
    },
    [start]
  );
  return {
    word,
    setWord,
    setSelected,
    offered,
    loadingLoops,
    suggesting,
    at,
    listId,
    activeOption,
    look,
  };
}

// The round button at the row's end: Stop while the agent works, else Send (Queue on touch, with words in the box).
function SendOrStop({
  stop,
  stopTip,
  mac,
  button,
  tip,
  off,
  wordsOnTouch,
}: {
  stop?: () => void;
  stopTip?: string;
  mac: boolean;
  button: { disabled: boolean; label: string };
  tip: { words: string; key?: string };
  off?: boolean;
  wordsOnTouch: boolean;
}) {
  if (stop && !wordsOnTouch) {
    return (
      <Tooltip>
        <TooltipTrigger
          aria-label="Stop"
          className="bg-primary text-on-primary relative flex size-9 shrink-0 items-center justify-center rounded-full transition-[filter] duration-150 ease-out before:absolute before:-inset-1 active:brightness-90"
          onClick={stop}
          type="button"
        >
          <Icon className="size-3.5" fill="glyph" name="media-stop" />
        </TooltipTrigger>
        <TooltipContent shortcut={mac ? "⌘." : "Ctrl+."}>
          {stopTip ?? "Stop"}
        </TooltipContent>
      </Tooltip>
    );
  }
  return (
    <Tooltip>
      <TooltipTrigger
        aria-label={button.label}
        className="bg-primary text-on-primary disabled:bg-chip disabled:text-on-primary relative flex size-9 shrink-0 items-center justify-center rounded-full transition-[filter] duration-150 ease-out before:absolute before:-inset-1 active:brightness-90"
        // The button's own disabled: the trigger's prop would only keep the tip shut.
        render={
          <button
            disabled={button.disabled}
            title={off ? button.label : undefined}
            type="submit"
          />
        }
      >
        <Icon className="size-5" name="arrow-up" />
      </TooltipTrigger>
      <TooltipContent shortcut={tip.key}>{tip.words}</TooltipContent>
    </Tooltip>
  );
}

const isTouch = () => coarsePointer();
const isApple = () =>
  typeof navigator !== "undefined" && MAC_IPHONE_IPAD.test(navigator.userAgent);
const sendTipOf = (queue: boolean, mac: boolean) =>
  queue
    ? {
        words: `Queue it for after this turn; ${mac ? "⌘↩" : "Ctrl+Enter"} sends it now`,
      }
    : { words: "Send", key: mac ? "↩" : "Enter" };
// Tab, or Return without Shift or Option, takes the suggestion picked.
const takesSuggestion = (e: KeyEvent<HTMLTextAreaElement>) =>
  (e.key === "Tab" && !e.shiftKey) ||
  (e.key === "Enter" && !e.shiftKey && !e.altKey);
// Which ends of the picks row hide a pick: those fade.
type Cut = "none" | "start" | "end" | "both";
function cutAt(start: boolean, end: boolean): Cut {
  if (start) {
    return end ? "both" : "start";
  }
  return end ? "end" : "none";
}
function cutOf(row: HTMLElement): Cut {
  const start = row.scrollLeft > 1;
  const end = row.scrollLeft + row.clientWidth < row.scrollWidth - 1;
  return cutAt(start, end);
}
// The words' box with more above what it shows: faded at its top, 14 px, as the Mac's.
const fadeAbove = (on: boolean) =>
  on ? "[mask-image:linear-gradient(to_bottom,transparent,black_14px)]" : "";
const fades: Record<Cut, string> = {
  none: "",
  start: "max-md:[mask-image:linear-gradient(to_right,transparent,black_24px)]",
  end: "max-md:[mask-image:linear-gradient(to_left,transparent,black_24px)]",
  both: "max-md:[mask-image:linear-gradient(to_right,transparent,black_24px,black_calc(100%-24px),transparent)]",
};

// A send's hold on the box: zerod has the message (its item shows) before the call answers, while it starts the agent,
// so the box is free for the next one then (`free`), and a refusal after that leaves the words out of the box (its lost
// line says it). An earlier send answering late leaves a newer one's state alone.
function useSendTurns(setSending: (on: boolean) => void) {
  const sends = useRef(0);
  return useCallback(() => {
    sends.current += 1;
    const mine = sends.current;
    let recorded = false;
    let emptied = false;
    const release = () => sends.current === mine && setSending(false);
    return {
      free: () => {
        recorded = true;
        release();
      },
      done: release,
      emptied: () => {
        emptied = true;
      },
      // Refused: the words back in the box only if they had left it and zerod never recorded them.
      givesBack: () => emptied && !recorded,
    };
  }, [setSending]);
}
