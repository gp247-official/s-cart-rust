/**
 * Where the keyboard goes when a form that took the place of its button closes: back to that button.
 *
 * AI-DLC: unit admin-shell · story US-admin-shell-inertia-react-shell
 * @aidlc-unit admin-shell
 * @aidlc-story US-admin-shell-inertia-react-shell
 */

import { useEffect, useRef } from 'react';

/** Ref of the button; it gets the focus when `open` turns off. */
export function useReturnFocus(open: boolean) {
    const button = useRef<HTMLButtonElement>(null);
    const was = useRef(open);
    useEffect(() => {
        if (was.current && !open) {
            button.current?.focus();
        }
        was.current = open;
    }, [open]);
    return button;
}
