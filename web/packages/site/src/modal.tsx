"use client";

// A dialog any page can open: the browser's own modal `<dialog>`, so the
// page behind it can't be reached by keyboard, a screen reader or a click,
// Escape closes it, and focus goes back to what opened it. It adds what
// the browser leaves out: a close button, and a click on the dimmed page
// closing it. Its title names it for assistive technology.

import { useEffect, useId, useRef, type ReactNode } from "react";
import { button, dialog, heading } from "./card";

export default function Modal({
  open,
  onClose,
  title,
  close,
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  /** The close button's word. */
  close: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    if (open && !element.open) element.showModal();
    if (!open && element.open) element.close();
  }, [open]);
  return (
    <dialog
      ref={ref}
      aria-labelledby={titleId}
      className={dialog}
      // Escape and the close button both end in the browser's close event.
      onClose={onClose}
      // The dialog's own box is its content's, so a click on the element
      // itself is a click on the dimmed page around it.
      onClick={(event) => event.target === event.currentTarget && event.currentTarget.close()}
    >
      <div className="flex flex-col gap-4 p-6 sm:p-8">
        <h2 id={titleId} className={heading}>{title}</h2>
        {children}
        <button type="button" onClick={() => ref.current?.close()} className={`${button} self-end`} autoFocus>
          {close}
        </button>
      </div>
    </dialog>
  );
}
