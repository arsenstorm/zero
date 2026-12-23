import { type ChangeEvent, useCallback, useState } from "react";
import { setPausedSend } from "../lib/message";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "./ui/dialog";
import { button, primary } from "./ui/look";

// Send on a paused task, as the Mac's ResumeDialog: resume it for the message, or let the message wait for Resume.
// Return resumes; Escape or Cancel leaves the words in the box. "Don't ask again" keeps the choice (Settings › General
// changes it back).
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
  const [remember, setRemember] = useState(false);
  const remembered = useCallback(
    (e: ChangeEvent<HTMLInputElement>) => setRemember(e.target.checked),
    []
  );
  const pick = useCallback(
    (choice: "resume" | "queue") => {
      if (remember) {
        setPausedSend(choice);
      }
      choose(choice);
    },
    [remember, choose]
  );
  const queue = useCallback(() => pick("queue"), [pick]);
  const resume = useCallback(() => pick("resume"), [pick]);
  return (
    <Dialog onOpenChange={openChange} open>
      <DialogContent close finalFocus={finalFocus}>
        <div className="flex flex-col gap-1.5">
          <DialogTitle>Resume this task?</DialogTitle>
          <DialogDescription>
            If you resume it, the agent first gets what came in while it was
            paused, then your message.
          </DialogDescription>
        </div>
        <label
          className="flex min-h-6 items-center gap-2 self-start text-sm"
          title="Settings › General changes it back"
        >
          <input
            checked={remember}
            className="accent-knob size-4 shrink-0"
            onChange={remembered}
            type="checkbox"
          />
          Don't ask again
        </label>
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
