import type { ReactNode } from "react";
import { Icon, type IconName } from "./ui/icon";
import { surface } from "./ui/look";

// One tint for every ghost and the icon's circle.
const tint = "bg-selected";
const bar = `rounded-full ${tint}`;

// A list, empty: a small card of three rows fading out.
const rows = (
  <div
    aria-hidden
    className="divide-stroke border-stroke flex w-[280px] max-w-full flex-col divide-y overflow-hidden rounded-2xl border [mask-image:linear-gradient(to_bottom,black,transparent)]"
  >
    {[56, 72, 44].map((width) => (
      <div className="flex h-[38px] items-center gap-3 px-3.5" key={width}>
        <span className={`h-2 ${bar}`} style={{ width: `${width}%` }} />
        <span className="flex-1" />
        <span className={`h-2 w-8 ${bar}`} />
      </div>
    ))}
  </div>
);

// Pages, empty (scratchpads, loops): three fanned from the bottom, fading out.
const pages = (
  <div
    aria-hidden
    className="relative h-[114px] w-[280px] max-w-full [mask-image:linear-gradient(to_bottom,black_45%,transparent)]"
  >
    {[
      "left-12 top-4 -rotate-12 bg-page",
      "right-12 top-4 rotate-12 bg-page",
      "left-1/2 top-0 -translate-x-1/2 bg-raised",
    ].map((place) => (
      <span
        className={`border-stroke absolute flex h-[132px] w-[98px] origin-bottom flex-col gap-2 rounded-xl border p-3 ${place}`}
        key={place}
      >
        <span className={`mb-0.5 h-2 w-1/2 ${bar}`} />
        {[92, 100, 84, 96, 58].map((width) => (
          <span
            className={`h-2 ${bar}`}
            key={width}
            style={{ width: `${width}%` }}
          />
        ))}
      </span>
    ))}
  </div>
);

const ghosts = { rows, pages };

// Nothing to show, said the same way everywhere: what is missing (`title`), why or where it may be (`detail`), and the
// one way out (`children`: a button or links). Over it, what would be here: a ghost of the list or pages for one with
// nothing yet, else an icon in a soft circle, as the Mac's (a thing gone, a machine away, a search that finds nothing).
// In a pane, centred in what is left of it. In settings, `card`: the settings' raised card, as high as two rows;
// `row`: the same inside a settings group (an <li>), with no mark either way.
export function EmptyState({
  title,
  detail,
  children,
  ghost,
  icon,
  card,
  row,
  role,
  className = "",
}: {
  title: string;
  detail?: ReactNode;
  children?: ReactNode;
  ghost?: keyof typeof ghosts;
  icon?: IconName;
  card?: boolean;
  row?: boolean;
  role?: "alert" | "status";
  className?: string;
}) {
  if (card || row) {
    const Tag = row ? "li" : "div";
    return (
      <Tag
        className={`flex min-h-[104px] flex-col items-center justify-center gap-0.5 px-6 py-4 text-center ${card ? surface : ""} ${className}`}
        role={role}
      >
        <h2 className="text-[15px] font-medium md:text-sm">{title}</h2>
        {detail ? (
          <p className="text-muted max-w-[360px] text-[13px] text-pretty">
            {detail}
          </p>
        ) : null}
        {children ? (
          <div className="mt-3 flex flex-col items-center gap-2 [&>a]:flex [&>a]:items-center">
            {children}
          </div>
        ) : null}
      </Tag>
    );
  }
  let mark: ReactNode = null;
  if (ghost) {
    mark = ghosts[ghost];
  } else if (icon) {
    mark = (
      <span
        className={`text-muted flex size-14 items-center justify-center rounded-full ${tint}`}
      >
        <Icon className="size-6" name={icon} />
      </span>
    );
  }
  return (
    <div
      className={`flex flex-1 flex-col items-center justify-center px-6 pt-6 pb-16 text-center ${className}`}
      role={role}
    >
      {mark ? <div className="mb-4 flex justify-center">{mark}</div> : null}
      <h2 className="text-[17px] leading-snug font-semibold text-balance">
        {title}
      </h2>
      {detail ? (
        <p className="text-muted mt-1.5 max-w-[320px] text-[13px] text-pretty wrap-anywhere">
          {detail}
        </p>
      ) : null}
      {children ? (
        <div className="mt-4 flex flex-wrap items-center justify-center gap-2 [&>a]:flex [&>a]:items-center">
          {children}
        </div>
      ) : null}
    </div>
  );
}
