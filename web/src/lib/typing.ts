// Typing with nothing focused goes to the page's composer, as on the Mac (build-dev/web/mac-typing.md): the ONE
// answer to where a key press goes. "shortcut": one of the page's single keys has it (J and K on a task, 1 to 9 on a
// docked choice). "composer": the composer takes the focus in keydown, and the key's own default types it there (so
// layouts, dead keys and input methods hold). "nothing": the key is whoever's it was.
export type Key = { key: string; meta: boolean; ctrl: boolean; alt: boolean; composing: boolean };
// `field`: something editable has the focus. `control`: something Space means something to has it (a button, a
// link, anything in an ask card); the page itself focused by a click (`main`) is nothing focused.
// `cover`: a dialog, a menu or a list is open over the page. `steps`: J and K step through tasks here.
// `picks`: how many numbered answers the docked card offers (none for a run: no key approves one).
export type At = { field: boolean; control: boolean; cover: boolean; steps: boolean; picks: number };

export const FIELDS = "input, textarea, select, [contenteditable]";
export const CONTROLS = "button, a[href], summary, [role=button], [role=option], [role=radio], [role=checkbox], [role=switch], [role=tab], [role=menuitem], [role=combobox], [data-ask] *";
export const COVERS = "[role=menu], [role=dialog], [role=alertdialog], [role=listbox]";

export function keyGoes(k: Key, at: At): "shortcut" | "composer" | "nothing" {
  if (k.composing || at.field || at.cover) return "nothing";
  // ⌘ and Ctrl keys are never words; a paste alone lands in the composer.
  if (k.meta || k.ctrl) return k.key.toLowerCase() === "v" && k.meta !== k.ctrl && !k.alt ? "composer" : "nothing";
  // A character, or the first key of one being composed (a dead key, an input method). Never Return, Tab, Esc, arrows.
  if (!(k.key.length === 1 || k.key === "Dead" || k.key === "Process")) return "nothing";
  // Space on a button presses it; with nothing focused it is a word's space.
  if (k.key === " ") return at.control ? "nothing" : "composer";
  if (!k.alt) {
    if (at.steps && (k.key === "j" || k.key === "k")) return "shortcut";
    if (k.key >= "1" && k.key <= "9" && Number(k.key) <= at.picks) return "shortcut";
  }
  return "composer";
}
