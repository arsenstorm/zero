import mark from "../../../apps/macos/Resources/logo/mark-small.svg?raw";

// Zero's mark (the site's Mark.astro does the same), in the text's colour; the name always sits beside it or it is
// decoration.
const html = mark
  .replace(/<title>.*?<\/title>/, "")
  .replace(/fill="#000000"/g, 'fill="currentColor"')
  .replace("<svg ", '<svg aria-hidden="true" width="100%" height="100%" ');

// Its box and path, for the splash's trace. Read here, beside the one import of the mark: the minifier otherwise copies
// its 8 KB into the chunk a second time.
export const markParts = {
  viewBox: mark.match(/viewBox="([^"]+)"/)?.[1],
  shape: mark.match(/ d="([^"]+)"/)?.[1] ?? "",
};

export function Logo({ className = "" }: { className?: string }) {
  return (
    <span
      className={`inline-block ${className}`}
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}
