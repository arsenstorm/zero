// A plain key the page acts on by itself (J and K step through the tasks, 1 to 9 pick an ask's answer): whether this
// press is the page's. Never one typed into a field, nor one pressed under a menu or a dialog: the focus
// there is on a row or a button, and the key would act on the page behind it.
type Target = { closest: (selector: string) => unknown };
type Page = { querySelector: (selector: string) => unknown };

const FIELDS = "input, textarea, select, [contenteditable]";
const COVERS = "[role=menu], [role=dialog], [role=alertdialog]";

export const pageKey = (target: Target, page: Page) => !target.closest(FIELDS) && !page.querySelector(COVERS);

// Whether the focus fell off the page: on the body, with nothing open over the page. What held it went (a dialog's
// button whose page changed, a row deleted): the next Tab would start again from the rail.
type Doc = Page & { activeElement: unknown; body: unknown };
export const focusFell = (doc: Doc) => doc.activeElement === doc.body && !doc.querySelector(COVERS);
