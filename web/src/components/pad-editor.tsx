// A pad's text, written in as it reads: no Markdown shown, though "# ", "- " and "**…**" typed still make what they
// mean. A file of its own, loaded by the pad's page alone: the editor is most of that page's weight.

import { useNavigate } from "@tanstack/react-router";
import { Extension, InputRule } from "@tiptap/core";
import { TaskItem } from "@tiptap/extension-list";
import type { Node as DocNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import {
  type Editor,
  EditorContent,
  NodeViewContent,
  type NodeViewProps,
  NodeViewWrapper,
  ReactNodeViewRenderer,
  useEditor,
} from "@tiptap/react";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
} from "react";
import { linkOf, openTab } from "../lib/links";
import { appFor } from "../lib/open-with";
import { docOf, PadImage, padNodes, textOf } from "../lib/pad-doc";
import { address, mention, slugOf } from "../lib/pads";
import { useZero, zero } from "../lib/zero";
import { Picture, TickBox } from "./prose";

const TASK_BOX = /^\[(?<mark> |x)?\]\s$/u;

// A task's box beside its words, both on the first line's baseline: the box sits as it does in the read text.
function TaskView({ node, updateAttributes }: NodeViewProps) {
  const checked = !!node.attrs.checked;
  const tick = useCallback(
    () => updateAttributes({ checked: !checked }),
    [updateAttributes, checked]
  );
  return (
    <NodeViewWrapper
      className={`flex items-baseline ${checked ? "text-faint" : ""}`}
    >
      {/* The space after the box is the one the read text has there ("[ ] words"), kept as wide (in the style: the
          editor's own sheet folds the spaces of what isn't written in). */}
      <span
        className="text-ink shrink-0 select-none"
        contentEditable={false}
        style={{ whiteSpace: "pre" }}
      >
        <TickBox checked={checked} tick={tick} />{" "}
      </span>
      <NodeViewContent className="min-w-0 flex-1" />
    </NodeViewWrapper>
  );
}
function PictureView({ node }: NodeViewProps) {
  return (
    <NodeViewWrapper as="span">
      <Picture alt={node.attrs.alt} key={node.attrs.src} src={node.attrs.src} />
    </NodeViewWrapper>
  );
}

// What it's drawn with beside the text: the folded title, and the loops' names (none until read).
interface Beside {
  folded: string;
  loops?: { name: string }[];
}
const besideKey = new PluginKey<Beside>("padBeside");

// A text's bare pad addresses as links, and its loops' @names as tokens, `pos` where the text starts.
function inline(text: string, pos: number, loops?: { name: string }[]) {
  const found: Decoration[] = [];
  for (const m of text.matchAll(new RegExp(address, "gu"))) {
    found.push(
      Decoration.inline(pos + m.index, pos + m.index + m[0].length, {
        nodeName: "a",
        href: m[0],
      })
    );
  }
  for (const m of text.matchAll(new RegExp(mention, "gu"))) {
    if (loops?.some((l) => l.name === m[0].slice(1))) {
      found.push(
        Decoration.inline(pos + m.index, pos + m.index + m[0].length, {
          class: "font-medium text-token",
        })
      );
    }
  }
  return found;
}

// What the text shows that isn't written in it: a heading's anchor (as pads.rs numbers them, after the folded title's),
// a code block's language, a bare pad address as a link, a loop's @name as a token, and the empty pad's prompt.
// ponytail: found again over the whole text at every key; kept per block if a long pad types slowly.
function shown(doc: DocNode, { folded, loops }: Beside) {
  const found: Decoration[] = [];
  const slugs = folded ? [slugOf(folded)] : [];
  doc.descendants((node, pos, parent) => {
    const end = pos + node.nodeSize;
    if (node.type.name === "heading" && parent === doc) {
      const base = slugOf(node.textContent.trim());
      const repeats = slugs.filter((s) => s === base).length;
      slugs.push(base);
      found.push(
        Decoration.node(pos, end, { id: repeats ? `${base}-${repeats}` : base })
      );
    }
    if (node.type.name === "codeBlock") {
      if (node.attrs.language) {
        found.push(
          Decoration.node(pos, end, { "data-language": node.attrs.language })
        );
      }
      return false;
    }
    if (
      !(node.isText && node.text) ||
      node.marks.some((m) => m.type.name === "link" || m.type.name === "code")
    ) {
      return;
    }
    found.push(...inline(node.text, pos, loops));
  });
  const only = doc.childCount === 1 ? doc.firstChild : null;
  if (only?.isTextblock && !only.content.size) {
    found.push(
      Decoration.node(0, only.nodeSize, {
        class: "pad-empty",
        "data-placeholder": "Write here…",
      })
    );
  }
  return DecorationSet.create(doc, found);
}

