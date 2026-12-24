import type { Workspace } from "../lib/zero";
import { Logo } from "./logo";
import { Icon, isIcon } from "./ui/icon";
import { SkeletonBox } from "./ui/skeleton";

const EXTENDED_PICTOGRAPHIC = /\p{Extended_Pictographic}/u;

// The colours a workspace's mark can take, by the names zerod keeps: the Mac's system colours, light and dark.
export const workspaceColors: Record<string, string> = {
  red: "light-dark(rgb(255 59 48), rgb(255 69 58))",
  orange: "light-dark(rgb(255 149 0), rgb(255 159 10))",
  yellow: "light-dark(rgb(255 204 0), rgb(255 214 10))",
  green: "light-dark(rgb(52 199 89), rgb(48 209 88))",
  teal: "light-dark(rgb(48 176 199), rgb(64 200 224))",
  blue: "light-dark(rgb(0 122 255), rgb(10 132 255))",
  indigo: "light-dark(rgb(88 86 214), rgb(94 92 230))",
  purple: "light-dark(rgb(175 82 222), rgb(191 90 242))",
  pink: "light-dark(rgb(255 45 85), rgb(255 55 95))",
  gray: "light-dark(rgb(142 142 147), rgb(152 152 157))",
};

// The Mac's palette of workspace icons (WorkspaceForm.icons), in its order.
export const workspaceIcons = [
  "layers",
  "suitcase",
  "house-4",
  "code",
  "terminal",
  "rocket",
  "globe",
  "shield",
  "lock",
  "key",
  "robot",
  "server",
  "folder",
  "brain",
  "puzzle-piece",
  "magnifier",
  "bolt-lightning",
  "sparkle",
  "wand-sparkle",
  "moon",
  "code-branch",
  "paper-plane",
  "bookmark",
  "note-3",
  "eye",
  "mobile",
  "monitor",
  "crown",
  "fire",
  "graduation-cap",
  "heart",
  "city-building",
  "book-open",
] as const;

const emoji = (glyph: string) =>
  EXTENDED_PICTOGRAPHIC.test(glyph) && [...glyph].length <= 2;

// A workspace's glyph: Zero's mark for none, an emoji as itself, an icon by name (one no longer in the palette draws its
// first, never a blank).
export function WorkspaceGlyph({
  glyph = "",
  fill,
  className,
}: {
  glyph?: string;
  fill: "outline" | "glyph";
  className: string;
}) {
  if (!glyph) {
    return <Logo className={className} />;
  }
  if (emoji(glyph)) {
    return (
      <span aria-hidden className="text-[16px] leading-none">
        {glyph}
      </span>
    );
  }
  return (
    <Icon
      className={className}
      fill={fill}
      name={isIcon(glyph) ? glyph : workspaceIcons[0]}
    />
  );
}

// A workspace in the rail (the Mac's WorkspaceMark): with a colour, its glyph in white on a tile of that colour, lit from
// the top; without, a grey tile (the stroke's grey as a fill: no outline, the user's call), its glyph darker when shown.
// The rail's small tile always has the filled glyph, which reads at 12 px; the 30 px one, the filled one when shown.
export function WorkspaceMark({
  workspace,
  selected,
  small = false,
}: {
  workspace: Pick<Workspace, "glyph" | "color">;
  selected: boolean;
  // The rail's and the sidebar's 20 px tile (radius 6, its glyph 12), else the 30 px one of Settings and the forms.
  small?: boolean;
}) {
  const tint = workspaceColors[workspace.color ?? ""];
  return (
    <span
      className={`relative flex items-center justify-center transition-colors duration-150 ${small ? "size-5 rounded-md" : "size-[30px] rounded-lg"} ${
        tint
          ? "text-white"
          : `${small ? "bg-chip" : "bg-stroke"} ${selected ? "text-ink" : "text-muted"}`
      }`}
      style={tint ? { backgroundColor: tint } : undefined}
    >
      {tint ? (
        <span
          aria-hidden
          className={`absolute inset-0 bg-linear-to-b from-white/18 to-transparent ${small ? "rounded-md" : "rounded-lg"}`}
        />
      ) : null}
      <WorkspaceGlyph
        className={small ? "relative size-3" : "relative size-[17px]"}
        fill={selected || small ? "glyph" : "outline"}
        glyph={workspace.glyph}
      />
    </span>
  );
}
// Loading, the tile is one bone like the others: no colour, no glyph's box in it.
WorkspaceMark.Skeleton = () => (
  <SkeletonBox height={30} radius={8} width={30} />
);

// A pick of a workspace's icon or colour (New workspace, Edit): a square that rises when it's the one picked.
export const pickCell =
  "flex size-11 items-center justify-center rounded-lg transition-colors duration-150 hover:bg-hover aria-pressed:bg-page aria-pressed:shadow-float md:size-9";
