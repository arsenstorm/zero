import {
  type ChangeEvent,
  type ClipboardEvent,
  type DragEvent,
  type FormEvent,
  type KeyboardEvent as KeyEvent,
  lazy,
  type MouseEvent,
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
import { keys, pressed } from "../lib/keys";
import { afterRefusal, givenBack, keptWith, sendButton } from "../lib/message";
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
  LARGEST,
  namedIn,
  nameOf,
  naming,
  removed,
  shifted,
  takes,
  tokenOf,
  typeOf,
} from "../lib/tokens";
import { CONTROLS, COVERS, FIELDS, keyGoes } from "../lib/typing";
import { MESSAGE_SIDE, useZero, zero } from "../lib/zero";
import { FileTile, PlayMark } from "./file-tile";
import { Suggestions } from "./suggestions";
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
  tight,
  onProblem,
  band,
  end,
}: {
  placeholder: string;
  // With the paths of its images and their previews in this browser, where `upload` is given.
  onSend: (text: string, images: string[], previews: string[]) => unknown;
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
  upload?: (file: File) => Promise<string>;
  // A task's box: its folder's files and folders can go in by path (the + menu).
  session?: string;
  // Off in place, its placeholder saying why (no line of its own: nothing moves).
  disabled?: boolean;
  // Sending off, typing on (the link lost): why, as the placeholder, or as a line under the words once there are some.
  offline?: string;
  // A task page's row: its chips as tall as the + and Send (the Mac's 28 pt); New task's are roomier.
  tight?: boolean;
  // Where a refusal is said instead of a line under the words (the task page draws it out of the flow).
  onProblem?: (problem: string | null) => void;
  // The tray's band over the box: where it works (a task's folder and branch, New task's picks), as quiet chips.
  band?: ReactNode;
  // The row's right end, before Send: the model's chip.
  end?: ReactNode;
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
      zero.image(a.path, MESSAGE_SIDE).then(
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
  // More words above or below what the box shows.
  const [edges, setEdges] = useState<Cut>("none");
  // Files dragged over the card (enters less leaves, as children fire both).
  const [dropping, setDropping] = useState(0);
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

  // Whether any files were taken; one too large or not a kind taken is left, and said so.
  const attach = useCallback(
    (list: Iterable<File>) => {
      const all = [...list];
      if (!upload) {
        return false;
      }
      const large = all.find((file) => file.size > LARGEST);
      if (all.length) {
        const tooBig = large ? tooLarge(large.name) : null;
        setRefused(all.some((file) => !takes(file.type)) ? ONLY : tooBig);
      }
      const taken = all.filter(
        (file) => file.size <= LARGEST && takes(file.type)
      );
      if (!taken.length) {
        return false;
      }
      const added = taken.map((file) => {
        const id = crypto.randomUUID();
        const kept = upload(file);
        const settle = (change: Partial<Attached>) =>
          setFiles((current) =>
            current.map((a) => (a.id === id ? { ...a, ...change } : a))
          );
        kept.then(
          (path) => settle({ path }),
          (e) => settle({ error: e instanceof Error ? e.message : String(e) })
        );
        return {
          id,
          file,
          preview:
            kindOf(file.type) === "File" ? "" : URL.createObjectURL(file),
          kept,
        };
      });
      setFiles((current) => [...current, ...added]);
      // Each leaves its token in the words at the caret: the sentence there is about it.
      insert(
        added
          .map((a, i) => tokenOf(files.length + i + 1, kindOf(a.file.type)))
          .join(" ")
      );
      return true;
    },
    [upload, files, insert]
  );
  const remove = useCallback(
    (id: string) => {
      const gone = files.find((a) => a.id === id);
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
    holder.style.minHeight = `${holder.offsetHeight}px`;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
    holder.style.minHeight = "";
    setEdges(edgesOf(el));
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
  const tip = disabled ? button.label : sendTipOf(!!onQueue, mac);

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
      let emptied = false;
      try {
        // The words and images stay in the box until every image is kept on the Mac, so they go together.
        const keptPaths = await Promise.all(sent.map((a) => a.kept));
        emptied = true;
        setText("");
        setFiles([]);
        // ponytail: a sent image's preview stays in memory until the page goes; revoke it once zerod's copy shows.
        await go(
          words,
          keptPaths,
          sent.map((a) => (kindOf(a.file.type) === "Image" ? a.preview : ""))
        );
      } catch (e) {
        // Before what was typed and attached while it was out, never over it; failed before the box let them go (an
        // image not kept), the box is as it was.
        if (emptied) {
          setText(
            afterRefusal(
              words,
              shifted(box.current?.value ?? "", sent.length),
              emptied
            )
          );
          setFiles((current) => keptWith(sent, current));
        }
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setSending(false);
        box.current?.focus();
      }
    },
    [onQueue, onSend, text, files, sending, disabled, offline, confirm, setText]
  );

  // Files over it: the Mac's edge and "Drop to attach", gone as the drag leaves.
  const dragEnter = useCallback(
    (e: DragEvent) =>
      upload &&
      e.dataTransfer.types.includes("Files") &&
      setDropping((n) => n + 1),
    [upload]
  );
  const dragLeave = useCallback(
    () => setDropping((n) => Math.max(0, n - 1)),
    []
  );
  const dragOver = useCallback(
    (e: DragEvent) =>
      upload && e.dataTransfer.types.includes("Files") && e.preventDefault(),
    [upload]
  );
  const drop = useCallback(
    (e: DragEvent) => {
      setDropping(0);
      if (!(upload && e.dataTransfer.types.includes("Files"))) {
        return;
      }
      e.preventDefault();
      attach(e.dataTransfer.files);
    },
    [upload, attach]
  );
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
      // As the Mac: files copied are attached (their names come as words too), but an image beside other
      // words, as a spreadsheet's cells copy, pastes the words.
      const pasted = [...e.clipboardData.files];
      const words = e.clipboardData.getData("text/plain");
      if (words && !pasted.every((file) => words.includes(file.name))) {
        return;
      }
      if (attach(pasted)) {
        e.preventDefault();
      }
    },
    [attach]
  );
  const scrolled = useCallback(
    (e: UIEvent<HTMLTextAreaElement>) => setEdges(edgesOf(e.currentTarget)),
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
    // The tray: the well behind the box, its band of context on top, its corners concentric with the box's (26 + 4).
    <div className="bg-tray relative rounded-[30px] px-1 pb-1 group-data-[docked]/foot:rounded-t-none">
      <div className="flex h-9 items-center gap-0.5 px-2 md:h-8">{band}</div>
      {/* biome-ignore lint/a11y/noNoninteractiveElementInteractions: files dropped anywhere on the card attach; a drop target is no control (allowed by the user, 2026-12-04) */}
      <form
        className="bg-composer shadow-card relative isolate flex flex-col gap-3 rounded-[26px] p-3.5"
        onDragEnter={dragEnter}
        onDragLeave={dragLeave}
        onDragOver={dragOver}
        onDrop={drop}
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
        <Attachments click={tileClick} remove={remove} shown={shown} />
        <textarea
          aria-activedescendant={activeOption}
          aria-autocomplete="list"
          aria-controls={suggesting ? listId : undefined}
          aria-expanded={suggesting}
          aria-label={label}
          autoFocus={autoFocus && !touch}
          // The Mac's field: two lines at least, eight at most, then it scrolls inside, faded at an edge with more beyond.
          className={`placeholder:text-faint disabled:text-faint max-h-[8lh] min-h-[2lh] resize-none bg-transparent text-base leading-normal outline-none focus-visible:outline-none md:text-[14.5px] pointer-coarse:text-base ${edgeFades[edges]}`}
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
        <Lines
          offline={text ? offline : undefined}
          problem={onProblem ? null : problem}
        />
        <div className="flex items-center gap-1.5">
          {/* On a phone the picks fit (New task folds its least changed into ⋯); should they not, they scroll sideways, faded where cut. */}
          <div
            className={`flex min-w-0 flex-1 items-center gap-1.5 max-md:[scrollbar-width:none] max-md:gap-1 max-md:overflow-x-auto max-md:*:shrink-0 data-tight:md:*:h-7 data-tight:md:*:px-2 data-tight:md:*:text-[13px] data-tight:md:[&>button:not([aria-label=Add])>:last-child]:size-2.5 ${fades[cut]}`}
            data-picks
            data-tight={tight || undefined}
            onScroll={picksScrolled}
            ref={picks}
          >
            <Popover onOpenChange={setAdding} open={adding}>
              <PopoverTrigger
                aria-label="Add"
                className="hover:bg-hover data-popup-open:bg-hover relative flex size-9 shrink-0 items-center justify-center rounded-full px-0! transition-colors duration-150 before:absolute before:-inset-1 max-md:order-first md:size-7 md:before:-inset-2"
                disabled={disabled}
                title="Add files, folders or a scratchpad"
              >
                <Icon className="size-[18px] md:size-[15px]" name="plus" />
              </PopoverTrigger>
              <PopoverContent
                anchor={card}
                className="w-(--anchor-width) p-1.5"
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
            {children}
          </div>
          <div
            className="flex min-w-0 shrink items-center empty:hidden data-tight:md:*:h-7 data-tight:md:*:px-2 data-tight:md:*:text-[13px] data-tight:md:[&>button>:last-child]:size-2.5"
            data-tight={tight || undefined}
          >
            {end}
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
        {dropping > 0 && (
          <span className="bg-composer/90 text-blue ring-blue dark:text-ink dark:ring-ink pointer-events-none absolute inset-0 flex items-center justify-center rounded-[26px] text-[13px] font-medium ring-[1.5px] ring-inset">
            Drop to attach
          </span>
        )}
      </form>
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

// The attachments the words name, each with its upload's spinner or failure, and its Remove.
function Attachments({
  shown,
  remove,
  click,
}: {
  shown: Attached[];
  remove: (id: string) => void;
  click: (id: string, withAlt: boolean) => void;
}) {
  if (shown.length === 0) {
    return null;
  }
  return (
    <ul aria-label="Attached" className="flex gap-2 overflow-x-auto">
      {shown.map((a) => (
        <AttachedItem attached={a} click={click} key={a.id} remove={remove} />
      ))}
    </ul>
  );
}

function AttachedItem({
  attached: a,
  remove,
  click,
}: {
  attached: Attached;
  remove: (id: string) => void;
  click: (id: string, withAlt: boolean) => void;
}) {
  const { id } = a;
  const drop = useCallback(() => remove(id), [remove, id]);
  const opened = useCallback(
    (e: MouseEvent<HTMLButtonElement>) => click(id, e.altKey),
    [click, id]
  );
  return (
    <li
      className={`group/tile relative h-[72px] shrink-0 ${kindOf(a.file.type) === "File" ? "w-[184px]" : "w-[72px]"}`}
      key={a.id}
      title={a.error ?? a.file.name}
    >
      <button
        aria-label={`Open ${a.file.name}`}
        className="block size-full rounded-[10px] text-left"
        onClick={opened}
        type="button"
      >
        <AttachedTile attached={a} />
      </button>
      {!(a.path || a.error) && (
        <span className="absolute inset-0 flex items-center justify-center rounded-[10px] bg-black/30">
          <Icon
            className="size-4 animate-spin text-white"
            label="Uploading"
            name="loader"
          />
        </span>
      )}
      {a.error ? (
        <span className="ring-red absolute inset-0 rounded-[10px] ring-2 ring-inset" />
      ) : null}
      <button
        aria-label={`Remove ${a.file.name}`}
        className="bg-knob text-on-knob absolute top-1 right-1 flex size-[18px] items-center justify-center rounded-full opacity-0 transition-opacity duration-150 group-hover/tile:opacity-100 before:absolute before:-inset-[13px] focus-visible:opacity-100 pointer-coarse:opacity-100"
        onClick={drop}
        type="button"
      >
        <Icon className="size-2.5" name="xmark" />
      </button>
    </li>
  );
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
  tip: string;
  off?: boolean;
  wordsOnTouch: boolean;
}) {
  if (stop && !wordsOnTouch) {
    return (
      <Tooltip>
        <TooltipTrigger
          aria-label="Stop"
          className="bg-knob text-on-knob relative flex size-9 shrink-0 items-center justify-center rounded-full transition-[scale] duration-150 ease-out before:absolute before:-inset-1 active:scale-[0.96] md:size-7 md:before:-inset-2"
          onClick={stop}
          type="button"
        >
          <Icon className="size-3" fill="glyph" name="media-stop" />
        </TooltipTrigger>
        <TooltipContent>{`${stopTip ?? "Stop"} ${mac ? "⌘." : "Ctrl+."}`}</TooltipContent>
      </Tooltip>
    );
  }
  return (
    <Tooltip>
      <TooltipTrigger
        aria-label={button.label}
        className="bg-knob text-on-knob disabled:bg-send-idle relative flex size-9 shrink-0 items-center justify-center rounded-full transition-[scale] duration-150 ease-out before:absolute before:-inset-1 active:scale-[0.96] disabled:text-white md:size-7 md:before:-inset-2"
        // The button's own disabled: the trigger's prop would only keep the tip shut.
        render={
          <button
            disabled={button.disabled}
            title={off ? button.label : undefined}
            type="submit"
          />
        }
      >
        {/* The Mac's solid paper plane, nudged off centre as there: its point is up and right. */}
        <Icon
          className="size-4 translate-x-[-0.5px] translate-y-[0.5px] md:size-[13px]"
          fill="glyph"
          name="paper-plane"
        />
      </TooltipTrigger>
      <TooltipContent>{tip}</TooltipContent>
    </Tooltip>
  );
}

