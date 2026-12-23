// Files of their own, not inlined: they would cost the first load 3 KiB for a mark most screens never show.
import claudeMark from "../assets/claude.webp?no-inline";
import openaiMark from "../assets/openai.webp?no-inline";
import type { Provider } from "../lib/zero";

// The agent's mark, as the Mac's chips show it: Claude's in its colour, OpenAI's knot and OpenCode's block in the text's.
export function Mark({
  provider,
  className = "size-3.5",
}: {
  provider: Provider;
  className?: string;
}) {
  if (provider === "claude") {
    return (
      <img
        alt=""
        aria-hidden
        className={`${className} shrink-0`}
        height={48}
        src={claudeMark}
        width={48}
      />
    );
  }
  if (provider === "codex") {
    return (
      <span
        aria-hidden
        className={`${className} shrink-0 bg-current [mask-size:contain] [mask-position:center] [mask-repeat:no-repeat]`}
        style={{ maskImage: `url(${openaiMark})` }}
      />
    );
  }
  if (provider === "opencode") {
    return (
      <svg
        aria-hidden
        className={`${className} shrink-0`}
        fill="currentColor"
        viewBox="0 0 64 80"
      >
        <path d="M0 0h64v80H0zM16 16v48h32V16z" fillRule="evenodd" />
        <path d="M16 32h32v32H16z" opacity={0.4} />
      </svg>
    );
  }
  return null;
}
