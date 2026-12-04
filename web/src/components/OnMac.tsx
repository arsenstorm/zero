import { plain } from "../lib/plain";

// A task's name, then its Mac's after it in a quieter colour: the name truncates, the Mac stays readable.
export function OnMac({
  name,
  mac,
  className = "",
  quiet = "text-muted",
}: {
  name: string;
  mac: string | null;
  className?: string;
  quiet?: string;
}) {
  return (
    <span className={`flex min-w-0 ${className}`}>
      <span className="min-w-0 truncate">{plain(name)}</span>
      {mac ? (
        <span className={`shrink-0 whitespace-pre ${quiet}`}> · {mac}</span>
      ) : null}
    </span>
  );
}
