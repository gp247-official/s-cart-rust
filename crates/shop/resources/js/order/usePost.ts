/**
 * Posts of the order screens one at a time: a button stays off while its post runs, so a double click does not add a
 * line, take stock or record money twice.
 *
 * AI-DLC: unit shop-admin · story US-SADM-003
 * @aidlc-unit shop-admin
 * @aidlc-story US-SADM-003
 * @aidlc-adr ADR-shop-admin-order-screen-composition
 */

import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

type Data = Parameters<typeof router.post>[1];
type Options = Parameters<typeof router.post>[2];

/** `post` does nothing while another post of this block runs; `busy` disables its buttons. */
export function usePost() {
    // WHY a ref besides the state: a second click can arrive before React draws the disabled button.
    const running = useRef(false);
    const [busy, setBusy] = useState(false);
    const post = (url: string, data: Data = {}, options: Options = {}) => {
        if (running.current) return;
        running.current = true;
        setBusy(true);
        router.post(url, data, {
            preserveScroll: true,
            ...options,
            onFinish: (visit) => {
                running.current = false;
                setBusy(false);
                return options.onFinish?.(visit);
            },
        });
    };
    return { busy, post };
}
