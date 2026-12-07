// The Mac's Spinner (Theme.swift SpinnerView): a circle 2 px in from its box, stroked 2 px with round caps, its first
// 15% left out, turning clockwise once a second at an even pace; under reduced motion a still dot filling the box.
// `size` in px, as the Mac's frames: 12 by default; a `size-` class in `className` scales that drawing. `label`: what
// it says to a screen reader, when nothing beside it does.
const SIZED = /(?:^|\s|:)size-/u;

export function Spinner({
  size = 12,
  className = "",
  label,
}: {
  size?: number;
  className?: string;
  label?: string;
}) {
  const said = label
    ? { role: "img", "aria-label": label }
    : { "aria-hidden": true };
  const c = size / 2;
  return (
    <span
      {...said}
      className={`inline-block shrink-0 motion-safe:animate-spin ${className}`}
      style={SIZED.test(className) ? undefined : { width: size, height: size }}
    >
      <svg
        aria-hidden="true"
        className="size-full"
        viewBox={`0 0 ${size} ${size}`}
      >
        <circle
          className="motion-reduce:hidden"
          cx={c}
          cy={c}
          fill="none"
          pathLength={100}
          r={c - 2}
          stroke="currentColor"
          strokeDasharray="85 15"
          strokeDashoffset={-15}
          strokeLinecap="round"
          strokeWidth={2}
        />
        <circle
          className="hidden motion-reduce:inline"
          cx={c}
          cy={c}
          fill="currentColor"
          r={c}
        />
      </svg>
    </span>
  );
}
