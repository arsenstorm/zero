import { useNavigate } from "@tanstack/react-router";
import type { ComponentProps } from "react";
import { linkOf } from "../../lib/links";

// Every link whose address comes from data: where it opens is lib/links' to say, never the caller's. Another site in
// a new tab; one of Zero's pages here, by the router (a ⌘-click, the browser's own); an address that is neither, its
// words alone.
export function Anchor({
  href,
  onClick,
  target: _,
  rel: __,
  ...rest
}: ComponentProps<"a">) {
  const navigate = useNavigate();
  const link = linkOf(href, location.origin);
  if (!link) {
    return <span {...(rest as ComponentProps<"span">)} />;
  }
  if (link.place === "tab") {
    return (
      <a
        {...rest}
        href={link.href}
        onClick={onClick}
        rel="noopener noreferrer"
        target="_blank"
      />
    );
  }
  if (link.place === "anchor") {
    return <a {...rest} href={link.href} onClick={onClick} />;
  }
  return (
    <a
      {...rest}
      href={link.to}
      onClick={(e) => {
        onClick?.(e);
        if (
          e.defaultPrevented ||
          e.metaKey ||
          e.ctrlKey ||
          e.shiftKey ||
          e.altKey
        ) {
          return;
        }
        e.preventDefault();
        navigate({ href: link.to });
      }}
    />
  );
}
