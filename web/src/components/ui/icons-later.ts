import {
  Archive,
  ArrowDownAZ,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  ArrowUpRight,
  Ban,
  Bold,
  CircleQuestionMark,
  CircleUser,
  CircleX,
  ClipboardPaste,
  Command,
  Copy,
  CornerRightUp,
  Download,
  Eye,
  FileSymlink,
  FileText,
  FolderDown,
  FolderPlus,
  GitPullRequest,
  Hash,
  Heading1,
  Heading2,
  Heading3,
  Image,
  Info,
  Italic,
  Keyboard,
  LayoutGrid,
  Link,
  Link2Off,
  List,
  ListOrdered,
  Minus,
  Paperclip,
  Pen,
  Play,
  Plug,
  RotateCw,
  Scissors,
  SlidersHorizontal,
  Square,
  SquareCheck,
  SquareCode,
  SquareDashedMousePointer,
  Strikethrough,
  Table,
  TextQuote,
  Ticket,
  Trash2,
  Type,
  Undo,
} from "virtual:lucide";
import archiveGlyph from "virtual:nucleo/archive-glyph";
import archive from "virtual:nucleo/archive-outline";
// The icons the first screen doesn't draw, and the filled forms it doesn't (a menu's): ui/icon.tsx loads them as the
// app starts, and the root route waits for them on any page but home, so none comes late. Rows as icon.tsx's; null
// where icon.tsx has that part (or its Lucide).
import arrowLeft from "virtual:nucleo/arrow-left-outline";
import arrowRight from "virtual:nucleo/arrow-right-outline";
import arrowRotateClockwiseGlyph from "virtual:nucleo/arrow-rotate-clockwise-glyph";
import arrowRotateClockwise from "virtual:nucleo/arrow-rotate-clockwise-outline";
import arrowTurnUp2 from "virtual:nucleo/arrow-turn-up-2-outline";
import arrowUp from "virtual:nucleo/arrow-up-outline";
import arrowUpRightGlyph from "virtual:nucleo/arrow-up-right-glyph";
import arrowUpRight from "virtual:nucleo/arrow-up-right-outline";
import ban from "virtual:nucleo/ban-outline";
import boxArchiveGlyph from "virtual:nucleo/box-archive-glyph";
import boxArchive from "virtual:nucleo/box-archive-outline";
import checkGlyph from "virtual:nucleo/check-glyph";
import checkboxChecked from "virtual:nucleo/checkbox-checked-outline";
import circleCheckGlyph from "virtual:nucleo/circle-check-glyph";
import circleInfo from "virtual:nucleo/circle-info-outline";
import circleQuestionGlyph from "virtual:nucleo/circle-question-glyph";
import circleQuestion from "virtual:nucleo/circle-question-outline";
import circleUser from "virtual:nucleo/circle-user-outline";
import circleXmarkGlyph from "virtual:nucleo/circle-xmark-glyph";
import circleXmark from "virtual:nucleo/circle-xmark-outline";
import clipboardArrowInGlyph from "virtual:nucleo/clipboard-arrow-in-glyph";
import clipboardArrowIn from "virtual:nucleo/clipboard-arrow-in-outline";
import clockGlyph from "virtual:nucleo/clock-glyph";
import command from "virtual:nucleo/command-outline";
import composeGlyph from "virtual:nucleo/compose-glyph";
import copyGlyph from "virtual:nucleo/copy-glyph";
import copy from "virtual:nucleo/copy-outline";
import downloadGlyph from "virtual:nucleo/download-glyph";
import download from "virtual:nucleo/download-outline";
import eye from "virtual:nucleo/eye-outline";
import fileContent from "virtual:nucleo/file-content-outline";
import fileLink from "virtual:nucleo/file-link-outline";
import folderDownloadGlyph from "virtual:nucleo/folder-download-glyph";
import folderDownload from "virtual:nucleo/folder-download-outline";
import folderPlusGlyph from "virtual:nucleo/folder-plus-glyph";
import folderPlus from "virtual:nucleo/folder-plus-outline";
import githubGlyph from "virtual:nucleo/github-glyph";
import grid from "virtual:nucleo/grid-outline";
import hashtagGlyph from "virtual:nucleo/hashtag-glyph";
import hashtag from "virtual:nucleo/hashtag-outline";
import heading1 from "virtual:nucleo/heading-1-outline";
import heading2 from "virtual:nucleo/heading-2-outline";
import heading3 from "virtual:nucleo/heading-3-outline";
import imageGlyph from "virtual:nucleo/image-glyph";
import image from "virtual:nucleo/image-outline";
import keyboard from "virtual:nucleo/keyboard-outline";
import linkGlyph from "virtual:nucleo/link-glyph";
import link from "virtual:nucleo/link-outline";
import linkSlashGlyph from "virtual:nucleo/link-slash-glyph";
import linkSlash from "virtual:nucleo/link-slash-outline";
import listCheckboxGlyph from "virtual:nucleo/list-checkbox-glyph";
import mediaPlayGlyph from "virtual:nucleo/media-play-glyph";
import mediaPlay from "virtual:nucleo/media-play-outline";
import mediaStopGlyph from "virtual:nucleo/media-stop-glyph";
import minus from "virtual:nucleo/minus-outline";
import orderedList from "virtual:nucleo/ordered-list-outline";
import paperclip from "virtual:nucleo/paperclip-outline";
import penGlyph from "virtual:nucleo/pen-glyph";
import pen from "virtual:nucleo/pen-outline";
import plugGlyph from "virtual:nucleo/plug-glyph";
import plug from "virtual:nucleo/plug-outline";
import quoteGlyph from "virtual:nucleo/quote-glyph";
import quote from "virtual:nucleo/quote-outline";
import repeatGlyph from "virtual:nucleo/repeat-glyph";
import scissorsGlyph from "virtual:nucleo/scissors-glyph";
import scissors from "virtual:nucleo/scissors-outline";
import selectAreaGlyph from "virtual:nucleo/select-area-glyph";
import selectArea from "virtual:nucleo/select-area-outline";
import slackGlyph from "virtual:nucleo/slack-glyph";
import sliders from "virtual:nucleo/sliders-outline";
import sortAlphaAscending from "virtual:nucleo/sort-alpha-ascending-outline";
import squareCode from "virtual:nucleo/square-code-outline";
import table from "virtual:nucleo/table-outline";
import textBold from "virtual:nucleo/text-bold-outline";
import textItalic from "virtual:nucleo/text-italic-outline";
import text from "virtual:nucleo/text-outline";
import textStrikethrough from "virtual:nucleo/text-strikethrough-outline";
import ticket from "virtual:nucleo/ticket-outline";
import trashGlyph from "virtual:nucleo/trash-glyph";
import trash from "virtual:nucleo/trash-outline";
import undoGlyph from "virtual:nucleo/undo-glyph";
import undo from "virtual:nucleo/undo-outline";
import unorderedListGlyph from "virtual:nucleo/unordered-list-glyph";
import unorderedList from "virtual:nucleo/unordered-list-outline";
import type { LucideIcon } from "lucide-react";

