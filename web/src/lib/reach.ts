// Pages in while `mark` is within `margin` of `root`'s view: one page at a time, and again while it stays in reach
// (a page that added no height, as steps under a folded turn). `load` says whether to watch again (false: it failed).
// The stop it gives ends it for good: a page that lands after it never watches again, as observe() wakes a disconnected
// observer, and each one woken asks on its own (a page's every new window left one more, 31,000 reads a link).
export function whileInReach(
  root: Element,
  mark: Element,
  margin: string,
  load: () => Promise<boolean>,
  Observer: typeof IntersectionObserver = IntersectionObserver
) {
  let loading = false;
  let gone = false;
  const watch = new Observer(
    async ([entry]) => {
      if (!entry?.isIntersecting || loading) {
        return;
      }
      loading = true;
      const again = await load();
      loading = false;
      if (again && !gone) {
        watch.unobserve(mark);
        watch.observe(mark);
      }
    },
    { root, rootMargin: margin }
  );
  watch.observe(mark);
  return () => {
    gone = true;
    watch.disconnect();
  };
}