export interface PadEditorProps {
  change: (text: string) => void;
  fail: (said: string) => void;
  focused: (on: boolean) => void;
  /** The title folded away, if one is: its anchor is taken. */
  folded: string;
  /** A new pad: the caret is in it at once. */
  fresh: boolean;
  /** ⌘K: the page asks for the link's address. */
  link: () => void;
  /** The editor once it is there, and null as it goes. */
  ready: (editor: Editor | null) => void;
  /** The pad's Markdown, without its folded title line. */
  text: string;
}

export default function PadEditor(props: PadEditorProps) {
  const { text } = props;
  const navigate = useNavigate();
  // The callbacks as they are now: the editor is made once.
  const on = useRef(props);
  on.current = props;
  const go = useRef(navigate);
  go.current = navigate;
  // The text the document was read from, and that document: what's written is told apart from it (textOf).
  const base = useRef<{ text: string; doc: DocNode | null }>({
    text,
    doc: null,
  });
  // The text last given to the page: the same text coming back is this editor's own, anything else is read in.
  const sent = useRef(text);
  const made = useRef<Editor | null>(null);
  const extensions = useMemo(
    () => [
      ...padNodes(
        TaskItem.extend({
          addNodeView: () => ReactNodeViewRenderer(TaskView, { as: "li" }),
        }),
        PadImage.extend({
          addNodeView: () => ReactNodeViewRenderer(PictureView),
        })
      ),
      Extension.create({
        name: "padShown",
        // The Mac's key for it (Settings › Shortcuts), beside the editor's own.
        addKeyboardShortcuts() {
          return { "Mod-Shift-x": () => this.editor.commands.toggleStrike() };
        },
        // "- [ ] " as Markdown has it: the bullet "- " made becomes a box on "[ ] " or "[x] " at its start. The list's
        // own rule takes those only on a plain line, and inside a bullet the brackets stayed words, escaped in the file.
        addInputRules() {
          return [
            new InputRule({
              find: TASK_BOX,
              handler: ({ state, range, match, chain }) => {
                const item = state.selection.$from.node(-1);
                const list = state.selection.$from.node(-2);
                // ponytail: only a list of this one bullet (the "- " just typed): the whole list turns, and one with
                // other bullets would turn them all. Split the list at the item if that is wanted.
                if (
                  item?.type.name !== "listItem" ||
                  list?.type.name !== "bulletList" ||
                  list.childCount !== 1
                ) {
                  return null;
                }
                const run = chain().deleteRange(range).toggleTaskList();
                (match[1] === "x"
                  ? run.updateAttributes("taskItem", { checked: true })
                  : run
                ).run();
              },
            }),
          ];
        },
        addProseMirrorPlugins: () => [
          new Plugin<Beside>({
            key: besideKey,
            // Given again by the page as either changes (a transaction that carries them).
            state: {
              init: () => ({
                folded: on.current.folded,
                loops: zero.state.loops,
              }),
              apply: (tr, was) => tr.getMeta(besideKey) ?? was,
            },
            props: {
              decorations: (state) =>
                shown(state.doc, besideKey.getState(state) ?? { folded: "" }),
            },
          }),
        ],
      }),
    ],
    []
  );
  const editor = useEditor({
    extensions,
    content: docOf(text),
    immediatelyRender: false,
    autofocus: props.fresh ? "end" : false,
    editorProps: {
      attributes: {
        class:
          "prose-zero pad-text text-[15px] pointer-coarse:text-base outline-none",
        "aria-label": "Text",
        spellcheck: "true",
      },
      // A link opens: a pad's here in the page, an address in a tab of its own.
      handleDOMEvents: {
        click: (_view, e) => {
          const href = (e.target as Element).closest("a")?.getAttribute("href");
          if (!href) {
            return false;
          }
          e.preventDefault();
          const link = linkOf(href, location.origin);
          if (link?.place === "page") {
            go.current({ href: link.to });
          } else if (link?.place === "tab") {
            const app = appFor(
              link.href,
              zero.state.integrations?.slack?.map((w) => w.team) ??
                zero.state.linkHints?.slackTeams
            );
            if (app) {
              location.assign(app);
            } else {
              openTab(link.href);
            }
          }
          return true;
        },
      },
      handleKeyDown: (view, e) => {
        // Not the sidebar's ⌘B: the text's bold.
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "b") {
          e.stopPropagation();
        }
        if (e.key === "Escape") {
          (view.dom as HTMLElement).blur();
          return true;
        }
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
          on.current.link();
          return true;
        }
        return false;
      },
      // A pasted image (a screenshot; not one that came with words): kept on Zero's machine, put at the caret.
      handlePaste: (view, e) => {
        const image = [...(e.clipboardData?.files ?? [])].find((f) =>
          f.type.startsWith("image/")
        );
        const words = e.clipboardData?.getData("text/plain");
        // Words alone (no page's HTML with them), outside code: Markdown, read as the pad's is.
        if (
          words &&
          !e.clipboardData?.getData("text/html") &&
          !view.state.selection.$from.parent.type.spec.code
        ) {
          const blocks = docOf(words).content ?? [];
          return !!made.current?.commands.insertContent(
            blocks.length === 1 && blocks[0].type === "paragraph"
              ? (blocks[0].content ?? [])
              : blocks
          );
        }
        if (!image || words) {
          return false;
        }
        zero.upload(image).then(
          (src) =>
            view.isDestroyed ||
            view.dispatch(
              view.state.tr.replaceSelectionWith(
                view.state.schema.nodes.image.create({ src })
              )
            ),
          (error: Error) =>
            on.current.fail(`Zero couldn't keep the image: ${error.message}`)
        );
        return true;
      },
    },
    onDestroy: () => on.current.ready(null),
    onFocus: () => on.current.focused(true),
    onBlur: () => on.current.focused(false),
    // Only a change made here writes: text read in (below) says nothing.
    onUpdate: ({ editor: changed }) => {
      const was = base.current.doc;
      const now = changed.state.doc;
      if (!was) {
        return;
      }
      sent.current = textOf(
        base.current.text,
        was.childCount,
        now.toJSON().content ?? [],
        (a, b) => was.child(a).eq(now.child(b))
      );
      on.current.change(sent.current);
    },
  });
  // The page is told before the paint the editor's text is first in: the read text it drew goes in that same paint
  // (told as the editor says it's made, a moment later, both were on the page for a frame).
  useLayoutEffect(() => {
    if (!editor) {
      return;
    }
    made.current = editor;
    base.current.doc = editor.state.doc;
    on.current.ready(editor);
  }, [editor]);
  // Text from elsewhere (read again, Take theirs): the document is made from it anew.
  useEffect(() => {
    if (!editor || text === sent.current) {
      return;
    }
    sent.current = text;
    editor.commands.setContent(docOf(text), { emitUpdate: false });
    base.current = { text, doc: editor.state.doc };
  }, [text, editor]);
  // The loops' names, for the @names in the text: asked for once if the text has one, drawn as they come.
  const loops = useZero((s) => s.loops);
  const live = useZero((s) => s.status === "ready");
  // The text as it is once connected: a name typed later doesn't ask again.
  const askLoops = useEffectEvent(() => {
    if (!zero.state.loops && mention.test(text)) {
      zero.loopsList().catch(() => undefined);
    }
  });
  useEffect(() => {
    if (live) {
      askLoops();
    }
  }, [live]);
  const { folded } = props;
  useEffect(() => {
    editor?.view.dispatch(
      editor.state.tr.setMeta(besideKey, { folded, loops } satisfies Beside)
    );
  }, [loops, folded, editor]);

  return <EditorContent editor={editor} />;
}