const isTouch = () =>
  typeof window !== "undefined" && matchMedia("(pointer: coarse)").matches;
const isApple = () =>
  typeof navigator !== "undefined" && MAC_IPHONE_IPAD.test(navigator.userAgent);
const sendTipOf = (queue: boolean, mac: boolean) =>
  queue
    ? `Queue it for after this turn; ${mac ? "⌘↩" : "Ctrl+Enter"} sends it now`
    : `Send ${mac ? "↩" : "Enter"}`;
// Tab, or Return without Shift or Option, takes the suggestion picked.
const takesSuggestion = (e: KeyEvent<HTMLTextAreaElement>) =>
  (e.key === "Tab" && !e.shiftKey) ||
  (e.key === "Enter" && !e.shiftKey && !e.altKey);
// The first attachment that couldn't be kept on the Mac, said.
const keepFailure = (files: Attached[]) => {
  const failed = files.find((a) => a.error);
  return failed
    ? `Zero couldn't keep ${failed.file.name}: ${failed.error}`
    : null;
};

// A video's tile, as the Mac's VideoBadge: a play mark over it, and its length once its metadata is read.
function VideoTile({ src }: { src: string }) {
  const [seconds, setSeconds] = useState<number | null>(null);
  const loaded = useCallback(
    (e: SyntheticEvent<HTMLVideoElement>) =>
      Number.isFinite(e.currentTarget.duration) &&
      setSeconds(e.currentTarget.duration),
    []
  );
  return (
    <>
      <video
        className="border-stroke size-full rounded-[10px] border object-cover"
        muted
        onLoadedMetadata={loaded}
        playsInline
        preload="metadata"
        src={src}
      />
      <PlayMark />
      {seconds !== null && (
        <span className="pointer-events-none absolute right-[5px] bottom-[5px] rounded-full bg-black/55 px-[5px] py-px text-[10px] font-semibold text-white tabular-nums">
          {Math.floor(seconds / 60)}:
          {String(Math.floor(seconds % 60)).padStart(2, "0")}
        </span>
      )}
    </>
  );
}

