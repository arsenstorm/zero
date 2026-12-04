// A plain key the page acts on by itself (J and K step through the tasks, 1 to 9 pick an ask's answer): whether this
// press is the page's. Never one typed into a field, nor one pressed under a menu, a selector or a dialog: the focus
// there is on a row or a button, and the key would act on the page behind it.
type Target = { closest: (selector: string) => unknown };
type Page = { querySelector: (selector: string) => unknown };

const FIELDS = "input, textarea, select, [contenteditable]";
const COVERS = "[role=menu], [role=listbox], [role=dialog], [role=alertdialog]";

export const pageKey = (target: Target, page: Page) => !target.closest(FIELDS) && !page.querySelector(COVERS);
