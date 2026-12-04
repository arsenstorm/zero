import mark from "../../../apps/macos/Resources/logo/mark-small.svg?raw";

// Zero's mark: one path, its box and shape read here, beside the one import of the mark (the minifier otherwise copies
// its 8 KB into the chunk a second time). The splash traces the same two.
export const markParts = {
  viewBox: mark.match(/viewBox="(?<box>[^"]+)"/u)?.[1],
  shape: mark.match(/ d="(?<shape>[^"]+)"/u)?.[1] ?? "",
};

// The mark (the site's Mark.astro does the same), in the text's colour; the name always sits beside it or it is
// decoration.
export function Logo({ className = "" }: { className?: string }) {
  return (
    <span className={`inline-block ${className}`}>
      <svg
        aria-hidden="true"
        height="100%"
        viewBox={markParts.viewBox}
        width="100%"
      >
        <path d={markParts.shape} fill="currentColor" fillRule="evenodd" />
      </svg>
    </span>
  );
}
