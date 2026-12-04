import {
  Command,
  LayoutGrid,
  Archive,
  ClipboardPaste,
  Download,
  Scissors,
  SquareDashedMousePointer,
  Bold,
  Italic,
  Strikethrough,
  Heading1,
  Heading2,
  Heading3,
  ListOrdered,
  SquareCheck,
  SquareCode,
  Table,
  Minus,
  FileText,
  FolderDown,
  FolderPlus,
  Link,
  Undo,
  ArrowUp,
  Link2Off,
  TextQuote,
  List,
  Play,
  RotateCw,
  Ban,
  Info,
  CircleUser,
  CircleX,
  Copy,
  CornerRightUp,
  GitPullRequest,
  Hash,
  Keyboard,
  Plug,
  SlidersHorizontal,
  ArrowDownAZ,
  Trash2,
  Type,
  FileSymlink,
  Ticket,
} from "virtual:lucide";
import type { LucideIcon } from "lucide-react";
import archive from "virtual:nucleo/archive-outline";
import boxArchive from "virtual:nucleo/box-archive-outline";
import arrowTurnUp2 from "virtual:nucleo/arrow-turn-up-2-outline";
import arrowUp from "virtual:nucleo/arrow-up-outline";
import ban from "virtual:nucleo/ban-outline";
import circleCheckGlyph from "virtual:nucleo/circle-check-glyph";
import circleInfo from "virtual:nucleo/circle-info-outline";
import sortAlphaAscending from "virtual:nucleo/sort-alpha-ascending-outline";
import circleQuestionGlyph from "virtual:nucleo/circle-question-glyph";
import circleUser from "virtual:nucleo/circle-user-outline";
import circleXmark from "virtual:nucleo/circle-xmark-outline";
import circleXmarkGlyph from "virtual:nucleo/circle-xmark-glyph";
import clockGlyph from "virtual:nucleo/clock-glyph";
import copy from "virtual:nucleo/copy-outline";
import clipboardArrowIn from "virtual:nucleo/clipboard-arrow-in-outline";
import download from "virtual:nucleo/download-outline";
import scissors from "virtual:nucleo/scissors-outline";
import selectArea from "virtual:nucleo/select-area-outline";
import keyboard from "virtual:nucleo/keyboard-outline";
import sliders from "virtual:nucleo/sliders-outline";
import trash from "virtual:nucleo/trash-outline";
import githubGlyph from "virtual:nucleo/github-glyph";
import plug from "virtual:nucleo/plug-outline";
import plugGlyph from "virtual:nucleo/plug-glyph";
import slackGlyph from "virtual:nucleo/slack-glyph";
import command from "virtual:nucleo/command-outline";
import fileContent from "virtual:nucleo/file-content-outline";
import folderDownload from "virtual:nucleo/folder-download-outline";
import folderPlus from "virtual:nucleo/folder-plus-outline";
import link from "virtual:nucleo/link-outline";
import undo from "virtual:nucleo/undo-outline";
import mediaPlay from "virtual:nucleo/media-play-outline";
import mediaPlayGlyph from "virtual:nucleo/media-play-glyph";
import arrowRotateClockwise from "virtual:nucleo/arrow-rotate-clockwise-outline";
import unorderedList from "virtual:nucleo/unordered-list-outline";
import textBold from "virtual:nucleo/text-bold-outline";
import textItalic from "virtual:nucleo/text-italic-outline";
import textStrikethrough from "virtual:nucleo/text-strikethrough-outline";
import heading1 from "virtual:nucleo/heading-1-outline";
import heading2 from "virtual:nucleo/heading-2-outline";
import heading3 from "virtual:nucleo/heading-3-outline";
import orderedList from "virtual:nucleo/ordered-list-outline";
import checkboxChecked from "virtual:nucleo/checkbox-checked-outline";
import squareCode from "virtual:nucleo/square-code-outline";
import table from "virtual:nucleo/table-outline";
import minus from "virtual:nucleo/minus-outline";
import grid from "virtual:nucleo/grid-outline";
import linkSlash from "virtual:nucleo/link-slash-outline";
import hashtag from "virtual:nucleo/hashtag-outline";
import quote from "virtual:nucleo/quote-outline";
import text from "virtual:nucleo/text-outline";
import fileLink from "virtual:nucleo/file-link-outline";
import ticket from "virtual:nucleo/ticket-outline";
import archiveGlyph from "virtual:nucleo/archive-glyph";
import folderDownloadGlyph from "virtual:nucleo/folder-download-glyph";
import folderPlusGlyph from "virtual:nucleo/folder-plus-glyph";
import linkGlyph from "virtual:nucleo/link-glyph";
import undoGlyph from "virtual:nucleo/undo-glyph";
import arrowRotateClockwiseGlyph from "virtual:nucleo/arrow-rotate-clockwise-glyph";
import repeatGlyph from "virtual:nucleo/repeat-glyph";
import listCheckboxGlyph from "virtual:nucleo/list-checkbox-glyph";
import linkSlashGlyph from "virtual:nucleo/link-slash-glyph";
import unorderedListGlyph from "virtual:nucleo/unordered-list-glyph";
import hashtagGlyph from "virtual:nucleo/hashtag-glyph";
import quoteGlyph from "virtual:nucleo/quote-glyph";
import boxArchiveGlyph from "virtual:nucleo/box-archive-glyph";
import checkGlyph from "virtual:nucleo/check-glyph";
import composeGlyph from "virtual:nucleo/compose-glyph";
import copyGlyph from "virtual:nucleo/copy-glyph";
import arrowUpRightGlyph from "virtual:nucleo/arrow-up-right-glyph";
import clipboardArrowInGlyph from "virtual:nucleo/clipboard-arrow-in-glyph";
import downloadGlyph from "virtual:nucleo/download-glyph";
import scissorsGlyph from "virtual:nucleo/scissors-glyph";
import selectAreaGlyph from "virtual:nucleo/select-area-glyph";
import imageGlyph from "virtual:nucleo/image-glyph";
import penGlyph from "virtual:nucleo/pen-glyph";
import trashGlyph from "virtual:nucleo/trash-glyph";

