import { useCallback } from "react";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import { button, primary } from "./ui/look";

// Send on a paused task, as the Mac's ResumeDialog: resume it for the message, or let the message wait for Resume.
// Return resumes; Escape or Cancel leaves the words in the box.
// ponytail: asked every time. The Mac's "Don't ask again" needs a setting to change it back (Settings › Agents).
// `focus`: where the keyboard goes as it closes (the composer), never the page's last menu button.
export function ResumeDialog({
  choose,
  focus,
}: {
  choose: (choice: "resume" | "queue" | null) => void;
  focus: () => void;
}) {
  const openChange = useCallback(
    (open: boolean) => !open && choose(null),
    [choose]
  );
  const finalFocus = useCallback(() => {
    focus();
    return false;
  }, [focus]);
  const queue = useCallback(() => choose("queue"), [choose]);
  const resume = useCallback(() => choose("resume"), [choose]);
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent finalFocus={finalFocus}>
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Resume this task?</DialogTitle>
          <DialogDescription>
            If you resume it, the agent first gets what came in while it was
            paused, then your message.
          </DialogDescription>
        </div>
        <div className="flex flex-wrap justify-end gap-2">
          <DialogClose className={`${button} mr-auto`}>Cancel</DialogClose>
          <button className={button} onClick={queue} type="button">
            Queue message
          </button>
          <button autoFocus className={primary} onClick={resume} type="button">
            Resume and send
          </button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
