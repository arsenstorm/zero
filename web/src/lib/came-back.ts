/** Calls `then` once the user has been back on this tab for `ms` (it shown again, or its window focused), unless
 *  they leave first. A browser sign-in's page that never reached its machine is the case: the user comes back to
 *  Zero with nothing done. Gives the stop. */
export function cameBack(
  doc: Pick<Document, "visibilityState"> & EventTarget,
  win: EventTarget,
  ms: number,
  then: () => void
) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const back = () => {
    if (doc.visibilityState !== "visible") {
      clearTimeout(timer);
      return;
    }
    clearTimeout(timer);
    timer = setTimeout(then, ms);
  };
  const away = () => clearTimeout(timer);
  doc.addEventListener("visibilitychange", back);
  win.addEventListener("focus", back);
  win.addEventListener("blur", away);
  return () => {
    clearTimeout(timer);
    doc.removeEventListener("visibilitychange", back);
    win.removeEventListener("focus", back);
    win.removeEventListener("blur", away);
  };
}