// The icons the first screen doesn't draw, and the filled forms it doesn't (a menu's): ui/icon.tsx loads them as the
// app starts, and the root route waits for them on any page but home, so none comes late. Rows as icon.tsx's; null
// where icon.tsx has that part (or its Lucide).
export const icons = {
  archive: [Archive, archive, archiveGlyph],
  command: [Command, command, null],
  "file-content": [FileText, fileContent, null],
  "file-link": [FileSymlink, fileLink, null],
  text: [Type, text, null],
  ticket: [Ticket, ticket, null],
  "folder-download": [FolderDown, folderDownload, folderDownloadGlyph],
  "folder-plus": [FolderPlus, folderPlus, folderPlusGlyph],
  link: [Link, link, linkGlyph],
  undo: [Undo, undo, undoGlyph],
  "media-play": [Play, mediaPlay, mediaPlayGlyph],
  "arrow-rotate-clockwise": [
    RotateCw,
    arrowRotateClockwise,
    arrowRotateClockwiseGlyph,
  ],
  repeat: [null, null, repeatGlyph],
  "list-checkbox": [null, null, listCheckboxGlyph],
  "link-slash": [Link2Off, linkSlash, linkSlashGlyph],
  "unordered-list": [List, unorderedList, unorderedListGlyph],
  // No Nucleo grid in zero-private yet: Lucide's until it has one.
  grid: [LayoutGrid, grid, null],
  "text-bold": [Bold, textBold, null],
  "text-italic": [Italic, textItalic, null],
  "text-strikethrough": [Strikethrough, textStrikethrough, null],
  "heading-1": [Heading1, heading1, null],
  "heading-2": [Heading2, heading2, null],
  "heading-3": [Heading3, heading3, null],
  "ordered-list": [ListOrdered, orderedList, null],
  "checkbox-checked": [SquareCheck, checkboxChecked, null],
  "square-code": [SquareCode, squareCode, null],
  table: [Table, table, null],
  minus: [Minus, minus, null],
  hashtag: [Hash, hashtag, hashtagGlyph],
  quote: [TextQuote, quote, quoteGlyph],
  "box-archive": [Archive, boxArchive, boxArchiveGlyph],
  "arrow-turn-up-2": [CornerRightUp, arrowTurnUp2, null],
  "arrow-up": [ArrowUp, arrowUp, null],
  ban: [Ban, ban, null],
  check: [null, null, checkGlyph],
  "circle-check": [null, null, circleCheckGlyph],
  "circle-info": [Info, circleInfo, null],
  "sort-alpha-ascending": [ArrowDownAZ, sortAlphaAscending, null],
  "circle-question": [null, null, circleQuestionGlyph],
  "circle-user": [CircleUser, circleUser, null],
  "circle-xmark": [CircleX, circleXmark, circleXmarkGlyph],
  clock: [null, null, clockGlyph],
  compose: [null, null, composeGlyph],
  copy: [Copy, copy, copyGlyph],
  "arrow-up-right": [null, null, arrowUpRightGlyph],
  "clipboard-arrow-in": [
    ClipboardPaste,
    clipboardArrowIn,
    clipboardArrowInGlyph,
  ],
  download: [Download, download, downloadGlyph],
  scissors: [Scissors, scissors, scissorsGlyph],
  "select-area": [SquareDashedMousePointer, selectArea, selectAreaGlyph],
  image: [null, null, imageGlyph],
  keyboard: [Keyboard, keyboard, null],
  pen: [null, null, penGlyph],
  sliders: [SlidersHorizontal, sliders, null],
  trash: [Trash2, trash, trashGlyph],
  github: [GitPullRequest, null, githubGlyph],
  plug: [Plug, plug, plugGlyph],
  slack: [Hash, null, slackGlyph],
} satisfies Record<string, [LucideIcon | null, string | null, string | null]>;
