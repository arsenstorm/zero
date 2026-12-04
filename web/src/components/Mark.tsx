import claudeMark from "../assets/claude.png";
import openaiMark from "../assets/openai.png";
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
        src={claudeMark}
        alt=""
        aria-hidden
        className={`${className} shrink-0`}
      />
    );
  }
  if (provider === "codex") {
    return (
      <span
        aria-hidden
        className={`${className} shrink-0 bg-current [mask-size:contain] [mask-repeat:no-repeat] [mask-position:center]`}
        style={{ maskImage: `url(${openaiMark})` }}
      />
    );
  }
  if (provider === "opencode") {
    return (
      <svg
        aria-hidden
        viewBox="0 0 64 80"
        className={`${className} shrink-0`}
        fill="currentColor"
      >
        <path fillRule="evenodd" d="M0 0h64v80H0zM16 16v48h32V16z" />
        <path d="M16 32h32v32H16z" opacity={0.4} />
      </svg>
    );
  }
  return null;
}
