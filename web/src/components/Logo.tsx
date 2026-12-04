import mark from "../../../apps/macos/Resources/logo/mark-small.svg?raw";

// Zero's mark (the site's Mark.astro does the same), in the text's colour; the name always sits beside it or it is
// decoration.
const html = mark
  .replace(/<title>.*?<\/title>/u, "")
  .replace(/fill="#000000"/gu, 'fill="currentColor"')
  .replace("<svg ", '<svg aria-hidden="true" width="100%" height="100%" ');

// Its box and path, for the splash's trace. Read here, beside the one import of the mark: the minifier otherwise copies
// its 8 KB into the chunk a second time.
export const markParts = {
  viewBox: mark.match(/viewBox="(?<box>[^"]+)"/u)?.[1],
  shape: mark.match(/ d="(?<shape>[^"]+)"/u)?.[1] ?? "",
};

export function Logo({ className = "" }: { className?: string }) {
  return (
    <span
      className={`inline-block ${className}`}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
