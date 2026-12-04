import { type ReactNode, useCallback, useState } from "react";
import { secretLooking } from "./secret";

// A secret-looking file's contents (secret.ts) wait for the user's Show; until then the view under it isn't mounted,
// so its contents aren't read at all. Its name shows where it is listed.
export function Guarded({
  path,
  className = "px-4 py-6",
  children,
}: {
  path: string;
  className?: string;
  children: ReactNode;
}) {
  const [shown, setShown] = useState(false);
  const show = useCallback(() => setShown(true), []);
  if (shown || !secretLooking(path)) {
    return children;
  }
  return (
    <div
      className={`text-muted flex flex-col items-start gap-2 text-sm ${className}`}
    >
      <p className="text-pretty">
        {path.split("/").pop()} may hold secrets, so Zero doesn't show it until
        you ask.
      </p>
      <button
        className="text-ink font-medium underline decoration-dashed underline-offset-4"
        onClick={show}
        type="button"
      >
        Show
      </button>
    </div>
  );
}
