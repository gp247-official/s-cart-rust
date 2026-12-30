/**
 * Confirmation dialog of the admin kit (ADR-admin-shell-react-component-kit): asks before a destructive action,
 * on the native `<dialog>` element so focus and the Escape key behave as the browser defines.
 *
 * AI-DLC: unit admin-shell · story US-UI-006
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-006
 * @aidlc-adr ADR-admin-shell-react-component-kit
 */

import { useEffect, useId, useRef } from 'react';
import { Button } from './Button';

type ConfirmDialogProps = {
    open: boolean;
    message: string;
    confirmLabel: string;
    cancelLabel: string;
    busy?: boolean;
    testId: string;
    onConfirm: () => void;
    onCancel: () => void;
};

/** A modal question with confirm and cancel buttons. */
export function ConfirmDialog({
    open,
    message,
    confirmLabel,
    cancelLabel,
    busy,
    testId,
    onConfirm,
    onCancel,
}: ConfirmDialogProps) {
    const dialog = useRef<HTMLDialogElement>(null);
    const messageId = useId();
    useEffect(() => {
        const element = dialog.current;
        if (!element) {
            return;
        }
        // WHY: test DOMs and old browsers lack showModal / close; the `open` attribute still shows the dialog there.
        if (open && !element.open) {
            if (typeof element.showModal === 'function') {
                element.showModal();
            } else {
                element.setAttribute('open', '');
            }
        } else if (!open && element.open) {
            if (typeof element.close === 'function') {
                element.close();
            } else {
                element.removeAttribute('open');
            }
        }
    }, [open]);
    return (
        <dialog
            ref={dialog}
            onCancel={(event) => {
                event.preventDefault();
                onCancel();
            }}
            aria-labelledby={messageId}
            data-testid={testId}
            className="m-auto max-w-sm rounded-lg bg-white p-6 shadow-xl backdrop:bg-black/50 dark:bg-gray-800 dark:text-gray-100"
        >
            <p id={messageId} className="text-sm">
                {message}
            </p>
            <div className="mt-6 flex justify-end gap-2">
                <Button variant="secondary" onClick={onCancel} testId={`${testId}-cancel`}>
                    {cancelLabel}
                </Button>
                <Button variant="destroy" busy={busy} onClick={onConfirm} testId={`${testId}-confirm`}>
                    {confirmLabel}
                </Button>
            </div>
        </dialog>
    );
}