export const icons = {
  "arrow-left": [ArrowLeft, arrowLeft, null],
  "arrow-right": [ArrowRight, arrowRight, null],
  eye: [Eye, eye, null],
  "media-stop": [Square, null, mediaStopGlyph],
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
  "circle-question": [CircleQuestionMark, circleQuestion, circleQuestionGlyph],
  "circle-user": [CircleUser, circleUser, null],
  "circle-xmark": [CircleX, circleXmark, circleXmarkGlyph],
  clock: [null, null, clockGlyph],
  compose: [null, null, composeGlyph],
  copy: [Copy, copy, copyGlyph],
  "arrow-up-right": [ArrowUpRight, arrowUpRight, arrowUpRightGlyph],
  "clipboard-arrow-in": [
    ClipboardPaste,
    clipboardArrowIn,
    clipboardArrowInGlyph,
  ],
  download: [Download, download, downloadGlyph],
  scissors: [Scissors, scissors, scissorsGlyph],
  "select-area": [SquareDashedMousePointer, selectArea, selectAreaGlyph],
  image: [Image, image, imageGlyph],
  keyboard: [Keyboard, keyboard, null],
  paperclip: [Paperclip, paperclip, null],
  pen: [Pen, pen, penGlyph],
  sliders: [SlidersHorizontal, sliders, null],
  trash: [Trash2, trash, trashGlyph],
  github: [GitPullRequest, null, githubGlyph],
  plug: [Plug, plug, plugGlyph],
  slack: [Hash, null, slackGlyph],
} satisfies Record<
  string,
  [LucideIcon | null, NucleoShape | null, NucleoShape | null]
>;
