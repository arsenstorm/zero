// diffs.com's components, drawn as the app's one diff and file view (diff.tsx loads this module when it's needed).
// Under the console's CSP through our patch of the package (patches/, build-dev/web/diffs-eval.md).
import "./diffs.css";
import { File, MultiFileDiff, PatchDiff } from "@pierre/diffs/react";
import { useMemo, useRef } from "react";
import { useTheme } from "../lib/appearance";
import type { ViewProps } from "./diff";
import { ENGINE } from "./highlight";

export default function Pierre({
  shown,
  split = false,
  onSelect,
  selected,
}: ViewProps) {
  const theme = useTheme();
  const select = useRef(onSelect);
  select.current = onSelect;
  const selecting = !!onSelect;
  const snippet = "snippet" in shown && shown.snippet;
  const options = useMemo(
    () =>
      ({
        themeType: theme,
        diffStyle: split ? "split" : "unified",
        overflow: "scroll",
        preferredHighlighter: ENGINE,
        // A snippet's lines (Claude's edit: the text taken out and put in) aren't numbered as in the file.
        disableLineNumbers: snippet,
        enableLineSelection: selecting,
        onLineSelected: (
          range: Parameters<NonNullable<ViewProps["onSelect"]>>[0]
        ) => select.current?.(range),
      }) as const,
    [theme, split, snippet, selecting]
  );
  if ("file" in shown) {
    return (
      <File file={shown.file} options={options} selectedLines={selected} />
    );
  }
  if ("patch" in shown) {
    return (
      <PatchDiff
        options={options}
        patch={shown.patch}
        selectedLines={selected}
      />
    );
  }
  return (
    <MultiFileDiff
      newFile={shown.new}
      oldFile={shown.old}
      options={options}
      selectedLines={selected}
    />
  );
}
