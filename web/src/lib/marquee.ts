// A name cut at its room's end glides to its end while the pointer rests on its row (the Mac's Marquee): after 0.8 s,
// at about 30 px a second, fading out into the end of its room. Nothing for a name that fits, nor under reduced
// motion. The answer stops it and puts the name back.
export function glide(el: HTMLElement | null | undefined): () => void {
  const distance = el ? el.scrollWidth - el.clientWidth : 0;
  if (
    !el ||
    distance <= 0 ||
    matchMedia("(prefers-reduced-motion: reduce)").matches
  ) {
    return () => undefined;
  }
  // text-indent moves the line under the element's own clip, with no wrapper to add; the ellipsis gives way to a fade.
  // Its start fades too once the name has left it (from a twentieth of the way).
  const end = "#000 calc(100% - 14px), transparent)";
  const at = (textIndent: string, start: string) => ({
    textOverflow: "clip",
    maskImage: `linear-gradient(to right, ${start}${end}`,
    textIndent,
  });
  const moving = el.animate(
    [
      at("0px", ""),
      {
        ...at(`${-distance / 20}px`, "transparent, #000 14px, "),
        offset: 0.05,
      },
      at(`${-distance}px`, "transparent, #000 14px, "),
    ],
    {
      delay: 800,
      duration: Math.max(600, (distance / 30) * 1000),
      easing: "cubic-bezier(0.4, 0.5, 0.6, 1)",
      fill: "forwards",
    }
  );
  return () => moving.cancel();
}
