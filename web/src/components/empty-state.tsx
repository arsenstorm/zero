import type { ReactNode } from "react";
import { surface } from "./ui/look";

const bar = "rounded-full bg-selected";

// A list's own shape, empty: three rows fading out.
const rows = (
  <div
    aria-hidden
    className="divide-stroke border-stroke mb-5 flex flex-col divide-y overflow-hidden rounded-2xl border [mask-image:linear-gradient(to_bottom,black,transparent)]"
  >
    {[44, 62, 38].map((width) => (
      <div className="flex h-[41px] items-center gap-4 px-4" key={width}>
        <span className={`h-2 ${bar}`} style={{ width: `${width}%` }} />
        <span className="flex-1" />
        <span className={`h-2 w-12 ${bar}`} />
      </div>
    ))}
  </div>
);

// Pages, empty (a scratchpad, a loop): three fanned from the bottom, fading out.
const pages = (
  <div
    aria-hidden
    className="relative mb-4 h-[130px] w-[320px] max-w-full [mask-image:linear-gradient(to_bottom,black_45%,transparent)]"
  >
    {[
      "left-14 top-4 -rotate-12 bg-page",
      "right-14 top-4 rotate-12 bg-page",
      "left-1/2 top-0 -translate-x-1/2 bg-raised",
    ].map((place) => (
      <span
        className={`border-stroke absolute flex h-[150px] w-[112px] origin-bottom flex-col gap-2 rounded-xl border p-3.5 ${place}`}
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

// Nothing to show: what would show here and maybe the way to start one, under a ghost of it (`ghost` off where
// nothing is a list or a page). On a page, the list's rows. In a pane with no page around it (`fill`), centred, under
// fanned pages. In settings (`card`), the settings' own raised card, as high as two rows, the words in its middle.
export function EmptyState({
  title,
  detail,
  children,
  card,
  ghost = !card,
  fill,
  className = "",
}: {
  title: string;
  detail?: string;
  children?: ReactNode;
  card?: boolean;
  ghost?: boolean;
  fill?: boolean;
  className?: string;
}) {
  let shape = "";
  if (fill) {
    shape = "flex-1 items-center justify-center px-6 pb-16";
  } else if (card) {
    shape = `h-[104px] justify-center ${surface}`;
  }
  const ghosts = fill ? pages : rows;
  return (
    <div className={`flex flex-col ${shape} ${className}`}>
      {ghost ? ghosts : null}
      <div className="flex flex-col items-center gap-3 text-center">
        <div className="flex flex-col items-center gap-0.5">
          <h2 className="text-[15px] font-medium md:text-sm">{title}</h2>
          {detail ? (
            <p className="text-muted max-w-[320px] text-[13px] text-pretty">
              {detail}
            </p>
          ) : null}
        </div>
        {children}
      </div>
    </div>
  );
}
