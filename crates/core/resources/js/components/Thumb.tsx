/**
 * Small square picture of a record in a table; the drawing of a box stands in for a picture that is missing or does not load.
 *
 * AI-DLC: unit admin-shell · story US-UI-002
 * @aidlc-unit admin-shell
 * @aidlc-story US-UI-002
 * @aidlc-story US-shop-admin-order-next-steps
 */

import { useState } from 'react';
import { previewable } from '../lib/media';
import { Icon } from './Icon';

/** The picture at `src`. It repeats the name beside it, so assistive technology skips it. */
export function Thumb({ src, testId }: { src: string | null | undefined; testId?: string }) {
    const [failed, setFailed] = useState<string | null>(null);
    const shown = src && previewable(src) && failed !== src ? src : null;
    return (
        <span
            className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-md border border-gray-200 bg-white text-gray-400 dark:border-gray-600"
            data-testid={testId}
            data-empty={shown === null || undefined}
        >
            {shown ? (
                <img
                    src={shown}
                    alt=""
                    loading="lazy"
                    className="max-h-full max-w-full object-contain"
                    onError={() => setFailed(shown)}
                />
            ) : (
                <Icon name="box" />
            )}
        </span>
    );
}