// In a tab of its own: a data URL can't be opened there (Chrome refuses it), so it goes as a blob.
function openPreview(preview: string) {
  if (!preview.startsWith("data:")) {
    open(preview, "_blank", "noopener");
    return;
  }
  fetch(preview)
    .then((r) => r.blob())
    .then((blob) => open(URL.createObjectURL(blob), "_blank", "noopener"))
    .catch(() => undefined);
}

const ONLY = "Only images and videos";
const tooLarge = (name: string) =>
  `${name} is over 1 GB: it goes to the Mac in parts, and that would take 15 minutes or more.`;

// A file taken for the message: an image's or video's preview at once, its path once kept on the Mac.
interface Attached {
  error?: string;
  file: File;
  id: string;
  kept: Promise<string>;
  path?: string;
  preview: string;
}
const kindOfPath = (path: string) => kindOf(typeOf(nameOf(path)));
// One already kept on the machine, known by its path: given back to the box, or a draft's.
const byPath = (path: string, preview?: string): Attached => {
  const name = nameOf(path);
  return {
    id: crypto.randomUUID(),
    file: new File([], name, { type: typeOf(name) }),
    preview: preview ?? "",
    kept: Promise.resolve(path),
    path,
  };
};

// An attachment's tile: a file's name and size, a video, else its picture.
function AttachedTile({ attached: a }: { attached: Attached }) {
  const kind = kindOf(a.file.type);
  if (kind === "File") {
    // A draft's, by its path: no size to say.
    return <FileTile name={a.file.name} size={a.file.size || undefined} />;
  }
  if (kind === "Video") {
    return <VideoTile src={a.preview} />;
  }
  // Not come yet (a draft's, by its path): its place kept, no broken image.
  return a.preview ? (
    <img
      alt={a.file.name}
      className="border-stroke size-full rounded-[10px] border object-cover"
      height={72}
      src={a.preview}
      width={72}
    />
  ) : (
    <span
      aria-label={a.file.name}
      className="border-stroke bg-selected block size-full rounded-[10px] border"
      role="img"
    />
  );
}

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
// The same for the words' box, top and bottom: 14 px, as the Mac's.
const edgesOf = (el: HTMLElement): Cut => {
  const start = el.scrollTop > 1;
  const end = el.scrollTop + el.clientHeight < el.scrollHeight - 1;
  return cutAt(start, end);
};
const edgeFades: Record<Cut, string> = {
  none: "",
  start: "[mask-image:linear-gradient(to_bottom,transparent,black_14px)]",
  end: "[mask-image:linear-gradient(to_top,transparent,black_14px)]",
  both: "[mask-image:linear-gradient(to_bottom,transparent,black_14px,black_calc(100%-14px),transparent)]",
};
const fades: Record<Cut, string> = {
  none: "",
  start: "max-md:[mask-image:linear-gradient(to_right,transparent,black_24px)]",
  end: "max-md:[mask-image:linear-gradient(to_left,transparent,black_24px)]",
  both: "max-md:[mask-image:linear-gradient(to_right,transparent,black_24px,black_calc(100%-24px),transparent)]",
};
